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

/// Only `main.rs` reads the process; the library takes everything through `RunOptions`.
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
    for path in files(&src(), "rs") {
        if path.ends_with("main.rs") {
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
