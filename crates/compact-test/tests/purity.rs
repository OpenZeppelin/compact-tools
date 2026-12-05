//! Source scans for rules a lint cannot hold without replacing the root `clippy.toml`.

use std::path::{Path, PathBuf};

fn files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path, extension));
        } else if path.extension().is_some_and(|ext| ext == extension) {
            found.push(path);
        }
    }
    found
}

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// The embedded simulator's sources, linked into the runner.
fn simulator_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../compact-simulate/src")
}

/// Every Rust source of the runner and of the simulator crate it links.
fn rust_sources() -> Vec<PathBuf> {
    let mut sources = files(&src(), "rs");
    sources.extend(files(&simulator_src(), "rs"));
    assert!(sources.iter().any(|path| path.starts_with(simulator_src())));
    sources
}

/// No Node process, and no other: specs and the simulator run in the engine.
#[test]
fn the_runner_and_simulator_spawn_no_process() {
    let mut hits = Vec::new();
    for path in rust_sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        if text.contains("process::Command") {
            hits.push(path.display().to_string());
        }
    }
    assert!(hits.is_empty(), "{hits:#?}");
}

/// Only `main.rs` reads the process; the library takes everything through `RunOptions`,
/// and the simulator crate reads nothing from the process either.
#[test]
fn the_library_reads_no_process_state() {
    let banned = [
        "std::env::",
        "available_parallelism",
        ".is_terminal(",
        "TempDir::new(",
        "tempdir(",
        "current_dir",
        "set_current_dir",
        "Console::Inherit",
        "Cli::parse(",
    ];
    let mut hits = Vec::new();
    for path in rust_sources() {
        if path.ends_with("src/main.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // Unit tests may make temp dirs; the scan covers the code before them.
        let text = text.split("#[cfg(test)]").next().unwrap_or_default();
        for word in banned {
            if text.contains(word) {
                hits.push(format!("{}: {word}", path.display()));
            }
        }
    }
    assert!(hits.is_empty(), "{hits:#?}");
}

/// Every duration and timeout comes from Rust through the ops; runner JS reads no clock.
#[test]
fn runner_js_reads_no_clock() {
    let banned = [
        "Date.now",
        "Ctor.now",
        "DateCtor(",
        "new Date",
        "performance",
        "hrtime",
    ];
    let mut hits = Vec::new();
    for path in files(&src().join("js"), "js") {
        let text = std::fs::read_to_string(&path).unwrap();
        for word in banned {
            if text.contains(word) {
                hits.push(format!("{}: {word}", path.display()));
            }
        }
    }
    assert!(hits.is_empty(), "{hits:#?}");
}
