//! The engine's ops and the per-runtime state they read, plus the bootstrap scripts that
//! wrap them as Node-like globals.
//!
//! Engine ops call no JS and hold no `OpState` borrow while a consumer callback runs.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use deno_core::url::Url;
use deno_core::{Extension, OpState, extension, op2, v8};
use deno_error::JsErrorBox;
use indexmap::IndexMap;
use serde::Serialize;

use crate::builder::{Console, Stream};
use crate::error::CodedError;
use crate::files::{
    op_engine_fs_exists, op_engine_fs_read, op_engine_fs_read_text, op_engine_fs_readdir,
    op_engine_fs_realpath, op_engine_fs_stat,
};
use crate::loader::{self, Loader, RequireTarget};
use crate::runtime::{Output, TraceKind};

/// Bootstrap scripts, run in order once the `JsRuntime` exists. Each is a classic script
/// named after its file.
pub(crate) const BOOTSTRAP: &[(&str, &str)] = &[
    (
        "compact-engine:js/00_internal.js",
        include_str!("js/00_internal.js"),
    ),
    (
        "compact-engine:js/01_console.js",
        include_str!("js/01_console.js"),
    ),
    (
        "compact-engine:js/02_encoding.js",
        include_str!("js/02_encoding.js"),
    ),
    (
        "compact-engine:js/03_buffer.js",
        include_str!("js/03_buffer.js"),
    ),
    ("compact-engine:js/04_url.js", include_str!("js/04_url.js")),
    (
        "compact-engine:js/05_timers.js",
        include_str!("js/05_timers.js"),
    ),
    (
        "compact-engine:js/06_process.js",
        include_str!("js/06_process.js"),
    ),
    (
        "compact-engine:js/07_crypto.js",
        include_str!("js/07_crypto.js"),
    ),
    (
        "compact-engine:js/08_async.js",
        include_str!("js/08_async.js"),
    ),
    (
        "compact-engine:js/09_node.js",
        include_str!("js/09_node.js"),
    ),
    ("compact-engine:js/10_cjs.js", include_str!("js/10_cjs.js")),
    (
        "compact-engine:js/11_trace.js",
        include_str!("js/11_trace.js"),
    ),
    (
        "compact-engine:js/99_seal.js",
        include_str!("js/99_seal.js"),
    ),
];

extension!(
    compact_engine_host,
    ops = [
        op_engine_config,
        op_engine_detachable,
        op_engine_fs_exists,
        op_engine_fs_read,
        op_engine_fs_read_text,
        op_engine_fs_readdir,
        op_engine_fs_realpath,
        op_engine_fs_stat,
        op_engine_hrtime,
        op_engine_print,
        op_engine_random_fill,
        op_engine_read_source,
        op_engine_require,
        op_engine_trace,
        op_engine_url_parse,
        op_engine_utf8_decode,
    ],
    options = { host: HostState },
    state = |state, options| {
        state.put(options.host);
    },
);

pub(crate) fn extension(host: HostState) -> Extension {
    compact_engine_host::init(host)
}

/// What JS may learn about its host: only what the builder was given, plus the build
/// target.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostConfig {
    pub env: IndexMap<String, String>,
    pub cwd: String,
    pub argv: Vec<String>,
    pub project_root: String,
    /// Node's name for the build target's OS.
    pub platform: &'static str,
    /// Node's name for the build target's CPU.
    pub arch: &'static str,
    /// Whether `11_trace.js` records capability use.
    pub trace: bool,
}

impl HostConfig {
    pub(crate) fn node_platform() -> &'static str {
        match std::env::consts::OS {
            "macos" => "darwin",
            "windows" => "win32",
            other => other,
        }
    }

    pub(crate) fn node_arch() -> &'static str {
        match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            "x86" => "ia32",
            other => other,
        }
    }
}

/// Where console output goes.
pub(crate) enum ConsoleTarget {
    Inherit,
    Capture(Output),
    Custom(Box<dyn crate::builder::ConsoleSink>),
}

impl From<Console> for ConsoleTarget {
    fn from(console: Console) -> Self {
        match console {
            Console::Inherit => Self::Inherit,
            Console::Capture => Self::Capture(Output::default()),
            Console::Custom(sink) => Self::Custom(sink),
        }
    }
}

/// Per-runtime host state, in `OpState`.
pub(crate) struct HostState {
    pub config: HostConfig,
    pub console: Rc<RefCell<ConsoleTarget>>,
    /// The origin of `process.hrtime` and `performance.now`.
    pub started: Instant,
    /// Uses per `(kind, capability)`, when tracing is on.
    pub trace: BTreeMap<(TraceKind, String), u64>,
}

/// Counts one use of a capability. `kind` is `shim`, `inert` or `absent`; any other kind
/// throws, so a misspelt one cannot drop out of the trace.
#[op2(fast)]
fn op_engine_trace(
    state: &mut OpState,
    #[string] kind: &str,
    #[string] capability: &str,
) -> Result<(), JsErrorBox> {
    let kind = match kind {
        "shim" => TraceKind::Shim,
        "inert" => TraceKind::Inert,
        "absent" => TraceKind::AbsentGlobal,
        other => {
            return Err(JsErrorBox::type_error(format!(
                "compact-engine: unknown trace kind '{other}'"
            )));
        }
    };
    if let Some(host) = state.try_borrow_mut::<HostState>() {
        *host.trace.entry((kind, capability.to_owned())).or_default() += 1;
    }
    Ok(())
}

/// Nanoseconds since the runtime started, on the host's monotonic clock.
#[op2(fast)]
#[bigint]
fn op_engine_hrtime(state: &mut OpState) -> u64 {
    state.try_borrow::<HostState>().map_or(0, |host| {
        u64::try_from(host.started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    })
}

/// Whether `value` is an `ArrayBuffer` V8 lets a transfer detach. A `WebAssembly.Memory`
/// buffer is not.
#[op2(fast)]
fn op_engine_detachable(value: v8::Local<v8::Value>) -> bool {
    v8::Local::<v8::ArrayBuffer>::try_from(value).is_ok_and(|buffer| buffer.is_detachable())
}

/// Fills `bytes` from the OS entropy source.
#[op2(fast)]
fn op_engine_random_fill(#[buffer] bytes: &mut [u8]) -> Result<(), JsErrorBox> {
    getrandom::fill(bytes)
        .map_err(|error| JsErrorBox::generic(format!("compact-engine: no OS entropy: {error}")))
}

/// UTF-8 to a string: invalid sequences become U+FFFD, or a `TypeError` when `fatal`.
#[op2]
#[string]
fn op_engine_utf8_decode(#[buffer] bytes: &[u8], fatal: bool) -> Result<String, JsErrorBox> {
    if bytes.len() > v8::String::MAX_LENGTH {
        return Err(JsErrorBox::from_err(CodedError::new(
            "Error",
            "ERR_STRING_TOO_LONG",
            format!(
                "Cannot create a string longer than {} characters",
                v8::String::MAX_LENGTH
            ),
        )));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_owned()),
        Err(_) if fatal => Err(JsErrorBox::from_err(CodedError::new(
            "TypeError",
            "ERR_ENCODING_INVALID_ENCODED_DATA",
            "The encoded data was not valid for encoding utf-8".to_owned(),
        ))),
        Err(_) => Ok(String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// The WHATWG components of a parsed URL, as JS's `URL` returns them.
#[derive(Debug, Serialize)]
struct UrlParts {
    href: String,
    protocol: String,
    username: String,
    password: String,
    host: String,
    hostname: String,
    port: String,
    pathname: String,
    search: String,
    hash: String,
    origin: String,
}

/// Parses `input`, against `base` when given.
#[op2]
#[serde]
fn op_engine_url_parse(
    #[string] input: &str,
    #[string] base: Option<String>,
) -> Result<UrlParts, JsErrorBox> {
    let parsed = match base {
        Some(base) => Url::parse(&base).and_then(|base| base.join(input)),
        None => Url::parse(input),
    }
    .map_err(|_| {
        JsErrorBox::from_err(CodedError::new(
            "TypeError",
            "ERR_INVALID_URL",
            "Invalid URL".to_owned(),
        ))
    })?;
    let non_empty = |part: Option<&str>, prefix: &str| {
        part.filter(|part| !part.is_empty())
            .map(|part| format!("{prefix}{part}"))
            .unwrap_or_default()
    };
    let hostname = parsed.host_str().unwrap_or_default().to_owned();
    let port = parsed
        .port()
        .map(|port| port.to_string())
        .unwrap_or_default();
    Ok(UrlParts {
        href: parsed.as_str().to_owned(),
        protocol: format!("{}:", parsed.scheme()),
        username: parsed.username().to_owned(),
        password: parsed.password().unwrap_or_default().to_owned(),
        host: if port.is_empty() {
            hostname.clone()
        } else {
            format!("{hostname}:{port}")
        },
        hostname,
        port,
        pathname: parsed.path().to_owned(),
        search: non_empty(parsed.query(), "?"),
        hash: non_empty(parsed.fragment(), "#"),
        origin: parsed.origin().ascii_serialization(),
    })
}

#[op2]
#[serde]
fn op_engine_config(state: &mut OpState) -> Result<HostConfig, JsErrorBox> {
    state
        .try_borrow::<HostState>()
        .map(|host| host.config.clone())
        .ok_or_else(|| JsErrorBox::generic("compact-engine: no host state"))
}

#[op2(fast)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "op2 passes the state by value; a borrow of it would be held across the sink"
)]
fn op_engine_print(
    state: Rc<RefCell<OpState>>,
    #[string] text: &str,
    is_err: bool,
) -> Result<(), JsErrorBox> {
    // Clone the target out so no OpState borrow is held while a consumer sink runs.
    let target = state
        .try_borrow()
        .ok()
        .and_then(|state| {
            state
                .try_borrow::<HostState>()
                .map(|host| host.console.clone())
        })
        .ok_or_else(|| JsErrorBox::generic("compact-engine: no host state"))?;
    let stream = if is_err {
        Stream::Stderr
    } else {
        Stream::Stdout
    };
    print(&target, stream, text)
}

/// Resolves a `require` from the CommonJS module at `referrer` (its URL).
#[op2]
#[serde]
#[allow(
    clippy::needless_pass_by_value,
    reason = "op2 passes the state by value; a borrow of it would be held across the hook"
)]
fn op_engine_require(
    state: Rc<RefCell<OpState>>,
    #[string] specifier: &str,
    #[string] referrer: &str,
) -> Result<RequireTarget, JsErrorBox> {
    // Clone the loader out so no OpState borrow is held while the module hook runs.
    let loader = state
        .try_borrow()
        .ok()
        .and_then(|state| state.try_borrow::<Rc<Loader>>().cloned())
        .ok_or_else(|| JsErrorBox::generic("compact-engine: no module loader"))?;
    loader
        .require(specifier, referrer)
        .map_err(JsErrorBox::from_err)
}

/// The text of a CommonJS or JSON file `require` resolved.
#[op2]
#[string]
fn op_engine_read_source(#[string] path: &str) -> Result<String, JsErrorBox> {
    let path = Path::new(path);
    // `loadCjs` is reachable from user code; a relative path would read the host cwd.
    if !path.is_absolute() {
        return Err(JsErrorBox::from_err(CodedError::new(
            "TypeError",
            "ERR_INVALID_ARG_VALUE",
            format!(
                "compact-engine: a module source needs an absolute path, got '{}'",
                path.display()
            ),
        )));
    }
    loader::read_text(path).map_err(JsErrorBox::from_err)
}

fn print(target: &RefCell<ConsoleTarget>, stream: Stream, text: &str) -> Result<(), JsErrorBox> {
    let mut target = target.try_borrow_mut().map_err(|_| {
        JsErrorBox::generic("compact-engine: the console was written to from its own sink")
    })?;
    match &mut *target {
        ConsoleTarget::Inherit => {
            match stream {
                Stream::Stdout => write_inherited(&mut std::io::stdout().lock(), text),
                Stream::Stderr => write_inherited(&mut std::io::stderr().lock(), text),
            }
            Ok(())
        }
        ConsoleTarget::Capture(output) => {
            match stream {
                Stream::Stdout => output.stdout.push_str(text),
                Stream::Stderr => output.stderr.push_str(text),
            }
            Ok(())
        }
        ConsoleTarget::Custom(sink) => catch_unwind(AssertUnwindSafe(|| sink.write(stream, text)))
            .map_err(|payload| {
                JsErrorBox::from_err(CodedError::callback_panic("console sink", payload.as_ref()))
            }),
    }
}

/// A closed or full stream drops the text: a print macro would panic here, and a panic
/// inside an op aborts the process.
fn write_inherited(writer: &mut impl Write, text: &str) {
    let _ = writer
        .write_all(text.as_bytes())
        .and_then(|()| writer.flush());
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn every_bootstrap_script_starts_with_use_strict() {
        for (name, source) in BOOTSTRAP {
            let first = source
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with("//"));
            assert_eq!(first, Some("'use strict';"), "{name}");
        }
    }

    struct Failing;

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
    }

    #[test]
    fn a_failing_inherited_stream_drops_the_text() {
        write_inherited(&mut Failing, "dropped\n");
    }

    /// `deno_core`'s own ops plus the engine's. A new op, from the engine or a `deno_core`
    /// upgrade, fails here until this list is reviewed.
    const REVIEWED_OPS: &[&str] = &[
        "op_abort_wasm_streaming",
        "op_add",
        "op_add_async",
        "op_add_main_module_handler",
        "op_cancel_handle",
        "op_cancel_read",
        "op_close",
        "op_compile_function",
        "op_current_user_call_site",
        "op_decode",
        "op_deserialize",
        "op_destructure_error",
        "op_dispatch_exception",
        "op_drain_pending_rejections",
        "op_encode",
        "op_encode_binary_string",
        "op_engine_config",
        "op_engine_detachable",
        "op_engine_fs_exists",
        "op_engine_fs_read",
        "op_engine_fs_read_text",
        "op_engine_fs_readdir",
        "op_engine_fs_realpath",
        "op_engine_fs_stat",
        "op_engine_hrtime",
        "op_engine_print",
        "op_engine_random_fill",
        "op_engine_read_source",
        "op_engine_require",
        "op_engine_trace",
        "op_engine_url_parse",
        "op_engine_utf8_decode",
        "op_error_async",
        "op_error_async_deferred",
        "op_eval_context",
        "op_event_loop_has_more_work",
        "op_get_constructor_name",
        "op_get_ext_import_meta_proto",
        "op_get_extras_binding_object",
        "op_get_non_index_property_names",
        "op_get_promise_details",
        "op_get_proxy_details",
        "op_immediate_check",
        "op_import_sync",
        "op_import_sync_with_source",
        "op_is_any_array_buffer",
        "op_is_arguments_object",
        "op_is_array_buffer",
        "op_is_array_buffer_view",
        "op_is_async_function",
        "op_is_big_int_object",
        "op_is_boolean_object",
        "op_is_boxed_primitive",
        "op_is_data_view",
        "op_is_date",
        "op_is_generator_function",
        "op_is_generator_object",
        "op_is_map",
        "op_is_map_iterator",
        "op_is_module_namespace_object",
        "op_is_native_error",
        "op_is_number_object",
        "op_is_promise",
        "op_is_proxy",
        "op_is_reg_exp",
        "op_is_set",
        "op_is_set_iterator",
        "op_is_shared_array_buffer",
        "op_is_string_object",
        "op_is_symbol_object",
        "op_is_terminal",
        "op_is_typed_array",
        "op_is_weak_map",
        "op_is_weak_set",
        "op_lazy_load_esm",
        "op_leak_tracing_enable",
        "op_leak_tracing_get",
        "op_leak_tracing_get_all",
        "op_leak_tracing_submit",
        "op_load_ext_script",
        "op_memory_usage",
        "op_op_names",
        "op_panic",
        "op_pipe",
        "op_print",
        "op_read",
        "op_read_all",
        "op_read_sync",
        "op_ref_op",
        "op_resources",
        "op_run_microtasks",
        "op_serialize",
        "op_set_captured_bootstrap",
        "op_set_format_exception_callback",
        "op_set_handled_promise_rejection_handler",
        "op_set_promise_hooks",
        "op_set_wasm_streaming_callback",
        "op_shutdown",
        "op_str_byte_length",
        "op_structured_clone",
        "op_timer_now",
        "op_timer_schedule",
        "op_timer_track",
        "op_timer_untrack",
        "op_try_close",
        "op_unref_op",
        "op_void_async",
        "op_void_async_deferred",
        "op_void_sync",
        "op_wasm_streaming_feed",
        "op_wasm_streaming_set_url",
        "op_write",
        "op_write_all",
        "op_write_sync",
        "op_write_type_error",
    ];

    #[test]
    fn the_registered_ops_equal_the_reviewed_list() {
        let names = crate::run(|builder| {
            let mut runtime = builder
                .project_root(env!("CARGO_MANIFEST_DIR"))
                .build()
                .unwrap();
            let mut names = runtime.with_js_runtime(|js| js.op_names()).unwrap();
            names.sort_unstable();
            names
        })
        .unwrap();
        assert_eq!(names, REVIEWED_OPS);
    }
}
