//! `compact-builder` end to end, against the stub `compact` and `tsc` in
//! `tests/fixtures/bin`. The builder case runs in its `contracts/` directory.

#![cfg(unix)]

mod support;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;

use support::{
    Outcome, Workspace, assert_files, assert_transcript, bin_dir, changed_files, removed,
};

const BIN: &str = "compact-builder";

const CASE: &str = "builder";

const CWD: &str = "contracts";

/// Runs `args` in `contracts/` of a fresh copy of the builder case, after `setup` edits it,
/// then compares the transcript and every file created or changed with `expected/<run>`.
fn assert_run(run: &str, args: &[&str], setup: impl FnOnce(&Workspace)) -> Outcome {
    let workspace = Workspace::new(CASE);
    setup(&workspace);
    let before = workspace.snapshot();
    let outcome = workspace.command(BIN).cwd(CWD).args(args).run();
    let after = workspace.snapshot();
    assert_transcript(CASE, run, &outcome);
    assert_files(CASE, run, &changed_files(&before, &after));
    let gone = removed(&before, &after);
    assert!(
        gone.iter().all(|path| path.starts_with("contracts/dist/")),
        "{run}: removed outside dist: {gone:?}"
    );
    outcome
}

fn compile_calls(outcome: &Outcome) -> Vec<&str> {
    outcome
        .calls_of("compact")
        .into_iter()
        .filter(|line| !line.ends_with("[--version]"))
        .collect()
}

fn run(workspace: &Workspace, args: &[&str]) -> Outcome {
    workspace.command(BIN).cwd(CWD).args(args).run()
}

#[test]
fn a_full_build_runs_every_step_in_order() {
    let outcome = assert_run(
        "full",
        &[
            "--clean-dist",
            "--hierarchical",
            "--skip-zk",
            "--copy",
            "package.json",
            "--copy",
            "../extra.txt",
        ],
        |workspace| workspace.write("contracts/dist/stale.txt", "stale\n"),
    );

    assert_eq!(outcome.code, 0);
}

#[test]
fn the_default_build_copies_compact_files_flat_without_mocks() {
    let outcome = assert_run("default", &["--skip-zk"], |_| {});

    assert_eq!(outcome.code, 0);
}

#[test]
fn a_failed_compile_runs_no_step_and_leaves_dist_untouched() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/keep.txt", "keep\n");
    workspace.write("contracts/src/Fail.compact", "");
    let before = workspace.snapshot();

    let outcome = run(&workspace, &["--clean-dist"]);

    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [BUILD] Unexpected error: Failed to compile Fail.compact: compact exited with code 3\n"),
        "{}",
        outcome.stderr
    );
    assert!(outcome.calls_of("tsc").is_empty());
    assert_eq!(
        workspace.snapshot().get("contracts/dist/keep.txt"),
        before.get("contracts/dist/keep.txt")
    );
}

#[test]
fn a_failed_tsc_exits_one_and_runs_no_later_step() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("STUB_TSC", "fail")
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 1);
    let message = "Command failed: tsc --project tsconfig.build.json";
    assert!(
        outcome.stderr.ends_with(&format!(
            "✖ [BUILD] [1/4] Compiling TypeScript\n[BUILD] ❌ Build failed: {message}\n✖ [BUILD] Unexpected error: {message}\n"
        )),
        "{}",
        outcome.stderr
    );
    assert!(outcome.stdout.ends_with(
        "    src/index.ts(1,7): error TS2322: Type 'string' is not assignable to type 'number'.\n\n"
    ));
    assert!(!workspace.path().join("contracts/dist/artifacts").exists());
}

#[test]
fn a_tsc_killed_by_a_signal_fails_the_build() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("STUB_TSC", "kill")
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 1);
    assert!(
        outcome.stderr.contains("[BUILD] ❌ Build failed"),
        "{}",
        outcome.stderr
    );
    assert!(!workspace.path().join("contracts/dist/artifacts").exists());
}

#[test]
fn a_missing_tsc_exits_two() {
    let workspace = Workspace::new(CASE);
    let empty = tempfile::tempdir().expect("a temporary directory");

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("PATH", empty.path())
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .contains("✖ [BUILD] Unexpected error: cannot run tsc: "),
        "{}",
        outcome.stderr
    );
    assert!(!workspace.path().join("contracts/dist/artifacts").exists());
}

#[test]
fn tsc_warnings_print_yellow_after_the_step() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("STUB_TSC", "warn")
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0);
    assert!(
        outcome.stdout.starts_with("\n    tsc: warning\n"),
        "{}",
        outcome.stdout
    );
}

#[test]
fn help_prints_usage_and_runs_nothing() {
    let workspace = Workspace::new(CASE);
    let before = workspace.snapshot();

    let outcome = run(&workspace, &["--copy", "-x", "-h"]);

    assert_eq!(outcome.code, 0);
    assert!(
        outcome
            .stdout
            .starts_with("Usage: compact-builder [options]\n")
    );
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.calls, "");
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn copy_followed_by_version_prints_the_version() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--copy", "--version"]);

    assert_eq!(outcome.code, 0);
    assert_eq!(
        outcome.stdout,
        format!("compact-builder {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_usage_error_exits_two_without_usage() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--copy"]);

    assert_eq!(outcome.code, 2);
    assert_eq!(
        outcome.stderr,
        "ℹ [BUILD] Compact Builder started\n✖ [BUILD] Unexpected error: --copy flag requires a path\n"
    );
    assert_eq!(outcome.stdout, "");
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_non_utf8_argument_exits_two_before_the_banner() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .args(&[OsStr::from_bytes(b"\xff")])
        .run();

    assert_eq!(outcome.code, 2);
    assert_eq!(
        outcome.stderr,
        "✖ [BUILD] Unexpected error: argument is not valid UTF-8: \u{fffd}\n"
    );
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_usage_error_wins_over_a_toml_parse_error_in_compact_builder() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/compact.toml", "[mock\n");

    let outcome = run(&workspace, &["--dir"]);

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [BUILD] Unexpected error: --dir flag requires a directory name\n")
    );

    let outcome = run(&workspace, &[]);

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .contains("✖ [BUILD] Unexpected error: cannot parse <root>/contracts/compact.toml: ")
    );
}

#[test]
fn clean_dist_runs_after_the_compile_and_deletes_artifacts_compiled_into_dist() {
    let workspace = Workspace::new(CASE);

    let outcome = run(
        &workspace,
        &["--out", "dist", "--clean-dist", "--only", "Alpha.compact"],
    );

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [src/Alpha.compact] [dist/Alpha]"]
    );
    assert!(!workspace.path().join("contracts/dist/Alpha").exists());
}

#[test]
fn compact_builder_forwards_no_mocks_to_compact_compile() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--no-mocks", "--only", "Alpha.compact"]);

    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [--no-mocks] [src/Alpha.compact] [artifacts/Alpha]"]
    );
}

#[test]
fn compact_builder_never_runs_the_mock_step() {
    let workspace = Workspace::new(CASE);
    workspace.write(
        "contracts/compact.toml",
        "[[mock.rules]]\nmodules = [\"lib/*\"]\n",
    );
    workspace.write("contracts/src/lib/test/artifacts/Generated.compact", "");
    workspace.write("contracts/src/lib/Part.fragment.compact", "");

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("COMPACT_MOCK_BINARY", bin_dir().join("compact-mock-stub"))
        .args(&["--skip-zk", "--hierarchical"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(outcome.calls_of("compact-mock-stub").is_empty());
    assert!(!outcome.calls.contains("Generated") && !outcome.calls.contains("Part.fragment"));
    let dist = workspace.path().join("contracts/dist");
    assert!(!dist.join("lib/test/artifacts/Generated.compact").exists());
    assert!(!dist.join("lib/Part.fragment.compact").exists());
    assert!(dist.join("token/Zeta.compact").is_file());
}

#[test]
fn copying_artifacts_reads_src_artifacts_and_ignores_out() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--out", "out2", "--only", "Alpha.compact"]);

    assert_eq!(outcome.code, 0);
    let dist = workspace.path().join("contracts/dist/artifacts");
    assert!(dist.join("Old/index.js").is_file());
    assert!(!dist.join("Alpha").exists());
    assert!(!dist.join(".cache").exists());
}

#[test]
fn the_flat_compact_copy_ignores_dir() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--dir", "token", "--skip-zk"]);

    assert_eq!(outcome.code, 0);
    assert!(
        workspace
            .path()
            .join("contracts/dist/Alpha.compact")
            .is_file()
    );
    assert!(
        workspace
            .path()
            .join("contracts/dist/Zeta.compact")
            .is_file()
    );
}

#[test]
fn bracket_classes_filter_the_copy_but_are_literal_in_discovery() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--skip-zk", "--only", "[AZ]*.compact"]);

    assert_eq!(outcome.code, 0);
    assert!(compile_calls(&outcome).is_empty(), "{}", outcome.calls);
    assert!(
        workspace
            .path()
            .join("contracts/dist/Alpha.compact")
            .is_file()
    );
    assert!(
        workspace
            .path()
            .join("contracts/dist/Zeta.compact")
            .is_file()
    );
}

#[test]
fn clean_dist_unlinks_a_dist_symlink_and_keeps_its_target() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/keep.txt", "keep\n");
    symlink(
        workspace.path().join("outside"),
        workspace.path().join("contracts/dist"),
    )
    .expect("a link");

    let outcome = run(&workspace, &["--clean-dist", "--skip-zk"]);

    assert_eq!(outcome.code, 0);
    let dist = std::fs::symlink_metadata(workspace.path().join("contracts/dist")).expect("dist");
    assert!(dist.is_dir());
    assert_eq!(
        std::fs::read_dir(workspace.path().join("outside"))
            .expect("outside")
            .count(),
        1
    );
}

#[test]
fn a_dotdot_src_with_a_trailing_slash_never_writes_outside_dist() {
    let workspace = Workspace::new(CASE);
    let before = workspace.snapshot();

    let outcome = run(
        &workspace,
        &["--src", "../contracts/src/", "--hierarchical", "--skip-zk"],
    );

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome
            .stderr
            .contains("[BUILD] ❌ Build failed: refusing to copy outside dist: ../contracts/src/"),
        "{}",
        outcome.stderr
    );
    let after = workspace.snapshot();
    for (path, entry) in &before {
        assert_eq!(after.get(path), Some(entry), "{path} changed");
    }
}

#[test]
fn copy_of_a_file_already_in_dist_keeps_its_bytes() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/package.json", "{}\n");

    let outcome = run(&workspace, &["--skip-zk", "--copy", "dist/package.json"]);

    assert_eq!(outcome.code, 0);
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("contracts/dist/package.json"))
            .expect("the file stays"),
        "{}\n"
    );
}
