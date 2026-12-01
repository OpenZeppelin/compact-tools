//! `compact-compiler` end to end, against the stub `compact` in `tests/fixtures/bin`.

#![cfg(unix)]

mod support;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use support::{Outcome, Workspace, assert_files, assert_transcript, bin_dir, changed_files};

const BIN: &str = "compact-compiler";

/// Runs `args` on a fresh copy of `case`, then compares the transcript and every file
/// created or changed with `expected/<run>`.
fn assert_run(case: &str, run: &str, args: &[&str]) -> Outcome {
    let workspace = Workspace::new(case);
    let before = workspace.snapshot();
    let outcome = workspace.command(BIN).args(args).run();
    assert_transcript(case, run, &outcome);
    assert_files(case, run, &changed_files(&before, &workspace.snapshot()));
    outcome
}

fn compile_calls(outcome: &Outcome) -> Vec<&str> {
    outcome
        .calls_of("compact")
        .into_iter()
        .filter(|line| !line.ends_with("[--version]"))
        .collect()
}

#[test]
fn every_file_compiles_and_writes_circuit_info_in_compiler_order() {
    let outcome = assert_run("compiler", "default", &[]);

    assert_eq!(outcome.code, 0);
}

#[test]
fn hierarchical_keeps_the_source_tree_under_out() {
    assert_run(
        "compiler",
        "hierarchical",
        &["--hierarchical", "--out", "out/a"],
    );
}

#[test]
fn the_first_failure_stops_the_run() {
    let outcome = assert_run("first-failure", "default", &[]);

    assert_eq!(outcome.code, 1);
    assert_eq!(compile_calls(&outcome).len(), 2);
}

#[test]
fn a_usage_error_exits_two_and_prints_usage() {
    let outcome = assert_run("compiler", "usage-error", &["--exclude"]);

    assert_eq!(outcome.code, 2);
    assert_eq!(outcome.calls, "");
}

#[test]
fn help_prints_usage_and_runs_nothing() {
    let workspace = Workspace::new("compiler");
    workspace.write("compact.toml", "not [ toml");
    let before = workspace.snapshot();

    for flag in ["--help", "-h"] {
        let outcome = workspace
            .command(BIN)
            .args(&["--dir", "x", flag, "--out"])
            .run();

        assert_eq!(outcome.code, 0);
        assert!(
            outcome
                .stdout
                .starts_with("Usage: compact-compiler [options]\n\nOptions:\n"),
            "{}",
            outcome.stdout
        );
        assert_eq!(outcome.stderr, "");
        assert_eq!(outcome.calls, "");
    }
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn version_prints_the_crate_version_without_calling_compact() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .args(&["--exclude", "-h", "--version"])
        .run();

    assert_eq!(outcome.code, 0);
    assert_eq!(
        outcome.stdout,
        format!("compact-compiler {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_non_utf8_argument_exits_two_before_the_banner() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .args(&[OsStr::from_bytes(b"\xff")])
        .run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .starts_with("✖ [COMPILE] Error: argument is not valid UTF-8: \u{fffd}\n"),
        "{}",
        outcome.stderr
    );
    assert!(!outcome.stderr.contains("Compact compiler started"));
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_missing_compiler_exits_two() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env(
            "COMPACT_BUILD_COMPACT_BIN",
            workspace.path().join("no/compact"),
        )
        .args(&["--dir", "nope"])
        .run();

    assert_eq!(outcome.code, 2);
    assert_eq!(
        outcome.stderr,
        "ℹ [COMPILE] Compact compiler started\n\
         ✖ [COMPILE] Error: 'compact' CLI not found in PATH. Please install the Compact developer tools.\n\
         ℹ [COMPILE] Install with: curl --proto '=https' --tlsv1.2 -LsSf https://github.com/midnightntwrk/compact/releases/latest/download/compact-installer.sh | sh\n"
    );
}

#[test]
fn a_version_call_killed_by_a_signal_is_cli_not_found() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace.command(BIN).env("STUB_KILL_CALL", "1").run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome.stderr.contains("'compact' CLI not found"),
        "{}",
        outcome.stderr
    );
}

#[test]
fn a_failed_second_version_call_is_an_environment_failure() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace.command(BIN).env("STUB_FAIL_CALL", "2").run();

    assert_eq!(outcome.code, 2);
    assert_eq!(
        outcome.stderr,
        "ℹ [COMPILE] Compact compiler started\n\
         ✖ [COMPILE] Environment validation failed: Command failed: <bin>/compact --version\n\
         stub: call 2 failed\n"
    );
    assert_eq!(
        outcome.stdout,
        "\nTroubleshooting:\n  • Check that Compact CLI is installed and in PATH\n  • Verify the specified Compact version exists\n  • Ensure you have proper permissions\n"
    );
    assert_eq!(outcome.calls, "compact [--version]\ncompact [--version]\n");
}

#[test]
fn three_version_calls_run_before_any_compile() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .args(&["+0.30.0", "--dir", "token"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls,
        "compact [--version]\n\
         compact [--version]\n\
         compact [compile] [+0.30.0] [--version]\n\
         compact [compile] [+0.30.0] [src/token/Zeta.compact] [artifacts/Zeta]\n"
    );
    assert!(
        outcome.stderr.starts_with(
            "ℹ [COMPILE] Compact compiler started\n\
             ℹ [COMPILE] TARGET_DIR: token\n\
             ℹ [COMPILE] Compact developer tools: compact 0.2.0\n\
             ℹ [COMPILE] Compact toolchain: 0.30.0\n\
             ℹ [COMPILE] Using toolchain version: 0.30.0\n\
             ℹ [COMPILE] Found 1 .compact file(s) to compile in token/\n"
        ),
        "{}",
        outcome.stderr
    );
}

#[test]
fn a_missing_dir_is_reported_with_the_directory_list() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace.command(BIN).args(&["--dir", "nope"]).run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Error: Target directory src/nope does not exist\n"),
        "{}",
        outcome.stderr
    );
    assert!(outcome.stdout.starts_with("\nAvailable directories:\n"));
    assert!(compile_calls(&outcome).is_empty());
}

#[test]
fn a_missing_src_without_dir_warns_and_exits_zero() {
    let workspace = Workspace::empty();

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 0);
    assert!(
        outcome.stderr.contains("\nFailed to read dir: src "),
        "{}",
        outcome.stderr
    );
    assert!(
        outcome
            .stderr
            .ends_with("⚠ [COMPILE] No .compact files found in .\n")
    );
}

#[test]
fn an_argument_holding_a_space_reaches_compact_as_one_argument() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env("SKIP_ZK", "true")
        .args(&[
            "--only",
            "Alpha*",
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
            "--no-mocks",
        ])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [--skip-zk] [--dir=x] [-d] [] [a b] [$HOME] [*.compact] [;] [#c] [--] [--skip-zk] [src/Alpha.compact] [artifacts/Alpha]"
        ]
    );
}

#[test]
fn skip_zk_other_than_exactly_true_adds_no_flag() {
    let workspace = Workspace::new("compiler");

    for value in ["TRUE", "1", "", " true"] {
        let outcome = workspace.command(BIN).env("SKIP_ZK", value).run();

        assert!(!outcome.calls.contains("[--skip-zk]"), "{value:?}");
    }
}

#[test]
fn a_skip_zk_compile_writes_no_circuit_info() {
    let workspace = Workspace::new("compiler");
    let seeded = "{\"old\": true}\n";
    workspace.write("artifacts/Alpha/circuit-info.json", seeded);

    let outcome = workspace.command(BIN).args(&["--skip-zk"]).run();

    assert_eq!(outcome.code, 0);
    assert!(!outcome.stdout.contains("rows="), "{}", outcome.stdout);
    assert_eq!(
        std::fs::read_to_string(workspace.path().join("artifacts/Alpha/circuit-info.json"))
            .expect("the seeded file stays"),
        seeded
    );
    assert!(
        !workspace
            .path()
            .join("artifacts/Zeta/circuit-info.json")
            .exists()
    );
}

#[test]
fn no_color_in_the_environment_still_writes_circuit_info() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace.command(BIN).env("NO_COLOR", "1").run();

    assert_eq!(outcome.code, 0);
    assert!(
        workspace
            .path()
            .join("artifacts/Alpha/circuit-info.json")
            .is_file()
    );
}

#[test]
fn the_compile_child_gets_term_and_loses_no_color_and_inherits_the_rest() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env("STUB_ENV", "1")
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .env("COMPACT_DIRECTORY", "/x")
        .env("SKIP_ZK", "true")
        .args(&["--only", "Alpha.compact"])
        .run();

    let env_lines: Vec<&str> = outcome
        .calls
        .lines()
        .filter(|line| line.starts_with("env "))
        .collect();
    assert_eq!(
        env_lines,
        [
            "env TERM=dumb NO_COLOR=set COMPACT_DIRECTORY=/x SKIP_ZK=true",
            "env TERM=dumb NO_COLOR=set COMPACT_DIRECTORY=/x SKIP_ZK=true",
            "env TERM=dumb NO_COLOR=set COMPACT_DIRECTORY=/x SKIP_ZK=true",
            "env TERM=xterm-256color NO_COLOR=unset COMPACT_DIRECTORY=/x SKIP_ZK=true",
        ]
    );
}

#[test]
fn the_compile_runs_under_a_500_by_200_pty() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env("STUB_TTY", "1")
        .args(&["--only", "Alpha.compact"])
        .run();

    assert!(
        outcome.calls.contains("\ntty 500 200\n"),
        "{}",
        outcome.calls
    );
}

#[test]
fn a_compile_killed_by_a_signal_exits_one() {
    let workspace = Workspace::new("compiler");
    workspace.write("src/Killed.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--only", "Killed.compact"])
        .run();

    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Compilation failed for file: Killed.compact\n"),
        "{}",
        outcome.stderr
    );
    assert!(
        !workspace
            .path()
            .join("artifacts/Killed/circuit-info.json")
            .exists()
    );
}

#[test]
fn a_compile_that_prints_rows_then_exits_non_zero_writes_no_circuit_info() {
    let workspace = Workspace::new("compiler");
    workspace.write("src/RowsFail.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--only", "RowsFail.compact"])
        .run();

    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .stdout
            .starts_with("      \"zeta\" (k=7, rows=74)\n      \"alpha\" (k=9, rows=301)\n"),
        "{}",
        outcome.stdout
    );
    assert!(!workspace.path().join("artifacts/RowsFail").exists());
}

#[test]
fn the_compiler_defaults_to_compact_on_path() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env_remove("COMPACT_BUILD_COMPACT_BIN")
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(compile_calls(&outcome).len(), 2);
}

#[test]
fn compact_build_compact_bin_names_the_compiler() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env("PATH", "/usr/bin:/bin")
        .env("COMPACT_BUILD_COMPACT_BIN", bin_dir().join("compact"))
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
}
