//! Helpers shared by the integration tests.

#![allow(dead_code, reason = "each test binary uses a subset")]

use std::path::PathBuf;

use compact_engine::deno_core::{Extension, extension};
use compact_engine::{EngineError, Runtime, RuntimeBuilder};

// Extension scripts run before the engine's own bootstrap, so they can still capture
// deno_core's timer API for the tests.
extension!(
    test_timers,
    js = ["ext:test_timers/timers.js" = {
        source = "((core) => {
  globalThis.testTimeout = (callback, ms) => core.createTimer(callback, ms, undefined, false, true, false);
  globalThis.testInterval = (callback, ms) => core.createTimer(callback, ms, undefined, true, true, false);
})(Deno.core);"
    }]
);

/// `testTimeout(callback, ms)` and `testInterval(callback, ms)` as globals.
pub fn timers() -> Extension {
    test_timers::init()
}

/// The crate directory: an absolute directory that always exists.
pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A runtime on the crate directory with the test timers.
pub fn build(builder: RuntimeBuilder) -> Result<Runtime, EngineError> {
    builder
        .project_root(crate_dir())
        .extension(timers())
        .build()
}

/// A directory under `tests/fixtures`.
pub fn fixture(name: &str) -> PathBuf {
    crate_dir().join("tests/fixtures").join(name)
}

/// Builds a runtime on `fixtures/<name>` with the test timers, after `configure`, on a new
/// JS thread; runs `f` on it and joins.
pub fn with_fixture<T: Send + 'static>(
    name: &'static str,
    configure: impl FnOnce(RuntimeBuilder) -> RuntimeBuilder + Send + 'static,
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    compact_engine::run(move |builder| {
        let builder = builder.project_root(fixture(name)).extension(timers());
        f(&mut configure(builder).build()?)
    })?
}

/// Builds a runtime on a new JS thread, runs `f` on it and joins.
pub fn with_runtime<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    compact_engine::run(move |builder| f(&mut build(builder)?))?
}

/// Runs `source` as a script and returns its value as JSON.
pub fn eval_json(runtime: &mut Runtime, source: &str) -> Result<serde_json::Value, EngineError> {
    let value = runtime.execute_script("test.js", source.to_owned())?;
    runtime.value_json(&value)
}
