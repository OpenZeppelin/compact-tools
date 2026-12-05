//! Helpers shared by the integration tests.

#![allow(dead_code, reason = "each test binary uses a subset")]

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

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

/// `Ok` when `dir` has a `node_modules` directory; otherwise the error names the install
/// command, so a missing install fails the test instead of skipping it.
///
/// # Errors
/// The `npm ci` command that installs `dir`.
pub fn require_installed(dir: &Path) -> Result<(), String> {
    if dir.join("node_modules").is_dir() {
        return Ok(());
    }
    let crate_dir = crate_dir();
    let workspace = crate_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(&crate_dir);
    let prefix = dir.strip_prefix(workspace).unwrap_or(dir);
    Err(format!(
        "{} has no node_modules; run: npm ci --ignore-scripts --prefix {}",
        dir.display(),
        prefix.display()
    ))
}

/// Compares a transcript with its reference line by line, so a failure names the step.
///
/// # Errors
/// The 1-based numbers of the lines that differ, a missing or extra line included.
pub fn compare(actual: &str, expected: &str) -> Result<(), Vec<usize>> {
    let actual: Vec<&str> = actual.split('\n').collect();
    let expected: Vec<&str> = expected.split('\n').collect();
    let differing: Vec<usize> = (0..actual.len().max(expected.len()))
        .filter(|&index| actual.get(index) != expected.get(index))
        .map(|index| index + 1)
        .collect();
    if differing.is_empty() {
        Ok(())
    } else {
        Err(differing)
    }
}

/// A hash of every path, file type, file content and link target under `dir`, links not
/// followed. Equal before and after a run means the run changed nothing there.
pub fn tree_hash(dir: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    hash_tree(dir, Path::new(""), &mut hasher);
    hasher.finish()
}

fn hash_tree(root: &Path, relative: &Path, hasher: &mut DefaultHasher) {
    let mut names: Vec<_> = std::fs::read_dir(root.join(relative))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    for name in names {
        let relative = relative.join(name);
        let path = root.join(&relative);
        let metadata = std::fs::symlink_metadata(&path).unwrap();
        relative.hash(hasher);
        if metadata.is_symlink() {
            "link".hash(hasher);
            std::fs::read_link(&path).unwrap().hash(hasher);
        } else if metadata.is_dir() {
            "dir".hash(hasher);
            hash_tree(root, &relative, hasher);
        } else {
            "file".hash(hasher);
            std::fs::read(&path).unwrap().hash(hasher);
        }
    }
}
