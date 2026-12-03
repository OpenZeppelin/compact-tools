//! An embedded V8 that runs compiled Compact contracts, their runtime and users'
//! JavaScript with no Node process.
//!
//! `platform` owns the process-wide V8 platform thread and spawns every JS thread.
//! `builder` holds the settings one JS thread's runtime is built from, `runtime` is the
//! synchronous facade over that runtime, and `error` maps `deno_core`'s errors onto the
//! engine's. `host` holds the engine's ops and the bootstrap scripts under `src/js/`,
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

pub use deno_core;

pub use builder::{
    Console, ConsoleSink, ImportKind, ModuleHook, Request, RuntimeBuilder, Stream, Substitution,
};
pub use error::{EngineError, Frame, ScriptError, ScriptErrorKind};
pub use platform::{JsThread, run, spawn};
pub use runtime::{
    Arg, InterruptHandle, JsValue, ModuleHandle, Output, Runtime, TraceEntry, TraceKind,
};
