//! `compact-mock` with a stream that cannot be written. A failed stderr write panics, as
//! `eprintln!` does: exit 101, nothing written or spawned after it. A failed stdout write
//! is reported and exits 2.

#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use assert_cmd::cargo::cargo_bin;
use tempfile::TempDir;

/// Every write to it fails with `ENOSPC`.
const FULL: &str = "/dev/full";

/// Ends the stub's mock rules with one that matches nothing, so `generate` prints a note
/// before it writes anything.
const NOTE_RULE: &str = "\n[[mock.rules]]\nmodules = [\"nomatch/*\"]\n";

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("dirs are created");
    for entry in std::fs::read_dir(from).expect("the fixture is readable") {
        let entry = entry.expect("the entry is readable");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a file type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("the file is copied");
        }
    }
}

/// Every path under `root` with its bytes; directories map to `None`.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("the directory is readable") {
            let path = entry.expect("the entry is readable").path();
            let relative = path.strip_prefix(root).expect("under root").to_owned();
            if path.is_dir() {
                pending.push(path);
                entries.insert(relative, None);
            } else {
                entries.insert(relative, Some(std::fs::read(&path).expect("readable")));
            }
        }
    }
    entries
}

/// A copy of the `toolchain` case with [`NOTE_RULE`] appended, and a `compact` stub that
/// records each call in `calls.log` beside it.
fn project() -> TempDir {
    let root = tempfile::tempdir().expect("a temporary directory");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toolchain");
    let project = root.path().join("proj");
    copy_tree(&fixture.join("src"), &project.join("src"));
    let config = std::fs::read_to_string(fixture.join("compact.toml")).expect("the config");
    std::fs::write(project.join("compact.toml"), config + NOTE_RULE).expect("written");
    let stub = root.path().join("compact");
    std::fs::write(&stub, "#!/bin/sh\necho \"$@\" >> \"$0.log\"\n").expect("the stub");
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("chmod");
    root
}

fn full() -> Stdio {
    Stdio::from(
        File::options()
            .write(true)
            .open(FULL)
            .expect("/dev/full opens"),
    )
}

/// Runs `compact-mock args` in `cwd` with the given stdout and stderr; returns the exit code.
fn run(cwd: &Path, args: &[&str], stdout: Stdio, stderr: Stdio) -> Option<i32> {
    Command::new(cargo_bin("compact-mock"))
        .current_dir(cwd)
        .args(args)
        .env_remove("SKIP_ZK")
        .env_remove("COMPACT_MOCK_COMPACT_BIN")
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .status()
        .expect("compact-mock starts")
        .code()
}

#[test]
fn generate_with_a_failing_stderr_exits_101_and_writes_nothing() {
    let root = project();
    let before = tree(root.path());

    let code = run(
        &root.path().join("proj"),
        &["generate"],
        Stdio::null(),
        full(),
    );

    assert_eq!(code, Some(101));
    assert_eq!(tree(root.path()), before);
}

#[test]
fn build_with_a_failing_stderr_exits_101_before_any_compile() {
    let root = project();
    let stub = root.path().join("compact");
    let before = tree(root.path());

    let code = run(
        &root.path().join("proj"),
        &[
            "build",
            "--compact-bin",
            &stub.to_string_lossy(),
            "MockAlpha",
        ],
        Stdio::null(),
        full(),
    );

    assert_eq!(code, Some(101));
    assert_eq!(tree(root.path()), before);
}

#[test]
fn a_failing_stderr_without_a_config_exits_101() {
    let root = tempfile::tempdir().expect("a temporary directory");

    let code = run(root.path(), &["generate"], Stdio::null(), full());

    assert_eq!(code, Some(101));
    assert_eq!(tree(root.path()), BTreeMap::new());
}

#[test]
fn a_failing_stdout_is_reported_and_exits_2() {
    let root = project();
    let errors = root.path().join("stderr.txt");
    let stderr = File::create(&errors).expect("the stderr file");

    let code = run(
        &root.path().join("proj"),
        &["generate"],
        full(),
        Stdio::from(stderr),
    );

    assert_eq!(code, Some(2));
    let printed = std::fs::read_to_string(&errors).expect("stderr was written");
    assert!(
        printed.ends_with(
            "compact-mock: cannot write to stdout\n  caused by: No space left on device (os error 28)\n"
        ),
        "{printed}"
    );
}
