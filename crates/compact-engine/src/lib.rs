//! An embedded V8 that runs compiled Compact contracts, their runtime and users'
//! JavaScript with no Node process.
//!
//! `platform` owns the process-wide V8 platform thread and spawns every JS thread.
//! `builder` holds the settings one JS thread's runtime is built from, `runtime` is the
//! synchronous facade over that runtime, `convert` moves values between JS and JSON
//! exactly, and `error` maps `deno_core`'s errors onto the engine's. `host` holds the engine's ops and the bootstrap scripts under `src/js/`,
//! which build the Node-like globals and then remove `Deno` from the global scope.
//! `loader` is the module loader: it serves consumer built-in modules, runs the
//! consumer's hook, and loads files by format; `resolve` holds Node's resolution rules.
//! `cjs` finds a CommonJS file's export names for its ES module facade, `typescript`
//! turns TypeScript into JavaScript at load, `source_map` decides which external source
//! maps may rewrite error frames, and `nesting` guards swc against sources
//! nested deep enough to overflow the stack. `builtins` serves Node's builtin modules as
//! facades over the shims, and `files` holds the read-only file ops behind `node:fs`.
//!
//! The rules V8 imposes, which the API meets by construction: one live runtime per thread,
//! every runtime on a thread descended from the platform thread, and V8 flags set once per
//! process. A crate that creates its own `JsRuntime`, or sets V8 flags, breaks every
//! runtime in the process.
//!
//! # Example
//!
//! Run a module, call its exports, read a value back, match a script error and stop a
//! runaway call from another thread:
//!
//! ```
//! use std::sync::mpsc;
//!
//! use compact_engine::{Arg, Console, EngineError, ScriptErrorKind};
//!
//! fn main() -> Result<(), EngineError> {
//!     let (send_handle, handle) = mpsc::channel();
//!     // The closure runs on a new JS thread and gets that thread's only builder.
//!     let thread = compact_engine::spawn("example", move |builder| {
//!         let mut runtime = builder
//!             .project_root(env!("CARGO_MANIFEST_DIR"))
//!             .console(Console::Capture)
//!             .build()?;
//!         let module = runtime.run_main_code(
//!             "main",
//!             "console.log('loaded');
//!              export const add = (a, b) => a + b;
//!              export const fail = () => { throw new TypeError('bad input'); };
//!              export const spin = () => { for (;;) {} };",
//!         )?;
//!         assert_eq!(runtime.take_output().stdout, "loaded\n");
//!
//!         let sum = runtime.call(&module, "add", &[Arg::Json(2.into()), Arg::Json(3.into())])?;
//!         assert_eq!(runtime.deserialize::<i64>(&sum)?, 5);
//!
//!         let Err(EngineError::Script(error)) = runtime.call(&module, "fail", &[]) else {
//!             panic!("fail did not throw");
//!         };
//!         assert_eq!(error.kind, ScriptErrorKind::Uncaught);
//!         assert_eq!(error.headline(), "TypeError: bad input");
//!
//!         // Another thread terminates the spin, whichever of the two starts first.
//!         send_handle.send(runtime.interrupt_handle()).unwrap();
//!         let stopped = runtime.call(&module, "spin", &[]);
//!         assert!(matches!(stopped, Err(EngineError::Terminated)));
//!         Ok(())
//!     })?;
//!     handle.recv().unwrap().terminate();
//!     thread.join()?
//! }
//! ```
//!
//! A runtime cannot be sent to another thread:
//!
//! ```compile_fail,E0277
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::Runtime>();
//! ```
//!
//! ```
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::InterruptHandle>();
//! ```
//!
//! A module handle, a JS value and a builder cannot leave their JS thread:
//!
//! ```compile_fail,E0277
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::ModuleHandle>();
//! ```
//!
//! ```compile_fail,E0277
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::JsValue>();
//! ```
//!
//! ```compile_fail,E0277
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::RuntimeBuilder>();
//! ```
//!
//! ```
//! fn assert_send<T: Send>() {}
//! assert_send::<compact_engine::ImportKind>();
//! ```
//!
//! A builder cannot build twice:
//!
//! ```compile_fail,E0382
//! compact_engine::run(|builder| {
//!     let first = builder.build();
//!     let second = builder.build();
//! });
//! ```
//!
//! ```no_run
//! compact_engine::run(|builder| {
//!     let first = builder.build();
//! });
//! ```
//!
//! Only [`spawn`] makes a builder:
//!
//! ```compile_fail,E0624
//! let builder = compact_engine::RuntimeBuilder::new();
//! ```

#![forbid(unsafe_code)]

mod builder;
mod builtins;
mod cjs;
mod convert;
mod error;
mod files;
mod host;
mod loader;
mod nesting;
mod platform;
mod resolve;
mod runtime;
mod source_map;
mod typescript;

/// The `deno_core` the engine is built on, for consumer extensions. `#[op2]` and
/// `extension!` expand to `::deno_core` paths, so a crate that defines ops also depends on
/// `deno_core` directly, at this exact version.
pub use deno_core;
/// The URL type of [`ModuleHandle::url`], [`EngineError`] and the module hook.
pub use deno_core::url::Url;

pub use builder::{
    Console, ConsoleSink, ImportKind, ModuleHook, Request, RuntimeBuilder, Stream, Substitution,
};
pub use error::{EngineError, Frame, ScriptError, ScriptErrorKind};
pub use platform::{JsThread, run, spawn};
pub use runtime::{
    Arg, InterruptHandle, JsValue, ModuleHandle, Output, Runtime, TraceEntry, TraceKind,
};

/// The JavaScript of the TypeScript module `source`, types erased in place: every byte
/// offset and line of the output is the input's. There is no fallback to the transform
/// the loader uses for files, so a source that strips here loads with the same
/// positions as a built-in module. `name` stands for the source in messages. swc runs
/// on the calling thread: a source nested near the engine's guard needs a JS thread's
/// stack.
///
/// # Errors
/// [`EngineError::TypeScript`] when `source` does not parse, nests past the engine's
/// guard, or needs code (an enum, a namespace with values, a parameter property,
/// `import x =`). Decorators do not parse.
pub fn strip_types(name: &str, source: &str) -> Result<String, EngineError> {
    typescript::strip_only(name, source).map_err(|message| EngineError::TypeScript {
        name: name.to_owned(),
        message,
    })
}

/// Whether `specifier`, as written in an import, names a Node builtin the engine knows:
/// `fs`, `node:fs`, `fs/promises`, and the prefix-only ones such as `node:test`.
#[must_use]
pub fn is_node_builtin(specifier: &str) -> bool {
    builtins::is_builtin(specifier)
}

/// Compiles and runs the README's first Rust example; compiles the `no_run` one.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExample;
