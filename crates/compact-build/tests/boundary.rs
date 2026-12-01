//! Textual checks on the library source: what it may read from the process and what it
//! may spawn. Each file is read up to its first `#[cfg(test)]`; `env.rs` and `src/bin`
//! are the allowed readers of process state.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FORBIDDEN: [&str; 6] = [
    "std::env",
    "process::exit",
    "catch_unwind",
    "skip_zk_from_env",
    "binary_from_env",
    "set_current_dir",
];

fn source_files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("src is readable") {
        let path = entry.expect("the entry is readable").path();
        if path.is_dir() {
            source_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Every library file outside `src/bin`, keyed by its path under `src`, with the text
/// before its test module.
fn library_sources() -> BTreeMap<String, String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&src, &mut files);
    files
        .into_iter()
        .map(|path| {
            let relative = path
                .strip_prefix(&src)
                .expect("under src")
                .to_string_lossy()
                .into_owned();
            let text = std::fs::read_to_string(&path).expect("the source is readable");
            let code = text
                .split("#[cfg(test)]")
                .next()
                .unwrap_or_default()
                .to_owned();
            (relative, code)
        })
        .filter(|(relative, _)| !relative.starts_with("bin/"))
        .collect()
}

#[test]
fn the_library_reads_no_process_state_and_never_exits() {
    let offending: Vec<String> = library_sources()
        .iter()
        .filter(|(relative, _)| *relative != "env.rs")
        .flat_map(|(relative, code)| {
            let grouped = code
                .lines()
                .filter(|line| line.trim_start().starts_with("use std::{") && line.contains("env"))
                .map(str::trim)
                .map(move |line| format!("{relative}: {line}"));
            FORBIDDEN
                .iter()
                .filter(|name| code.contains(*name))
                .map(move |name| format!("{relative}: {name}"))
                .chain(grouped)
                .collect::<Vec<_>>()
        })
        .collect();

    assert_eq!(offending, Vec::<String>::new());
}

#[test]
fn the_library_spawns_only_the_compiler_tsc_and_compact_mock_binary() {
    let spawns: Vec<(String, usize, usize)> = library_sources()
        .into_iter()
        .map(|(relative, code)| {
            let plain = code.matches("Command::new(").count();
            let pty = code.matches("pty::run(").count();
            (relative, plain, pty)
        })
        .filter(|(_, plain, pty)| plain + pty > 0)
        .collect();

    assert_eq!(
        spawns,
        [
            ("compile.rs".to_owned(), 0, 1),
            ("mock.rs".to_owned(), 1, 0),
            ("steps.rs".to_owned(), 1, 0),
            ("validate.rs".to_owned(), 1, 0),
        ]
    );
}
