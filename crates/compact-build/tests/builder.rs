//! `compact-builder` end to end, against the stub `compact` and `tsc` in
//! `tests/fixtures/bin`. The builder case runs in its `contracts/` directory.

#![cfg(unix)]

mod support;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use support::{
    Entry, Outcome, Tree, Workspace, assert_files, assert_transcript, bin_dir, changed_files,
    removed, tripwire_dir, without,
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

/// Runs `args` in `contracts/` and returns the outcome with the whole tree before and after.
fn run_tracked(workspace: &Workspace, args: &[&str]) -> (Outcome, Tree, Tree) {
    let before = workspace.snapshot();
    let outcome = run(workspace, args);
    (outcome, before, workspace.snapshot())
}

/// Asserts that every path outside `changed` (each with everything below it) is as it was.
fn assert_untouched_outside(before: &Tree, after: &Tree, changed: &[&str]) {
    assert_eq!(without(after, changed), without(before, changed));
}

/// The outputs a build may create or change in the case's `contracts/`.
const OUTPUTS: [&str; 2] = ["contracts/dist", "contracts/artifacts"];

fn link_text(workspace: &Workspace, relative: &str) -> PathBuf {
    std::fs::read_link(workspace.path().join(relative))
        .unwrap_or_else(|error| panic!("{relative} is not a link: {error}"))
}

fn is_dir(workspace: &Workspace, relative: &str) -> bool {
    std::fs::symlink_metadata(workspace.path().join(relative)).is_ok_and(|meta| meta.is_dir())
}

fn exists(workspace: &Workspace, relative: &str) -> bool {
    std::fs::symlink_metadata(workspace.path().join(relative)).is_ok()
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
            "✖ [BUILD] [1/4] Compiling TypeScript\n[BUILD] ❌ Build failed: {message}\n\n✖ [BUILD] Unexpected error: {message}\n\n"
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

#[test]
fn a_signal_killed_compile_reports_code_null() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/src/Killed.compact", "");

    let outcome = run(&workspace, &["--only", "Killed.compact"]);

    assert_eq!(outcome.code, 1, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "✖ [COMPILE] [1/1] Failed Killed.compact\n\
             ✖ [BUILD] Unexpected error: Failed to compile Killed.compact: compact exited with code null\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(outcome.calls_of("tsc"), Vec::<&str>::new());
    assert!(!exists(&workspace, "contracts/dist"));
}

#[test]
fn compact_builder_forwards_unconsumed_arguments_verbatim() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("SKIP_ZK", "true")
        .args(&[
            "--only",
            "Alpha.compact",
            "--dir=x",
            "-d",
            "",
            "a b",
            "$HOME",
            "*.compact",
            ";",
            "#c",
            "--",
            "--skip-zk",
            "--skip-zk",
        ])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [--skip-zk] [--dir=x] [-d] [] [a b] [$HOME] [*.compact] [;] [#c] [--] [--skip-zk] [--skip-zk] [src/Alpha.compact] [artifacts/Alpha]"
        ]
    );
}

#[test]
fn no_shell_or_coreutils_is_spawned() {
    let workspace = Workspace::new(CASE);
    let tmpdir = tempfile::tempdir().expect("a temporary directory");

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env(
            "PATH",
            format!(
                "{}:{}:/usr/bin:/bin",
                tripwire_dir().display(),
                bin_dir().display()
            ),
        )
        .env("TMPDIR", tmpdir.path())
        .args(&[
            "--clean-dist",
            "--hierarchical",
            "--copy",
            "package.json",
            "--copy",
            "../extra.txt",
        ])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(!outcome.calls.contains("tripwire"), "{}", outcome.calls);
    assert_eq!(
        outcome.calls_of("tsc"),
        ["tsc [--project] [tsconfig.build.json]"]
    );
    assert_eq!(
        std::fs::read_dir(tmpdir.path())
            .expect("the temporary directory")
            .count(),
        0
    );
}

#[test]
fn tsc_inherits_the_environment_unchanged() {
    let workspace = Workspace::new(CASE);

    let outcome = workspace
        .command(BIN)
        .cwd(CWD)
        .env("STUB_ENV", "1")
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env("COMPACT_DIRECTORY", "/x")
        .env("SKIP_ZK", "true")
        .args(&["--only", "Alpha.compact"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    let parent = "env TERM=dumb NO_COLOR=set COMPACT_DIRECTORY=/x SKIP_ZK=true";
    let pty = "env TERM=xterm-256color NO_COLOR=unset COMPACT_DIRECTORY=/x SKIP_ZK=true";
    assert_eq!(
        outcome.calls.lines().collect::<Vec<_>>(),
        [
            "compact [--version]",
            parent,
            "compact [--version]",
            parent,
            "compact [compile] [--version]",
            parent,
            "compact [compile] [--skip-zk] [src/Alpha.compact] [artifacts/Alpha]",
            pty,
            "tsc [--project] [tsconfig.build.json]",
            parent,
        ]
    );
}

#[test]
fn a_full_build_leaves_every_input_byte_identical() {
    let workspace = Workspace::new(CASE);
    workspace.write("README.md", "readme\n");
    workspace.write("contracts/compact.toml", "[profile]\n");
    workspace.write("outside/Linked.compact", "linked\n");
    workspace.link(
        "contracts/src/Linked.compact",
        "../../outside/Linked.compact",
    );

    let (outcome, before, after) = run_tracked(
        &workspace,
        &[
            "--hierarchical",
            "--out",
            "dist",
            "--clean-dist",
            "--copy",
            "package.json",
            "--copy",
            "../README.md",
        ],
    );

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(workspace.read("contracts/dist/README.md"), "readme\n");
}

#[test]
fn compact_builder_excludes_test_artifacts_without_a_compact_toml() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/src/lib/test/artifacts/Generated.compact", "");
    workspace.write("contracts/src/lib/Part.fragment.compact", "");

    let outcome = run(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [--skip-zk] [src/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/MockAlpha.compact] [artifacts/MockAlpha]",
            "compact [compile] [--skip-zk] [src/token/Zeta.compact] [artifacts/token/Zeta]",
        ]
    );
    assert!(!exists(&workspace, "contracts/dist/lib"));
    assert!(is_dir(&workspace, "contracts/dist/token"));
}

#[test]
fn clean_dist_keeps_the_targets_of_symlinks_inside_dist() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/keep.txt", "keep\n");
    workspace.write("contracts/dist/old.txt", "old\n");
    workspace.link("contracts/dist/link", "../../outside");

    let (outcome, before, after) = run_tracked(&workspace, &["--clean-dist", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert!(!exists(&workspace, "contracts/dist/link"));
    assert!(!exists(&workspace, "contracts/dist/old.txt"));
}

#[test]
fn clean_dist_removes_a_regular_file_named_dist() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist", "a file\n");

    let (outcome, before, after) = run_tracked(&workspace, &["--clean-dist", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert!(is_dir(&workspace, "contracts/dist"));
    assert_eq!(
        workspace.read("contracts/dist/Alpha.compact"),
        workspace.read("contracts/src/Alpha.compact")
    );
}

#[test]
fn witness_removal_follows_no_symlink() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/real/witnesses/W.js", "export {};\n");
    workspace.write("outside/w/keep.js", "keep\n");
    workspace.write("outside/tree/witnesses/keep.js", "keep\n");
    workspace.link("contracts/dist/b/witnesses", "../../../outside/w");
    workspace.link("contracts/dist/c", "../../outside/tree");
    workspace.write("outside/kept/keep.js", "keep\n");
    workspace.link(
        "contracts/dist/real/witnesses/out",
        "../../../../outside/kept",
    );

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert!(!exists(&workspace, "contracts/dist/real/witnesses"));
    assert!(is_dir(&workspace, "contracts/dist/real"));
    assert!(!exists(&workspace, "contracts/dist/witnesses"));
    assert!(!exists(&workspace, "contracts/dist/a/witnesses"));
    assert_eq!(
        link_text(&workspace, "contracts/dist/b/witnesses"),
        Path::new("../../../outside/w")
    );
    assert_eq!(
        link_text(&workspace, "contracts/dist/c"),
        Path::new("../../outside/tree")
    );
}

#[test]
fn a_dist_symlink_is_not_descended_for_witness_removal_and_writes_follow_it() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/real_dist/keep.txt", "keep\n");
    workspace.link("contracts/dist", "real_dist");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(
        &before,
        &after,
        &["contracts/real_dist", "contracts/artifacts"],
    );
    assert_eq!(
        link_text(&workspace, "contracts/dist"),
        Path::new("real_dist")
    );
    let real = |relative: &str| format!("contracts/real_dist/{relative}");
    assert_eq!(workspace.read(&real("keep.txt")), "keep\n");
    assert_eq!(workspace.read(&real("witnesses/W.js")), "export {};\n");
    assert_eq!(workspace.read(&real("a/witnesses/X.js")), "export {};\n");
    assert_eq!(
        workspace.read(&real("artifacts/Old/index.js")),
        "export {};\n"
    );
    assert_eq!(
        workspace.read(&real("Alpha.compact")),
        workspace.read("contracts/src/Alpha.compact")
    );
}

#[test]
fn an_absolute_src_with_a_trailing_slash_copies_under_dist() {
    let workspace = Workspace::new(CASE);
    let src = format!("{}/contracts/src/", workspace.path().display());

    let (outcome, before, after) =
        run_tracked(&workspace, &["--src", &src, "--hierarchical", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    let under_dist = format!("contracts/dist/{}", src.trim_start_matches('/'));
    assert_eq!(
        workspace.read(&format!("{under_dist}Alpha.compact")),
        workspace.read("contracts/src/Alpha.compact")
    );
    assert_eq!(
        workspace.read(&format!("{under_dist}token/Zeta.compact")),
        workspace.read("contracts/src/token/Zeta.compact")
    );
}

#[test]
fn a_src_of_dist_never_truncates_its_files() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/A.compact", "a\n");
    workspace.write("contracts/dist/artifacts/X/i.js", "export {};\n");

    let outcome = run(&workspace, &["--src", "dist", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [--skip-zk] [dist/A.compact] [artifacts/A]"]
    );
    assert_eq!(workspace.read("contracts/dist/A.compact"), "a\n");
    assert_eq!(
        workspace.read("contracts/dist/artifacts/X/i.js"),
        "export {};\n"
    );
}

#[test]
fn a_hierarchical_copy_onto_itself_is_that_files_failed_copy() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/A.compact", "a\n");

    let outcome = run(
        &workspace,
        &["--src", "dist", "--hierarchical", "--skip-zk"],
    );

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains(
            "[BUILD] ❌ Build failed: cannot copy <root>/contracts/dist/A.compact to <root>/contracts/dist/A.compact: the destination is the source itself\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(workspace.read("contracts/dist/A.compact"), "a\n");
}

#[test]
fn a_src_of_dot_never_truncates_compact_files_in_dist() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/A.compact", "a\n");

    let outcome = run(&workspace, &["--src", ".", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(workspace.read("contracts/dist/A.compact"), "a\n");
    assert_eq!(
        workspace.read("contracts/dist/Alpha.compact"),
        workspace.read("contracts/src/Alpha.compact")
    );
}

#[test]
fn copying_artifacts_recreates_symlinks_without_following_them() {
    let workspace = Workspace::new(CASE);
    let outside = workspace.path().join("outside");
    let nowhere = workspace.path().join("nowhere");
    workspace.write("outside/keep.txt", "keep\n");
    workspace.link("contracts/src/artifacts/link", &outside);
    workspace.link("contracts/src/artifacts/gone", &nowhere);

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(
        link_text(&workspace, "contracts/dist/artifacts/link"),
        outside
    );
    assert_eq!(
        link_text(&workspace, "contracts/dist/artifacts/gone"),
        nowhere
    );
}

#[test]
fn copying_artifacts_skips_a_fifo() {
    let workspace = Workspace::new(CASE);
    workspace.fifo("contracts/src/artifacts/pipe");
    workspace.fifo("contracts/src/Pipe.compact");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert!(!exists(&workspace, "contracts/dist/artifacts/pipe"));
    assert!(!exists(&workspace, "contracts/dist/Pipe.compact"));
    assert!(!outcome.calls.contains("Pipe"), "{}", outcome.calls);
}

#[test]
fn copying_artifacts_terminates_when_dist_points_into_src_artifacts() {
    let workspace = Workspace::new(CASE);
    workspace.link("contracts/dist", "src/artifacts");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(
        &before,
        &after,
        &["contracts/src/artifacts", "contracts/artifacts"],
    );
    assert_eq!(
        workspace.read("contracts/src/artifacts/artifacts/Old/index.js"),
        "export {};\n"
    );
    assert!(!exists(
        &workspace,
        "contracts/src/artifacts/artifacts/artifacts"
    ));
}

#[test]
fn copying_artifacts_never_copies_dist_into_itself() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/src/artifacts/A/Index.js", "i\n");
    workspace.write("contracts/src/artifacts/A/zz.js", "z\n");
    workspace.link("contracts/dist", "src/artifacts/A");
    let before = workspace.snapshot();

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(!exists(
        &workspace,
        "contracts/src/artifacts/A/artifacts/A/artifacts"
    ));
    let after = workspace.snapshot();
    assert_untouched_outside(
        &before,
        &after,
        &["contracts/src/artifacts/A", "contracts/artifacts"],
    );
    let prefix = "contracts/src/artifacts/A/";
    let written: Vec<&str> = after
        .keys()
        .filter_map(|path| path.strip_prefix(prefix))
        .collect();
    let mut expected = vec![
        "Alpha.compact",
        "Index.js",
        "Zeta.compact",
        "a",
        "a/witnesses",
        "a/witnesses/X.js",
        "artifacts",
        "artifacts/A",
        "artifacts/A/Index.js",
        "artifacts/A/a",
        "artifacts/A/a/witnesses",
        "artifacts/A/a/witnesses/X.js",
        "artifacts/A/index.js",
        "artifacts/A/witnesses",
        "artifacts/A/witnesses/W.js",
        "artifacts/A/zz.js",
        "artifacts/Old",
        "artifacts/Old/index.js",
        "index.js",
        "witnesses",
        "witnesses/W.js",
        "zz.js",
    ];
    expected.sort_unstable();
    assert_eq!(written, expected);
}

#[test]
fn a_missing_src_artifacts_still_creates_dist_artifacts() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/lib/A.compact", "a\n");

    let outcome = run(&workspace, &["--src", "lib", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(is_dir(&workspace, "contracts/dist/artifacts"));
    assert_eq!(
        std::fs::read_dir(workspace.path().join("contracts/dist/artifacts"))
            .expect("dist/artifacts")
            .count(),
        0
    );
}

#[test]
fn copying_artifacts_skips_top_level_dotfiles_and_keeps_nested_ones() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/src/artifacts/Old/.map", "map\n");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(!exists(&workspace, "contracts/dist/artifacts/.cache"));
    assert_eq!(workspace.read("contracts/dist/artifacts/Old/.map"), "map\n");
}

#[test]
fn an_unreadable_artifact_leaves_its_read_only_dist_copy_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new(CASE);
    let source = workspace.path().join("contracts/src/artifacts/Old/key.bin");
    std::fs::write(&source, "v1\n").expect("the source is written");
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    assert_eq!(run(&workspace, &["--skip-zk"]).code, 0);
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    // Root reads a mode-000 file anyway, so there is nothing to refuse.
    let readable = std::fs::read(&source).is_ok();

    let outcome = run(&workspace, &["--skip-zk"]);
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444)).expect("chmod");

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    if readable {
        return;
    }
    assert_eq!(
        workspace.read("contracts/dist/artifacts/Old/key.bin"),
        "v1\n"
    );
    assert_eq!(
        workspace.read("contracts/src/artifacts/Old/key.bin"),
        "v1\n"
    );
}

#[test]
fn a_read_only_artifact_in_dist_is_replaced_like_cp_f() {
    use std::os::unix::fs::PermissionsExt;
    let workspace = Workspace::new(CASE);
    let source = workspace.path().join("contracts/src/artifacts/Old/key.bin");
    let set_source = |bytes: &str| {
        if source.exists() {
            std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o644))
                .expect("chmod");
        }
        std::fs::write(&source, bytes).expect("the source is written");
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    };
    set_source("v1\n");
    assert_eq!(run(&workspace, &["--skip-zk"]).code, 0);
    set_source("v2\n");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(
        workspace.read("contracts/dist/artifacts/Old/key.bin"),
        "v2\n"
    );
    assert_eq!(
        workspace.read("contracts/dist/artifacts/Old/index.js"),
        "export {};\n"
    );
}

#[test]
fn a_copy_error_in_copying_artifacts_still_succeeds() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/artifacts", "a file\n");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome
            .stderr
            .contains("✔ [BUILD] [2/4] Copying artifacts\n"),
        "{}",
        outcome.stderr
    );
    assert_eq!(workspace.read("contracts/dist/artifacts"), "a file\n");
}

#[test]
fn a_flat_copy_error_still_succeeds() {
    let workspace = Workspace::new(CASE);
    std::fs::create_dir_all(workspace.path().join("contracts/dist/Alpha.compact"))
        .expect("a directory where the file goes");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(is_dir(&workspace, "contracts/dist/Alpha.compact"));
    assert_eq!(
        workspace.read("contracts/dist/Zeta.compact"),
        workspace.read("contracts/src/token/Zeta.compact")
    );
}

#[test]
fn the_flat_copy_keeps_the_last_same_named_file_in_name_order() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/src/a/X.compact", "a\n");
    workspace.write("contracts/src/b/X.compact", "b\n");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(workspace.read("contracts/dist/X.compact"), "b\n");
}

#[test]
fn hierarchical_copy_fails_only_when_the_last_selected_copy_fails() {
    let workspace = Workspace::new(CASE);
    std::fs::create_dir_all(workspace.path().join("contracts/dist/Alpha.compact"))
        .expect("a directory where the first file goes");

    let outcome = run(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        workspace.read("contracts/dist/token/Zeta.compact"),
        workspace.read("contracts/src/token/Zeta.compact")
    );

    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/token", "a file\n");

    let outcome = run(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains(
            "[BUILD] ❌ Build failed: cannot copy <root>/contracts/src/token/Zeta.compact to <root>/contracts/dist/token/Zeta.compact: "
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(
        workspace.read("contracts/dist/Alpha.compact"),
        workspace.read("contracts/src/Alpha.compact")
    );
    assert_eq!(workspace.read("contracts/dist/token"), "a file\n");
}

#[test]
fn a_copy_onto_a_symlink_in_dist_follows_it_like_cp() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/Alpha.compact", "old\n");
    workspace.link(
        "contracts/dist/Alpha.compact",
        "../../outside/Alpha.compact",
    );

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        link_text(&workspace, "contracts/dist/Alpha.compact"),
        Path::new("../../outside/Alpha.compact")
    );
    assert_eq!(
        workspace.read("outside/Alpha.compact"),
        workspace.read("contracts/src/Alpha.compact")
    );
}

#[test]
fn a_copy_onto_a_dangling_symlink_in_dist_writes_nothing() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/keep.txt", "keep\n");
    let links = [
        (
            "contracts/dist/Alpha.compact",
            "../../outside/planted.compact",
        ),
        ("contracts/dist/package.json", "../../outside/planted.json"),
        (
            "contracts/dist/artifacts/Old/index.js",
            "../../../../outside/planted.js",
        ),
    ];
    for (link, target) in links {
        workspace.link(link, target);
    }

    let (outcome, before, after) =
        run_tracked(&workspace, &["--skip-zk", "--copy", "package.json"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    for (link, target) in links {
        assert_eq!(
            after.get(link),
            Some(&Entry::Link(PathBuf::from(target))),
            "{link}"
        );
    }
}

#[test]
fn a_hierarchical_copy_onto_a_dangling_symlink_fails_and_writes_nothing() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/keep.txt", "keep\n");
    workspace.link(
        "contracts/dist/token/Zeta.compact",
        "../../../outside/planted.compact",
    );

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains(
            "[BUILD] ❌ Build failed: cannot copy <root>/contracts/src/token/Zeta.compact to <root>/contracts/dist/token/Zeta.compact: the destination is a dangling symlink\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(
        link_text(&workspace, "contracts/dist/token/Zeta.compact"),
        Path::new("../../../outside/planted.compact")
    );
}

#[test]
fn a_fifo_in_dist_is_a_copy_error_and_is_never_opened() {
    let workspace = Workspace::new(CASE);
    let fifos = [
        "contracts/dist/Alpha.compact",
        "contracts/dist/package.json",
        "contracts/dist/artifacts/Old/index.js",
    ];
    for fifo in fifos {
        workspace.fifo(fifo);
    }

    let (outcome, before, after) =
        run_tracked(&workspace, &["--skip-zk", "--copy", "package.json"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    for fifo in fifos {
        assert_eq!(after.get(fifo), Some(&Entry::Special), "{fifo}");
    }
}

#[test]
fn a_hierarchical_copy_onto_a_fifo_fails() {
    let workspace = Workspace::new(CASE);
    workspace.fifo("contracts/dist/token/Zeta.compact");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains(
            "[BUILD] ❌ Build failed: cannot copy <root>/contracts/src/token/Zeta.compact to <root>/contracts/dist/token/Zeta.compact: the destination is a FIFO or device\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(
        after.get("contracts/dist/token/Zeta.compact"),
        Some(&Entry::Special)
    );
}

/// Asserts that stdout holds `line` as one indented step-output line.
fn assert_step_line(outcome: &Outcome, line: &str) {
    assert!(
        outcome.stdout.contains(&format!("\n    {line}\n")),
        "{line:?} missing:\n{}",
        outcome.transcript()
    );
}

#[test]
fn a_dangling_dist_makes_each_copy_step_say_what_it_skipped() {
    let workspace = Workspace::new(CASE);
    workspace.link("contracts/dist", "../outside/made");

    let outcome = run(&workspace, &["--skip-zk", "--copy", "package.json"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_step_line(
        &outcome,
        "skipped every artifact: dist is a dangling symlink",
    );
    assert_step_line(
        &outcome,
        "skipped every .compact file: dist is a dangling symlink",
    );
    assert_step_line(
        &outcome,
        "skipped every --copy file: dist is a dangling symlink",
    );
}

#[test]
fn a_refused_file_in_the_flat_artifact_and_extra_copies_prints_nothing_as_ts_did() {
    let workspace = Workspace::new(CASE);
    workspace.link("contracts/dist/Alpha.compact", "../nowhere");
    workspace.link("contracts/dist/package.json", "../nowhere");
    workspace.fifo("contracts/dist/artifacts/Old/index.js");

    let outcome = run(&workspace, &["--skip-zk", "--copy", "package.json"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        !outcome.stdout.contains("skipped"),
        "{}",
        outcome.transcript()
    );
}

#[test]
fn a_file_at_dist_artifacts_makes_the_artifact_copy_say_so() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/artifacts", "a file\n");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_step_line(
        &outcome,
        "skipped every artifact: dist/artifacts is not a directory",
    );
}

#[test]
fn a_hierarchical_copy_says_why_it_skipped_each_file() {
    type Case = (&'static str, fn(&Workspace), &'static [&'static str]);
    let cases: [Case; 4] = [
        (
            "dangling destination",
            |workspace| workspace.link("contracts/dist/token/Zeta.compact", "../../nowhere"),
            &["skipped dist/token/Zeta.compact: the destination is a dangling symlink"],
        ),
        (
            "FIFO destination",
            |workspace| workspace.fifo("contracts/dist/token/Zeta.compact"),
            &["skipped dist/token/Zeta.compact: the destination is a FIFO or device"],
        ),
        (
            "dangling dist",
            |workspace| workspace.link("contracts/dist", "../outside/made"),
            &[
                "skipped dist/Alpha.compact: dist is a dangling symlink",
                "skipped dist/token/Zeta.compact: dist is a dangling symlink",
            ],
        ),
        (
            "file at a parent",
            |workspace| workspace.write("contracts/dist/token", "a file\n"),
            &["skipped dist/token/Zeta.compact: dist/token is not a directory"],
        ),
    ];
    for (case, setup, lines) in cases {
        let workspace = Workspace::new(CASE);
        setup(&workspace);

        let outcome = run(&workspace, &["--skip-zk", "--hierarchical"]);

        assert_eq!(outcome.code, 2, "{case}: {}", outcome.transcript());
        for line in lines {
            assert_step_line(&outcome, line);
        }
    }
}

#[test]
fn a_hierarchical_copy_onto_its_source_says_so() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist/A.compact", "a\n");

    let outcome = run(
        &workspace,
        &["--src", "dist", "--hierarchical", "--skip-zk"],
    );

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert_step_line(
        &outcome,
        "skipped dist/A.compact: the destination is the source itself",
    );
}

#[test]
fn a_dangling_dist_symlink_is_never_written_through() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/keep.txt", "keep\n");
    workspace.link("contracts/dist", "../outside/made");

    let (outcome, before, after) =
        run_tracked(&workspace, &["--skip-zk", "--copy", "package.json"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &["contracts/artifacts"]);
}

#[test]
fn a_recreated_artifact_symlink_replaces_an_existing_entry_through_a_dist_symlink() {
    let workspace = Workspace::new(CASE);
    workspace.write("real_dist/artifacts/link", "a file\n");
    workspace.link("contracts/dist", "../real_dist");
    workspace.link("contracts/src/artifacts/link", "target-text");

    let outcome = run(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        link_text(&workspace, "contracts/dist"),
        Path::new("../real_dist")
    );
    assert_eq!(
        link_text(&workspace, "real_dist/artifacts/link"),
        Path::new("target-text")
    );
}

#[test]
fn a_regular_file_named_dist_survives_a_build_without_clean_dist() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/dist", "a file\n");

    let (outcome, before, after) = run_tracked(&workspace, &["--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &["contracts/artifacts"]);
    let finished: Vec<&str> = outcome
        .stderr
        .lines()
        .filter(|line| line.starts_with("✔ [BUILD]"))
        .collect();
    assert_eq!(
        finished,
        [
            "✔ [BUILD] [1/4] Compiling TypeScript",
            "✔ [BUILD] [2/4] Copying artifacts",
            "✔ [BUILD] [3/4] Removing witness directories from dist",
            "✔ [BUILD] [4/4] Copying .compact files",
        ]
    );
}

#[test]
fn compact_builder_runs_its_steps_when_no_contract_is_found() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--only", "Nothing.compact", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains(
            "⚠ [COMPILE] No .compact files found in .\n- [BUILD] [1/4] Compiling TypeScript\n"
        ),
        "{}",
        outcome.stderr
    );
    assert!(compile_calls(&outcome).is_empty());
    assert_eq!(workspace.read("contracts/dist/index.js"), "export {};\n");
}

#[test]
fn a_missing_src_is_reported_and_the_build_exits_zero() {
    let workspace = Workspace::new(CASE);

    let outcome = run(&workspace, &["--src", "nope", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome.stderr.contains("\nFailed to read dir: nope "),
        "{}",
        outcome.stderr
    );
    assert!(
        outcome
            .stderr
            .contains("⚠ [COMPILE] No .compact files found in .\n"),
        "{}",
        outcome.stderr
    );
    assert!(is_dir(&workspace, "contracts/dist/artifacts"));
}

#[test]
fn the_dist_copy_keeps_non_utf8_names_byte_for_byte() {
    let raw = |bytes: &[u8]| OsStr::from_bytes(bytes).to_owned();
    for (hierarchical, source, copied) in [
        (false, raw(b"src/N\xff.compact"), raw(b"dist/N\xff.compact")),
        (
            false,
            raw(b"src/d\xff/Sub.compact"),
            raw(b"dist/Sub.compact"),
        ),
        (
            true,
            raw(b"src/d\xff/Sub.compact"),
            raw(b"dist/d\xff/Sub.compact"),
        ),
    ] {
        let workspace = Workspace::new(CASE);
        let contracts = workspace.path().join(CWD);
        std::fs::create_dir_all(contracts.join(&source).parent().expect("a parent")).expect("dirs");
        std::fs::write(contracts.join(&source), "raw\n").expect("the source is written");
        let mut args = vec!["--skip-zk", "--dir", "token"];
        if hierarchical {
            args.push("--hierarchical");
        }

        let (outcome, before, after) = run_tracked(&workspace, &args);

        assert_eq!(outcome.code, 0, "{}", outcome.transcript());
        assert_untouched_outside(&before, &after, &OUTPUTS);
        assert_eq!(
            std::fs::read(contracts.join(&copied)).ok(),
            Some(b"raw\n".to_vec()),
            "{copied:?}"
        );
    }
}

#[test]
fn an_empty_src_ships_nothing_from_the_cwd() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/Root.compact", "root\n");
    workspace.write("contracts/artifacts/Prev/key.bin", "key\n");

    let (outcome, before, after) =
        run_tracked(&workspace, &["--src", "", "--hierarchical", "--skip-zk"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(compile_calls(&outcome).is_empty(), "{}", outcome.calls);
    assert_untouched_outside(&before, &after, &["contracts/dist"]);
    let dist: Vec<(&str, &Entry)> = after
        .iter()
        .filter(|(path, _)| *path == "contracts/dist" || path.starts_with("contracts/dist/"))
        .map(|(path, entry)| (path.as_str(), entry))
        .collect();
    assert_eq!(
        dist,
        [
            ("contracts/dist", &Entry::Dir),
            ("contracts/dist/a", &Entry::Dir),
            ("contracts/dist/artifacts", &Entry::Dir),
            (
                "contracts/dist/index.js",
                &Entry::File(b"export {};\n".to_vec())
            ),
        ]
    );
}

#[test]
fn extra_copies_follow_symlinks_and_skip_dangling_links_fifos_and_nameless_paths() {
    let workspace = Workspace::new(CASE);
    workspace.write("outside/real.txt", "real\n");
    workspace.link("contracts/linked.txt", "../outside/real.txt");
    workspace.link("contracts/dangling.txt", "nowhere");
    workspace.fifo("contracts/pipe");

    let (outcome, before, after) = run_tracked(
        &workspace,
        &[
            "--skip-zk",
            "--copy",
            "linked.txt",
            "--copy",
            "dangling.txt",
            "--copy",
            "pipe",
            "--copy",
            "..",
            "--copy",
            "/",
            "--copy",
            "src",
            "--copy",
            "../extra.txt",
        ],
    );

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_untouched_outside(&before, &after, &OUTPUTS);
    assert_eq!(
        after.get("contracts/dist/linked.txt"),
        Some(&Entry::File(b"real\n".to_vec()))
    );
    assert_eq!(workspace.read("contracts/dist/extra.txt"), "extra\n");
    for skipped in ["dangling.txt", "pipe", "src"] {
        assert!(
            !exists(&workspace, &format!("contracts/dist/{skipped}")),
            "{skipped}"
        );
    }
}

#[test]
fn a_src_holding_a_space_and_a_quote_compiles_and_copies_as_typed() {
    let workspace = Workspace::new(CASE);
    workspace.write("contracts/my src's/A.compact", "a\n");

    let outcome = run(
        &workspace,
        &["--src", "my src's", "--hierarchical", "--skip-zk"],
    );

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [--skip-zk] [my src's/A.compact] [artifacts/A]"]
    );
    assert_eq!(workspace.read("contracts/dist/A.compact"), "a\n");
}

#[test]
fn compact_builder_reads_test_dir_from_the_mock_table() {
    let workspace = Workspace::new(CASE);
    workspace.write(
        "contracts/compact.toml",
        "[mock]\ntest_dir = \"{dir}/spec\"\n",
    );
    workspace.write("contracts/src/lib/spec/artifacts/Generated.compact", "");
    workspace.write("contracts/src/lib/test/artifacts/Kept.compact", "");

    let outcome = run(&workspace, &["--skip-zk", "--hierarchical"]);

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [--skip-zk] [src/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/MockAlpha.compact] [artifacts/MockAlpha]",
            "compact [compile] [--skip-zk] [src/lib/test/artifacts/Kept.compact] [artifacts/lib/test/artifacts/Kept]",
            "compact [compile] [--skip-zk] [src/token/Zeta.compact] [artifacts/token/Zeta]",
        ]
    );
    assert!(!exists(&workspace, "contracts/dist/lib/spec"));
    assert_eq!(
        workspace.read("contracts/dist/lib/test/artifacts/Kept.compact"),
        ""
    );
}
