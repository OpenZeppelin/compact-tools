//! [`Runtime`]: a synchronous facade over one `JsRuntime` and its tokio runtime.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};

use deno_core::error::{CoreError, CoreErrorKind, JsError};
use deno_core::url::Url;
use deno_core::{
    Extension, JsRuntime, ModuleCodeString, ModuleId, OpState, PollEventLoopOptions,
    RuntimeOptions, v8,
};

use crate::builder::Console;
use crate::convert;
use crate::error::{self, CodedError, EngineError, ScriptError, ScriptErrorKind, strip_uncaught};
use crate::host::{self, ConsoleTarget, HostConfig, HostState};
use crate::loader::{Loader, MAIN_CODE_SCHEME};

/// One V8 runtime on its JS thread. Every method runs to completion: it drives the event
/// loop itself where it needs to.
///
/// Not `Send`: it lives and dies on the thread that built it. Drive it from synchronous
/// code: a call that drives the event loop while another tokio runtime's context is entered
/// returns [`EngineError::NestedRuntime`].
///
/// Exhausting the JS heap is a V8 fatal error: it ends the process, every runtime with it.
///
/// # After a script error
///
/// Most script errors leave the runtime usable: a throw or a rejection in a
/// [`call`](Self::call), and an exception in a timer, an immediate or a `nextTick`
/// callback. The next call that drives the event loop resumes the work still queued.
/// Promise jobs queued behind a throwing microtask are dropped. A timer callback's
/// exception surfaces only after the `nextTick` callbacks, promise jobs and immediates
/// the thrower queued, and the other timers due in the same turn, have run; a second
/// timer that throws in that turn surfaces from the next call that drives the loop. An
/// interval whose callback threw keeps firing.
///
/// Two failures leave the runtime failed, because `deno_core` can no longer drive its
/// event loop:
/// - an error that surfaces before a main or side module finishes evaluating, such as an
///   exception in a microtask that module queued;
/// - a top-level await that never settles, in any module, dynamic imports included.
///
/// The call that meets the failure returns the first error `deno_core` reports: an
/// immediate or a `nextTick` that throws in the same turn, or a timer already due, replaces
/// a microtask's error.
/// Every later call that runs JS returns [`EngineError::Failed`] at once, runs no JS and
/// prints nothing. A runtime that was also terminated returns
/// [`EngineError::Terminated`].
pub struct Runtime {
    /// `None` only inside `drop`.
    js: Option<JsRuntime>,
    /// `None` only inside `drop`.
    tokio: Option<tokio::runtime::Runtime>,
    interrupt: InterruptHandle,
    console: Rc<RefCell<ConsoleTarget>>,
    loader: Rc<Loader>,
    /// Set when `deno_core` can no longer drive the event loop.
    failed: bool,
    /// Modules whose evaluation threw. `deno_core` reports a later load of one with the
    /// same exception, which is still an uncaught error, not a load failure.
    threw: HashSet<Url>,
}

impl Runtime {
    pub(crate) fn new(
        config: HostConfig,
        console: Console,
        loader: Loader,
        extensions: Vec<Extension>,
    ) -> Result<Self, EngineError> {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| EngineError::Create(CoreErrorKind::Io(error).into_box()))?;
        let console = Rc::new(RefCell::new(ConsoleTarget::from(console)));
        let host = HostState {
            config,
            console: Rc::clone(&console),
            started: std::time::Instant::now(),
            trace: std::collections::BTreeMap::new(),
        };
        let loader = Rc::new(loader);
        let mut js = {
            let _context = tokio.enter();
            create(RuntimeOptions {
                module_loader: Some(Rc::clone(&loader) as Rc<dyn deno_core::ModuleLoader>),
                extensions: std::iter::once(host::extension(host))
                    .chain(extensions)
                    .collect(),
                ..RuntimeOptions::default()
            })
            .map_err(EngineError::Create)?
        };
        // `require` resolves through the same loader, hook included.
        js.op_state().borrow_mut().put(Rc::clone(&loader));
        let isolate = js.v8_isolate().thread_safe_handle();
        JS_THREAD_ISOLATE.with_borrow_mut(|slot| *slot = Some(isolate.clone()));
        let interrupt = InterruptHandle {
            isolate,
            shared: Arc::default(),
        };
        let mut runtime = Self {
            js: Some(js),
            tokio: Some(tokio),
            interrupt,
            console,
            loader,
            failed: false,
            threw: HashSet::new(),
        };
        for (name, source) in host::BOOTSTRAP {
            runtime.execute_script(name, *source)?;
        }
        Ok(runtime)
    }

    /// Loads `path` as the main ES module, evaluates it, then drives the event loop until
    /// it is idle. A relative path is taken from the project root. A runtime has one main
    /// module: a second one with another path fails to load.
    ///
    /// # Errors
    /// `Script` with kind `Load` if the module or an import of it cannot be resolved, read,
    /// parsed or linked; kind `Uncaught` if evaluation throws, a top-level await never
    /// settles, or a callback throws or a rejection goes unhandled before the loop is idle;
    /// `Terminated` after an interrupt; `Failed` once the runtime has failed (see
    /// [`Runtime`]).
    pub fn run_main_module(&mut self, path: &Path) -> Result<ModuleHandle, EngineError> {
        self.usable()?;
        let path = self.loader.project_root().join(path);
        let url = std::fs::canonicalize(&path)
            .ok()
            .and_then(|real| Url::from_file_path(real).ok())
            .ok_or_else(|| {
                load_error(&CodedError::new(
                    "Error",
                    "ERR_MODULE_NOT_FOUND",
                    format!("Cannot find module '{}'", path.display()),
                ))
            })?;
        let main_path = path.to_string_lossy().into_owned();
        self.load_and_evaluate(Entry::Main(url), Some(&main_path))
    }

    /// `process.argv[1]`, as Node sets it for its main module.
    fn set_main_path(&mut self, path: &str) -> Result<(), EngineError> {
        let path = serde_json::Value::from(path);
        let script =
            format!("globalThis[Symbol.for('compact-engine.internal')].setMainPath({path});");
        self.execute_script("compact-engine:main-path", script)
            .map(drop)
    }

    /// As [`run_main_module`](Self::run_main_module), for source text under `specifier`,
    /// whose scheme becomes `engine-main:`. Its relative imports resolve against the
    /// project root and its bare imports from it.
    ///
    /// # Errors
    /// As [`run_main_module`](Self::run_main_module).
    pub fn run_main_code(
        &mut self,
        specifier: &str,
        source: impl Into<Cow<'static, str>>,
    ) -> Result<ModuleHandle, EngineError> {
        self.usable()?;
        let prefix = format!("{MAIN_CODE_SCHEME}:");
        let specifier = if specifier.starts_with(&prefix) {
            specifier.to_owned()
        } else {
            format!("{prefix}{specifier}")
        };
        let url = Url::parse(&specifier).map_err(|error| {
            load_error(&CodedError::new(
                "TypeError",
                "ERR_INVALID_URL",
                format!("Invalid main specifier {specifier}: {error}"),
            ))
        })?;
        let main_path = url.to_string();
        self.load_and_evaluate(
            Entry::Code(url, module_code(source.into())),
            Some(&main_path),
        )
    }

    /// Loads and evaluates a side module, resolved from the project root as a bare or
    /// relative specifier, then drives the event loop until it is idle. No
    /// [`ModuleHook`](crate::ModuleHook) runs: this is not an import from JS.
    ///
    /// # Errors
    /// As [`run_main_module`](Self::run_main_module).
    pub fn import(&mut self, specifier: &str) -> Result<ModuleHandle, EngineError> {
        self.usable()?;
        let url = self
            .loader
            .resolve_from_root(specifier)
            .map_err(|error| load_error(&error))?;
        self.load_and_evaluate(Entry::Side(url), None)
    }

    /// Calls `export` of `module` with `args`. If it returns a promise, drives the event
    /// loop until that promise settles, and no further: work it left queued runs on the
    /// next call that drives the loop.
    ///
    /// # Errors
    /// `NoSuchExport` or `NotCallable` for a bad export; `Convert` for an argument V8
    /// refuses; `Script` with kind `Uncaught` if the call throws or rejects, or another
    /// rejection goes unhandled meanwhile; `Unsettled` if the loop goes idle with the
    /// promise pending; `Terminated` after an interrupt; `Failed` as for
    /// [`run_main_module`](Self::run_main_module).
    pub fn call(
        &mut self,
        module: &ModuleHandle,
        export: &str,
        args: &[Arg],
    ) -> Result<JsValue, EngineError> {
        let (function, args) = self.enter(|js| prepare_call(js, module, export, args))??;
        let result = self.block_on(|js| {
            Box::pin(async move {
                let call = Box::pin(js.call_with_args(&function, &args));
                js.with_event_loop_promise(call, PollEventLoopOptions::default())
                    .await
            })
        })?;
        result
            .map(JsValue)
            .map_err(|core| self.loop_error(ScriptErrorKind::Uncaught, core))
    }

    /// `main_path` becomes `process.argv[1]` once the module has loaded, before it runs.
    fn load_and_evaluate(
        &mut self,
        entry: Entry,
        main_path: Option<&str>,
    ) -> Result<ModuleHandle, EngineError> {
        let url = entry.url().clone();
        let loaded = self.block_on(|js| {
            Box::pin(async move {
                match entry {
                    Entry::Main(url) => js.load_main_es_module(&url).await,
                    Entry::Code(url, code) => js.load_main_es_module_from_code(&url, code).await,
                    Entry::Side(url) => js.load_side_es_module(&url).await,
                }
            })
        })?;
        let kind = if self.threw.contains(&url) {
            ScriptErrorKind::Uncaught
        } else {
            ScriptErrorKind::Load
        };
        let id = loaded.map_err(|core| self.loop_error(kind, core))?;
        if let Some(path) = main_path {
            self.set_main_path(path)?;
        }
        let settled = Rc::new(Cell::new(false));
        let evaluation_settled = Rc::clone(&settled);
        let evaluated = self.block_on(|js| {
            Box::pin(async move {
                let evaluation = js.mod_evaluate(id);
                let evaluation = Box::pin(async move {
                    let result = evaluation.await;
                    evaluation_settled.set(true);
                    result
                });
                // Never `with_event_loop_future`: it drops the loop's result, so a top-level
                // await that never settles would hang.
                js.with_event_loop_promise(evaluation, PollEventLoopOptions::default())
                    .await?;
                js.run_event_loop(PollEventLoopOptions::default()).await
            })
        })?;
        if let Err(core) = evaluated {
            // An error before the evaluation settled means its settling job was dropped
            // or never comes: `deno_core` then retries a pending evaluation forever.
            if !settled.get() {
                self.failed = true;
            }
            self.threw.insert(url);
            return Err(self.loop_error(ScriptErrorKind::Uncaught, core));
        }
        Ok(ModuleHandle {
            id,
            url,
            _thread: PhantomData,
        })
    }

    /// Runs a classic script and returns its completion value. A dynamic `import()` in it
    /// resolves as if the script were the file `name`, taken from the project root when
    /// relative.
    ///
    /// # Errors
    /// `Script` with kind `Uncaught` if it throws, `Terminated` after an interrupt, `Failed`
    /// once the runtime has failed.
    pub fn execute_script(
        &mut self,
        name: &str,
        source: impl Into<Cow<'static, str>>,
    ) -> Result<JsValue, EngineError> {
        let source = module_code(source.into());
        let result = self.enter(|js| js.execute_script(name.to_owned(), source))?;
        result
            .map(JsValue)
            .map_err(|js_error| self.script_error(&js_error))
    }

    /// Drives the event loop until no timer, op or dynamic import is pending. After an
    /// uncaught error, the next call resumes the work still queued (see [`Runtime`]).
    ///
    /// # Errors
    /// `Script` with kind `Uncaught` for an exception in a callback, an unhandled rejection
    /// or a top-level await that never settles; `Terminated` after an interrupt; `Failed`
    /// once the runtime has failed (see [`Runtime`]); `Core` for a `deno_core` failure with
    /// no JS error behind it.
    pub fn run_event_loop(&mut self) -> Result<(), EngineError> {
        let result = self.block_on(|js| {
            Box::pin(async move { js.run_event_loop(PollEventLoopOptions::default()).await })
        })?;
        result.map_err(|core| self.loop_error(ScriptErrorKind::Uncaught, core))
    }

    /// The value as JSON, through `JSON.stringify`: `undefined` gives `null`.
    ///
    /// # Errors
    /// `Convert` if `JSON.stringify` throws, as it does on a `BigInt` or a cycle, and for
    /// nesting of 128 or deeper or a string holding a lone surrogate, which `serde_json`
    /// refuses to parse;
    /// `Terminated` after an interrupt, also one that lands inside a `toJSON` or a getter.
    pub fn value_json(&mut self, value: &JsValue) -> Result<serde_json::Value, EngineError> {
        let text = self.with_value(value, |scope, local| {
            v8::tc_scope!(let scope, scope);
            match v8::json::stringify(scope, local) {
                Some(text) if !scope.has_caught() => Ok(text.to_rust_string_lossy(scope)),
                _ => Err(EngineError::Convert {
                    reason: scope.exception().map_or_else(
                        || "JSON.stringify failed".to_owned(),
                        |exception| exception.to_rust_string_lossy(scope),
                    ),
                }),
            }
        })??;
        if text == "undefined" {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text).map_err(|error| EngineError::Convert {
            reason: error.to_string(),
        })
    }

    /// The bytes of an `ArrayBuffer` or of any view on one (`Uint8Array`, `Buffer`,
    /// `DataView`, ...), copied.
    ///
    /// # Errors
    /// `Convert` for any other value.
    pub fn value_bytes(&mut self, value: &JsValue) -> Result<Vec<u8>, EngineError> {
        self.with_value(value, |scope, local| {
            let view = if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(local) {
                let length = buffer.byte_length();
                v8::Uint8Array::new(scope, buffer, 0, length).map(Into::into)
            } else {
                v8::Local::<v8::ArrayBufferView>::try_from(local).ok()
            };
            let view = view.ok_or_else(|| EngineError::Convert {
                reason: "the value is not an ArrayBuffer or a view on one".to_owned(),
            })?;
            let mut bytes = vec![0; view.byte_length()];
            view.copy_contents(&mut bytes);
            Ok(bytes)
        })?
    }

    /// The value, which must be a JS string.
    ///
    /// # Errors
    /// `Convert` for any other value.
    pub fn value_string(&mut self, value: &JsValue) -> Result<String, EngineError> {
        self.with_value(value, |scope, local| {
            if local.is_string() {
                Ok(local.to_rust_string_lossy(scope))
            } else {
                Err(EngineError::Convert {
                    reason: "the value is not a string".to_owned(),
                })
            }
        })?
    }

    /// The value as `T`, read through its JSON form, so `T` is checked exactly as
    /// `serde_json::from_value` checks it: an integer out of `T`'s range, a fraction for an
    /// integer type, or a number for a `bool` is refused, never cast. One exception: an
    /// `f64` target rounds an integer past 2^53, as `serde_json` reads any integer into it.
    ///
    /// The JSON form takes an object's own enumerable string-keyed properties, as
    /// `Object.keys`, and `undefined` as `null`; it does not call `toJSON`. A `Number` that
    /// holds an integer, and a `BigInt` within the `i64` or `u64` range, give an integer.
    /// `-0` reads as `0`; an `f64` target therefore gets `+0.0`, losing the sign.
    ///
    /// # Errors
    /// `Convert` if the value does not fit `T`, if a getter or proxy trap throws, or for
    /// what JSON cannot hold exactly: `NaN`, `Infinity`, a `BigInt` beyond `i64` and `u64`,
    /// a symbol, a function, an `ArrayBuffer` or a view on one (read those with
    /// [`value_bytes`](Self::value_bytes)), an object whose state is not in its keys (a
    /// `Map`, `Set`, `WeakMap`, `WeakSet`, `Date`, `RegExp`, `Error`, `Promise`, boxed
    /// primitive or `SharedArrayBuffer`; a class instance reads as its own keys), nesting deeper than 128, or more than 1,000,000
    /// nodes in all (array elements, holes included, object entries and scalars), refused
    /// before the walk when an array's length alone is over. `Terminated` after an
    /// interrupt, also one that lands inside a getter or during the walk.
    pub fn deserialize<T: serde::de::DeserializeOwned>(
        &mut self,
        value: &JsValue,
    ) -> Result<T, EngineError> {
        let shared = Arc::clone(&self.interrupt.shared);
        let terminated = move || shared.is_terminated();
        let json = self.with_value(value, |scope, local| {
            v8::tc_scope!(let scope, scope);
            let mut walk = convert::Walk::new(&terminated);
            convert::to_json(scope, local, 0, &mut walk).map_err(|reason| EngineError::Convert {
                reason: reason
                    .or_else(|| {
                        scope
                            .exception()
                            .map(|exception| exception.to_rust_string_lossy(scope))
                    })
                    .unwrap_or_else(|| "the conversion was cut short".to_owned()),
            })
        })??;
        serde_json::from_value(json).map_err(|error| EngineError::Convert {
            reason: error.to_string(),
        })
    }

    /// Console output captured since the last call. Empty unless the console is
    /// [`Console::Capture`].
    pub fn take_output(&mut self) -> Output {
        match self.console.try_borrow_mut().as_deref_mut() {
            Ok(ConsoleTarget::Capture(output)) => std::mem::take(output),
            _ => Output::default(),
        }
    }

    /// Capability use recorded so far, sorted by capability then kind. Empty unless
    /// [`RuntimeBuilder::trace`](crate::RuntimeBuilder::trace) was on. A builtin import
    /// that a [`ModuleHook`](crate::ModuleHook) replaced is not recorded.
    ///
    /// Advisory: the recorder is reachable from JS, so a script can add entries, reach a
    /// shim without one, or delete a watched global's getter.
    ///
    /// # Panics
    /// If the caller holds a mutable borrow of [`op_state`](Self::op_state).
    pub fn trace(&self) -> Vec<TraceEntry> {
        let state = self.op_state();
        let state = state.borrow();
        let Some(host) = state.try_borrow::<HostState>() else {
            return Vec::new();
        };
        let mut entries: Vec<TraceEntry> = host
            .trace
            .iter()
            .map(|((kind, capability), count)| TraceEntry {
                capability: capability.clone(),
                kind: *kind,
                count: *count,
            })
            .collect();
        entries.sort_by(|a, b| a.capability.cmp(&b.capability).then(a.kind.cmp(&b.kind)));
        entries
    }

    /// Per-runtime state that ops read; consumer extensions put theirs here. Drop every
    /// borrow of it before the next engine call: an op that meets a held borrow panics,
    /// which aborts the process.
    #[must_use]
    pub fn op_state(&self) -> Rc<RefCell<OpState>> {
        self.js_ref().op_state()
    }

    /// A handle that stops this runtime from any thread.
    #[must_use]
    pub fn interrupt_handle(&self) -> InterruptHandle {
        self.interrupt.clone()
    }

    /// Runs `f` on the underlying `JsRuntime`, inside this runtime's tokio context, so JS
    /// it runs may create timers. A terminate that lands inside `f` makes the call return
    /// `Terminated`.
    ///
    /// The engine's guarantees end at this call. Never create a second `JsRuntime` on this
    /// thread and never set V8 flags: both break every runtime in the process. `f` must
    /// not drive the event loop: timers fire only under the engine's own loop-driving
    /// calls, so such a drive with a timer pending never returns, and
    /// [`InterruptHandle::terminate`] cannot end it.
    ///
    /// # Errors
    /// `Terminated` after an interrupt, `Failed` once the runtime has failed.
    pub fn with_js_runtime<R>(
        &mut self,
        f: impl FnOnce(&mut JsRuntime) -> R,
    ) -> Result<R, EngineError> {
        self.enter(f)
    }

    fn js_ref(&self) -> &JsRuntime {
        self.js.as_ref().expect("the JsRuntime lives until drop")
    }

    fn terminated(&self) -> bool {
        self.interrupt.shared.is_terminated()
    }

    /// `Terminated` or `Failed` when the runtime may run no more JS.
    fn usable(&self) -> Result<(), EngineError> {
        if self.terminated() {
            Err(EngineError::Terminated)
        } else if self.failed {
            Err(EngineError::Failed)
        } else {
            Ok(())
        }
    }

    /// Runs `f` inside the tokio context, unless the runtime was terminated or failed. A
    /// terminate that lands inside `f` wins over whatever `f` returned: the JS it ran was
    /// cut short.
    fn enter<R>(&mut self, f: impl FnOnce(&mut JsRuntime) -> R) -> Result<R, EngineError> {
        self.usable()?;
        let js = self.js.as_mut().expect("the JsRuntime lives until drop");
        let result = {
            let _context = tokio_runtime(self.tokio.as_ref()).enter();
            f(js)
        };
        if self.terminated() {
            return Err(EngineError::Terminated);
        }
        Ok(result)
    }

    /// Drives the future `f` builds to completion, unless the runtime was terminated or
    /// failed.
    ///
    /// The flag is checked around every poll, and `terminate` wakes the poll: V8 resumes
    /// JS once a terminated callback unwinds, so the loop must not be driven again.
    fn block_on<R>(
        &mut self,
        f: impl for<'js> FnOnce(&'js mut JsRuntime) -> Pin<Box<dyn Future<Output = R> + 'js>>,
    ) -> Result<R, EngineError> {
        self.usable()?;
        // Inside another runtime's `block_on` or task, tokio panics; tokio cannot tell
        // that apart from a bare `enter` guard, so both are refused.
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(EngineError::NestedRuntime);
        }
        let shared = Arc::clone(&self.interrupt.shared);
        let js = self.js.as_mut().expect("the JsRuntime lives until drop");
        let mut future = f(js);
        tokio_runtime(self.tokio.as_ref()).block_on(std::future::poll_fn(|context| {
            shared.register(context.waker());
            if shared.is_terminated() {
                return Poll::Ready(Err(EngineError::Terminated));
            }
            let poll = future.as_mut().poll(context);
            if shared.is_terminated() {
                return Poll::Ready(Err(EngineError::Terminated));
            }
            poll.map(Ok)
        }))
    }

    fn with_value<R>(
        &mut self,
        value: &JsValue,
        f: impl for<'s, 'i> FnOnce(&mut v8::PinScope<'s, 'i>, v8::Local<'s, v8::Value>) -> R,
    ) -> Result<R, EngineError> {
        self.enter(|js| {
            deno_core::scope!(scope, js);
            let local = v8::Local::new(scope, &value.0);
            f(scope, local)
        })
    }

    /// The flag decides, never the error text: a terminated isolate reports a plain JS
    /// error.
    fn script_error(&self, js_error: &JsError) -> EngineError {
        if self.terminated() {
            return EngineError::Terminated;
        }
        ScriptError::from_js(ScriptErrorKind::Uncaught, js_error).into()
    }

    /// Maps an error from a call that drove the event loop, and marks the runtime failed
    /// when `deno_core` will report the same stall on every later drive.
    fn loop_error(&mut self, kind: ScriptErrorKind, core: CoreError) -> EngineError {
        if self.terminated() {
            return EngineError::Terminated;
        }
        match &*core.0 {
            CoreErrorKind::ModuleEvaluationDeadlock => {
                self.failed = true;
                return EngineError::Failed;
            }
            CoreErrorKind::Js(js) if is_stalled_top_level_await(js) => self.failed = true,
            _ => {}
        }
        error::from_core(kind, core)
    }
}

/// V8's report of a module whose top-level await can never settle. `deno_core` reports it
/// again on every later drive of the loop. It names the module in a frame; a script that
/// throws the same text as a string has none.
fn is_stalled_top_level_await(error: &JsError) -> bool {
    error.name.is_none()
        && !error.frames.is_empty()
        && strip_uncaught(&error.exception_message) == "Top-level await promise never resolved"
}

fn tokio_runtime(tokio: Option<&tokio::runtime::Runtime>) -> &tokio::runtime::Runtime {
    tokio.expect("the tokio runtime lives until drop")
}

impl Drop for Runtime {
    fn drop(&mut self) {
        JS_THREAD_ISOLATE.with_borrow_mut(|slot| *slot = None);
        let Some(tokio) = self.tokio.take() else {
            return;
        };
        {
            let _context = tokio.enter();
            drop(self.js.take());
        }
        // A plain drop blocks, and panics inside another runtime's async context.
        tokio.shutdown_background();
    }
}

thread_local! {
    /// The isolate of this JS thread's runtime, for [`terminate_again`].
    static JS_THREAD_ISOLATE: RefCell<Option<v8::IsolateHandle>> = const { RefCell::new(None) };
}

/// Requests termination of the next JS this thread runs. A V8 interrupt callback, so it
/// runs on the JS thread at a stack check.
extern "C" fn terminate_again(_isolate: v8::UnsafeRawIsolatePtr, _data: *mut c_void) {
    JS_THREAD_ISOLATE.with_borrow(|isolate| {
        if let Some(isolate) = isolate {
            isolate.terminate_execution();
        }
    });
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place that creates a JsRuntime, on a JS thread"
)]
fn create(options: RuntimeOptions) -> Result<JsRuntime, CoreError> {
    JsRuntime::try_new(options)
}

fn module_code(source: Cow<'static, str>) -> ModuleCodeString {
    match source {
        Cow::Borrowed(text) => ModuleCodeString::from_static(text),
        Cow::Owned(text) => text.into(),
    }
}

enum Entry {
    Main(Url),
    Code(Url, ModuleCodeString),
    Side(Url),
}

impl Entry {
    fn url(&self) -> &Url {
        match self {
            Self::Main(url) | Self::Code(url, _) | Self::Side(url) => url,
        }
    }
}

fn load_error(error: &CodedError) -> EngineError {
    ScriptError::from_class(ScriptErrorKind::Load, error).into()
}

type PreparedCall = (v8::Global<v8::Function>, Vec<v8::Global<v8::Value>>);

/// Looks up the export and converts the arguments, in one V8 scope.
fn prepare_call(
    js: &mut JsRuntime,
    module: &ModuleHandle,
    export: &str,
    args: &[Arg],
) -> Result<PreparedCall, EngineError> {
    let namespace = js
        .get_module_namespace(module.id)
        .map_err(EngineError::Core)?;
    deno_core::scope!(scope, js);
    let namespace = v8::Local::new(scope, namespace);
    v8::tc_scope!(let scope, scope);
    let key = v8::String::new(scope, export).ok_or_else(|| EngineError::Convert {
        reason: format!("export name {export} is too long"),
    })?;
    let has = namespace.has(scope, key.into());
    let value = namespace.get(scope, key.into());
    if let Some(exception) = scope.exception() {
        let error = JsError::from_v8_exception(scope, exception);
        return Err(ScriptError::from_js(ScriptErrorKind::Uncaught, &error).into());
    }
    if has != Some(true) {
        return Err(EngineError::NoSuchExport {
            module: module.url.clone(),
            export: export.to_owned(),
        });
    }
    let function = value
        .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
        .ok_or_else(|| EngineError::NotCallable {
            module: module.url.clone(),
            export: export.to_owned(),
        })?;
    let function = v8::Global::new(scope, function);
    let args = args
        .iter()
        .map(|arg| arg.to_v8(scope).map(|value| v8::Global::new(scope, value)))
        .collect::<Result<_, _>>()?;
    Ok((function, args))
}

/// A module loaded into a runtime. It cannot leave its JS thread, so it cannot reach
/// another runtime's [`Runtime::call`].
#[derive(Debug)]
pub struct ModuleHandle {
    id: ModuleId,
    url: Url,
    _thread: PhantomData<Rc<()>>,
}

impl ModuleHandle {
    /// The module's URL: `file:` for a file, `engine-main:` for main code.
    #[must_use]
    pub fn url(&self) -> &Url {
        &self.url
    }
}

/// An argument to [`Runtime::call`].
#[derive(Debug)]
pub enum Arg {
    /// Objects and arrays arrive as ordinary JS objects and arrays, every key an own data
    /// property. An integer within `Number.MAX_SAFE_INTEGER` (2^53 - 1) either way, and
    /// any float, arrive as a `Number`; a larger integer arrives as a `BigInt`, exactly.
    Json(serde_json::Value),
    /// A fresh `Uint8Array`.
    Bytes(Vec<u8>),
    /// A value this runtime returned earlier, passed as is.
    Value(JsValue),
}

impl Arg {
    fn to_v8<'s>(
        &self,
        scope: &mut v8::PinScope<'s, '_>,
    ) -> Result<v8::Local<'s, v8::Value>, EngineError> {
        match self {
            Self::Json(value) => {
                convert::from_json(scope, value).map_err(|reason| EngineError::Convert { reason })
            }
            Self::Bytes(bytes) => {
                let length = bytes.len();
                let store =
                    v8::ArrayBuffer::new_backing_store_from_vec(bytes.clone()).make_shared();
                let buffer = v8::ArrayBuffer::with_backing_store(scope, &store);
                v8::Uint8Array::new(scope, buffer, 0, length)
                    .map(Into::into)
                    .ok_or_else(|| EngineError::Convert {
                        reason: "V8 refused a Uint8Array".to_owned(),
                    })
            }
            Self::Value(value) => Ok(v8::Local::new(scope, &value.0)),
        }
    }
}

/// Stops a runtime from any thread: the JS running now ends within one V8 interrupt check,
/// the call driving it returns [`EngineError::Terminated`] without running queued
/// callbacks, and every later call on that runtime returns `Terminated`.
///
/// A host write that blocks is not interrupted: `process.stdout.write` under
/// [`Console::Inherit`] into a pipe nobody reads holds the JS thread until the pipe
/// drains. The engine's own file reads refuse anything but a regular file. On Unix they
/// cannot block: the opened handle is checked. Elsewhere the check is by path, so a file
/// swapped for a FIFO after the check can block.
#[derive(Clone)]
pub struct InterruptHandle {
    isolate: v8::IsolateHandle,
    shared: Arc<Interrupt>,
}

impl InterruptHandle {
    /// Terminates the runtime and returns at once, without waiting for the JS thread.
    pub fn terminate(&self) {
        self.shared.terminated.store(true, Ordering::SeqCst);
        self.isolate.terminate_execution();
        // deno_core finishes the event-loop tick after a terminated promise job; this
        // stops the next JS that tick would run.
        self.isolate
            .request_interrupt(terminate_again, std::ptr::null_mut());
        if let Some(waker) = self.shared.waker().take() {
            waker.wake();
        }
    }
}

/// State an [`InterruptHandle`] shares with the JS thread's event-loop poll.
#[derive(Default)]
struct Interrupt {
    terminated: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Interrupt {
    fn is_terminated(&self) -> bool {
        self.terminated.load(Ordering::SeqCst)
    }

    fn waker(&self) -> std::sync::MutexGuard<'_, Option<Waker>> {
        self.waker.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn register(&self, waker: &Waker) {
        let mut slot = self.waker();
        if !slot.as_ref().is_some_and(|held| held.will_wake(waker)) {
            *slot = Some(waker.clone());
        }
    }
}

/// How often a script used one host capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceEntry {
    /// `node:fs` for a builtin module, `node:net.connect` or `process.exit` for an inert
    /// stand-in, `fetch` for an absent global.
    pub capability: String,
    /// What kind of capability it is.
    pub kind: TraceKind,
    /// Uses since the runtime was built.
    pub count: u64,
}

/// The kinds of capability [`Runtime::trace`] records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TraceKind {
    /// A builtin module the engine implements, imported or required.
    Shim,
    /// A stand-in that throws when called: a module, an export or a member.
    Inert,
    /// A web global the engine does not define, read.
    AbsentGlobal,
}

/// Console text captured by [`Console::Capture`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// Text written to [`Stream::Stdout`](crate::Stream::Stdout).
    pub stdout: String,
    /// Text written to [`Stream::Stderr`](crate::Stream::Stderr).
    pub stderr: String,
}

/// A JS value held for the runtime that made it. It cannot leave its JS thread, and one
/// dropped after its runtime is harmless.
pub struct JsValue(pub(crate) v8::Global<v8::Value>);

impl std::fmt::Debug for JsValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JsValue(..)")
    }
}
