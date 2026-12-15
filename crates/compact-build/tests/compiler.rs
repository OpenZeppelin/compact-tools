//! `compact-compiler` end to end, against the stub `compact` in `tests/fixtures/bin`.

#![cfg(unix)]

mod support;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use compact_build::args::COMPILER_USAGE;
use support::{
    Outcome, Workspace, assert_files, assert_transcript, bin_dir, changed_files, tripwire_dir,
};

const BIN: &str = "compact-compiler";

const CIRCUIT_LINES: &str = "      \"zeta\" (k=7, rows=74)\n      \"alpha\" (k=9, rows=301)\n";

/// A copy of the stub `compact` at `<dir>/compact` with permission bits `mode`.
fn stub_copy(dir: &Path, mode: u32) -> PathBuf {
    let copy = dir.join("compact");
    std::fs::copy(bin_dir().join("compact"), &copy).expect("the stub is copied");
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(mode)).expect("chmod");
    copy
}

fn cli_not_found() -> &'static str {
    "ℹ [COMPILE] Compact compiler started\n\
     ✖ [COMPILE] Error: 'compact' CLI not found in PATH. Please install the Compact developer tools.\n\
     ℹ [COMPILE] Install with: curl --proto '=https' --tlsv1.2 -LsSf https://github.com/midnightntwrk/compact/releases/latest/download/compact-installer.sh | sh\n"
}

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
         stub: call 2 failed\n\n"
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
fn an_empty_src_reads_no_directory_and_compiles_nothing() {
    let workspace = Workspace::new("compiler");
    workspace.write("Root.compact", "");
    let before = workspace.snapshot();

    let outcome = workspace.command(BIN).args(&["--src", ""]).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "ℹ [COMPILE] Compact toolchain: 0.26.0\n\
             Failed to read dir:  No such file or directory (os error 2)\n\
             ⚠ [COMPILE] No .compact files found in .\n"
        ),
        "{}",
        outcome.stderr
    );
    assert!(compile_calls(&outcome).is_empty(), "{}", outcome.calls);
    assert_eq!(workspace.snapshot(), before);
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

        assert_eq!(outcome.code, 0, "{value:?}: {}", outcome.transcript());
        assert_eq!(
            compile_calls(&outcome),
            [
                "compact [compile] [src/Alpha.compact] [artifacts/Alpha]",
                "compact [compile] [src/token/Zeta.compact] [artifacts/Zeta]",
            ],
            "{value:?}"
        );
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

#[test]
fn a_failure_in_the_last_file_still_exits_one() {
    let workspace = Workspace::empty();
    for name in ["Alpha", "Beta", "ZFail"] {
        workspace.write(&format!("src/{name}.compact"), "");
    }

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 1, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [src/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [src/Beta.compact] [artifacts/Beta]",
            "compact [compile] [src/ZFail.compact] [artifacts/ZFail]",
        ]
    );
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Compilation failed for file: ZFail.compact\n"),
        "{}",
        outcome.stderr
    );
    let tree = workspace.snapshot();
    assert_eq!(
        tree.keys()
            .filter(|path| path.ends_with("circuit-info.json"))
            .collect::<Vec<_>>(),
        [
            "artifacts/Alpha/circuit-info.json",
            "artifacts/Beta/circuit-info.json"
        ]
    );
    assert!(!tree.contains_key("artifacts/ZFail"));
}

#[test]
fn a_compile_exiting_three_exits_one() {
    let workspace = Workspace::empty();
    workspace.write("src/Fail.compact", "");

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 1, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [src/Fail.compact] [artifacts/Fail]"]
    );
}

#[test]
fn a_third_version_call_killed_by_a_signal_is_an_environment_failure() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace.command(BIN).env("STUB_KILL_CALL", "3").run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert_eq!(
        outcome.stderr,
        "ℹ [COMPILE] Compact compiler started\n\
         ✖ [COMPILE] Environment validation failed: Command failed: <bin>/compact compile --version\n\n"
    );
    assert_eq!(
        outcome.calls,
        "compact [--version]\ncompact [--version]\ncompact [compile] [--version]\n"
    );
}

#[test]
fn a_non_executable_compiler_exits_two() {
    let workspace = Workspace::new("compiler");
    let elsewhere = tempfile::tempdir().expect("a temporary directory");
    let before = workspace.snapshot();

    let outcome = workspace
        .command(BIN)
        .env(
            "COMPACT_BUILD_COMPACT_BIN",
            stub_copy(elsewhere.path(), 0o644),
        )
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert_eq!(outcome.stderr, cli_not_found());
    assert_eq!(outcome.calls, "");
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn a_directory_named_as_the_compiler_exits_two() {
    let workspace = Workspace::new("compiler");
    let directory = tempfile::tempdir().expect("a temporary directory");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_BUILD_COMPACT_BIN", directory.path())
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert_eq!(outcome.stderr, cli_not_found());
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_pty_spawn_failure_exits_two() {
    let workspace = Workspace::new("compiler");
    let elsewhere = tempfile::tempdir().expect("a temporary directory");
    let before = workspace.snapshot();

    let outcome = workspace
        .command(BIN)
        .env(
            "COMPACT_BUILD_COMPACT_BIN",
            stub_copy(elsewhere.path(), 0o755),
        )
        .env("STUB_VANISH_AFTER", "3")
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "- [COMPILE] [1/2] Compiling Alpha.compact\n\
             ✖ [COMPILE] [1/2] Failed Alpha.compact\n\
             ✖ [COMPILE] Compilation failed for file: Alpha.compact\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(
        outcome.calls,
        "compact [--version]\ncompact [--version]\ncompact [compile] [--version]\n"
    );
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn a_path_starting_with_a_dash_reaches_compact_as_a_path() {
    let workspace = Workspace::empty();
    workspace.write("-x.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--src", ".", "--out", "."])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [./-x.compact] [./-x]"]
    );
    assert!(workspace.path().join("-x/circuit-info.json").is_file());
}

#[test]
fn a_path_starting_with_a_plus_never_reads_as_a_version() {
    let workspace = Workspace::empty();
    workspace.write("+y.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--src", ".", "--out", "."])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [./+y.compact] [./+y]"]
    );
}

#[test]
fn a_relative_compiler_path_runs_the_same_file_for_every_call() {
    let workspace = Workspace::new("compiler");
    std::fs::create_dir(workspace.path().join("tools")).expect("dirs");
    stub_copy(&workspace.path().join("tools"), 0o755);

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_BUILD_COMPACT_BIN", "tools/compact")
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls_of("compact"),
        [
            "compact [--version]",
            "compact [--version]",
            "compact [compile] [--version]",
            "compact [compile] [src/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [src/token/Zeta.compact] [artifacts/Zeta]",
        ]
    );
}

#[test]
fn a_compiler_that_cannot_start_prints_why() {
    let workspace = Workspace::new("compiler");
    let elsewhere = tempfile::tempdir().expect("a temporary directory");
    let stub = stub_copy(elsewhere.path(), 0o755);

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_BUILD_COMPACT_BIN", &stub)
        .env("STUB_VANISH_AFTER", "3")
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stdout.starts_with(&format!(
            "    cannot run `{}` under a pty: Unable to spawn ",
            stub.display()
        )),
        "{}",
        outcome.stdout
    );
}

#[test]
fn a_circuit_info_write_failure_exits_two() {
    let workspace = Workspace::new("compiler");
    std::fs::create_dir_all(workspace.path().join("artifacts/Alpha/circuit-info.json"))
        .expect("a directory where the file goes");

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "✖ [COMPILE] Unexpected error: cannot write <root>/artifacts/Alpha/circuit-info.json: Is a directory (os error 21)\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(
        outcome.stdout,
        format!(
            "{CIRCUIT_LINES}\nIf this error persists, please check:\n  • Compact CLI is installed and in PATH\n  • Source files exist and are readable\n  • Specified Compact version exists\n  • File system permissions are correct\n"
        )
    );
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [src/Alpha.compact] [artifacts/Alpha]"]
    );
}

#[test]
fn unconsumed_arguments_reach_compact_verbatim_and_in_order() {
    let workspace = Workspace::empty();
    workspace.write("src/Alpha.compact", "");

    let outcome = workspace
        .command(BIN)
        .env("SKIP_ZK", "true")
        .args(&[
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
fn every_no_mocks_is_removed_before_compact_sees_the_flags() {
    let workspace = Workspace::empty();
    workspace.write("src/Alpha.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--no-mocks", "a", "--no-mocks"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [a] [src/Alpha.compact] [artifacts/Alpha]"]
    );
}

#[test]
fn dir_followed_by_help_prints_the_usage_and_runs_nothing() {
    let workspace = Workspace::new("compiler");
    let before = workspace.snapshot();

    let outcome = workspace.command(BIN).args(&["--dir", "--help"]).run();

    assert_eq!(outcome.code, 0);
    assert_eq!(
        outcome.stdout,
        format!(
            "{}\n",
            COMPILER_USAGE
                .strip_prefix('\n')
                .expect("the usage opens with an empty line")
                .trim_end_matches('\n')
        )
    );
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.calls, "");
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn an_empty_compact_build_compact_bin_falls_back_to_compact_on_path() {
    let workspace = Workspace::new("compiler");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_BUILD_COMPACT_BIN", "")
        .args(&["--only", "Alpha.compact"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls,
        "compact [--version]\n\
         compact [--version]\n\
         compact [compile] [--version]\n\
         compact [compile] [src/Alpha.compact] [artifacts/Alpha]\n"
    );
}

#[test]
fn absolute_src_and_out_reach_compact_as_typed() {
    let workspace = Workspace::new("compiler");
    let root = workspace.path().display().to_string();
    let before = workspace.snapshot();

    let outcome = workspace
        .command(BIN)
        .args(&[
            "--src",
            &format!("{root}/src"),
            "--out",
            &format!("{root}/out"),
            "--only",
            "Alpha.compact",
        ])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [<root>/src/Alpha.compact] [<root>/out/Alpha]"]
    );
    assert_eq!(
        changed_files(&before, &workspace.snapshot())
            .keys()
            .collect::<Vec<_>>(),
        ["out/Alpha/circuit-info.json", "out/Alpha/contract/index.js"]
    );
}

#[test]
fn a_dotdot_dir_with_hierarchical_puts_the_artifact_outside_out() {
    let workspace = Workspace::empty();
    workspace.write("src/In.compact", "");
    workspace.write("x/A.compact", "");
    let before = workspace.snapshot();

    let outcome = workspace
        .command(BIN)
        .args(&["--dir", "../x", "--hierarchical"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [x/A.compact] [x/A]"]
    );
    let produced = changed_files(&before, &workspace.snapshot());
    assert_eq!(
        produced.keys().collect::<Vec<_>>(),
        ["x/A/circuit-info.json", "x/A/contract/index.js"]
    );
    assert!(
        String::from_utf8_lossy(&produced["x/A/circuit-info.json"])
            .contains("\"source\": \"../x/A.compact\""),
        "{:?}",
        produced["x/A/circuit-info.json"]
    );
}

#[test]
fn files_compile_in_name_order() {
    let workspace = Workspace::empty();
    for file in ["b", "a", "a/z", "_x", "B"] {
        workspace.write(&format!("src/{file}.compact"), "");
    }

    let outcome = workspace.command(BIN).args(&["--skip-zk"]).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [--skip-zk] [src/B.compact] [artifacts/B]",
            "compact [compile] [--skip-zk] [src/_x.compact] [artifacts/_x]",
            "compact [compile] [--skip-zk] [src/a/z.compact] [artifacts/z]",
            "compact [compile] [--skip-zk] [src/a.compact] [artifacts/a]",
            "compact [compile] [--skip-zk] [src/b.compact] [artifacts/b]",
        ]
    );
    let started: Vec<&str> = outcome
        .stderr
        .lines()
        .filter(|line| line.starts_with("- "))
        .collect();
    assert_eq!(
        started,
        [
            "- [COMPILE] [1/5] Compiling B.compact",
            "- [COMPILE] [2/5] Compiling _x.compact",
            "- [COMPILE] [3/5] Compiling a/z.compact",
            "- [COMPILE] [4/5] Compiling a.compact",
            "- [COMPILE] [5/5] Compiling b.compact",
        ]
    );
}

#[test]
fn a_failed_compile_leaves_an_earlier_circuit_info_untouched() {
    let workspace = Workspace::empty();
    workspace.write("src/RowsFail.compact", "");
    let seeded = "{\"old\": true}\n";
    workspace.write("artifacts/RowsFail/circuit-info.json", seeded);
    let before = workspace.snapshot();

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 1, "{}", outcome.transcript());
    assert_eq!(workspace.snapshot(), before);
}

#[test]
fn a_rerun_replaces_circuit_info_without_merging() {
    let workspace = Workspace::empty();
    workspace.write("src/Alpha.compact", "");
    workspace.write(
        "artifacts/Alpha/circuit-info.json",
        "{\n  \"generatedAt\": \"2020-01-01T00:00:00.000Z\",\n  \"source\": \"Old.compact\",\n  \"circuits\": [\n    {\n      \"name\": \"old\",\n      \"k\": 1,\n      \"rows\": 2\n    }\n  ]\n}\n",
    );
    let before = workspace.snapshot();

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    let produced = changed_files(&before, &workspace.snapshot());
    assert_eq!(
        String::from_utf8_lossy(&produced["artifacts/Alpha/circuit-info.json"]),
        "{\n  \"generatedAt\": \"<generatedAt>\",\n  \"source\": \"Alpha.compact\",\n  \"circuits\": [\n    {\n      \"name\": \"zeta\",\n      \"k\": 7,\n      \"rows\": 74\n    },\n    {\n      \"name\": \"alpha\",\n      \"k\": 9,\n      \"rows\": 301\n    }\n  ]\n}\n"
    );
}

#[test]
fn a_contract_with_no_circuits_writes_no_circuit_info() {
    let workspace = Workspace::empty();
    workspace.write("src/Empty.compact", "");
    let seeded = "{\"old\": true}\n";
    workspace.write("artifacts/Empty/circuit-info.json", seeded);

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(outcome.stdout, "");
    assert_eq!(workspace.read("artifacts/Empty/circuit-info.json"), seeded);
}

#[test]
fn a_compile_printing_a_megabyte_completes() {
    let workspace = Workspace::empty();
    workspace.write("src/Loud.compact", "");

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(outcome.stdout, CIRCUIT_LINES);
    assert!(
        workspace
            .path()
            .join("artifacts/Loud/circuit-info.json")
            .is_file()
    );
}

#[test]
fn an_unreadable_subdirectory_is_reported_and_the_run_exits_zero() {
    let workspace = Workspace::empty();
    workspace.write("src/Alpha.compact", "");
    workspace.write("src/locked/Hidden.compact", "");
    let locked = workspace.path().join("src/locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    // Root reads a mode-000 directory anyway, so there is nothing to report.
    let readable = std::fs::read_dir(&locked).is_ok();

    let outcome = workspace.command(BIN).run();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    if readable {
        return;
    }
    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome
            .stderr
            .contains("\nFailed to read dir: src/locked Permission denied (os error 13)\n"),
        "{}",
        outcome.stderr
    );
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [src/Alpha.compact] [artifacts/Alpha]"]
    );
}

#[test]
fn a_non_utf8_file_name_fails_the_compile_when_its_turn_comes() {
    let workspace = Workspace::empty();
    workspace.write("src/Alpha.compact", "");
    workspace.write("src/Zeta.compact", "");
    std::fs::write(
        workspace
            .path()
            .join("src")
            .join(OsStr::from_bytes(b"N\xff.compact")),
        "",
    )
    .expect("the file is written");

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 1, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "ℹ [COMPILE] Found 3 .compact file(s) to compile\n\
             - [COMPILE] [1/3] Compiling Alpha.compact\n\
             ✔ [COMPILE] [1/3] Compiled Alpha.compact\n\
             - [COMPILE] [2/3] Compiling N\u{fffd}.compact\n\
             ✖ [COMPILE] [2/3] Failed N\u{fffd}.compact\n\
             ✖ [COMPILE] Compilation failed for file: N\u{fffd}.compact\n"
        ),
        "{}",
        outcome.stderr
    );
    assert!(
        outcome
            .stdout
            .ends_with("    the file name is not valid UTF-8\n"),
        "{}",
        outcome.stdout
    );
    assert_eq!(
        compile_calls(&outcome),
        ["compact [compile] [src/Alpha.compact] [artifacts/Alpha]"]
    );
}

#[test]
fn two_sources_with_one_stem_share_one_flat_artifact_dir() {
    let workspace = Workspace::empty();
    workspace.write("src/a/X.compact", "");
    workspace.write("src/b/X.compact", "");

    let outcome = workspace.command(BIN).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome),
        [
            "compact [compile] [src/a/X.compact] [artifacts/X]",
            "compact [compile] [src/b/X.compact] [artifacts/X]",
        ]
    );
    assert!(
        workspace
            .read("artifacts/X/circuit-info.json")
            .contains("\"source\": \"b/X.compact\"")
    );
}

#[test]
fn an_empty_dir_warns_with_its_name_and_exits_zero() {
    let workspace = Workspace::new("compiler");
    std::fs::create_dir(workspace.path().join("src/empty")).expect("an empty directory");

    let outcome = workspace.command(BIN).args(&["--dir", "empty"]).run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        outcome
            .stderr
            .ends_with("⚠ [COMPILE] No .compact files found in empty/.\n"),
        "{}",
        outcome.stderr
    );
    assert!(compile_calls(&outcome).is_empty());
}

#[test]
fn compact_compiler_spawns_no_shell() {
    for case in ["compiler", "mock"] {
        let workspace = Workspace::new(case);
        let tmpdir = tempfile::tempdir().expect("a temporary directory");

        let outcome = workspace
            .command(BIN)
            .env(
                "PATH",
                format!(
                    "{}:{}:/usr/bin:/bin",
                    tripwire_dir().display(),
                    bin_dir().display()
                ),
            )
            .env("TMPDIR", tmpdir.path())
            .args(&["--hierarchical"])
            .run();

        assert_eq!(outcome.code, 0, "{case}: {}", outcome.transcript());
        assert!(
            !outcome.calls.contains("tripwire"),
            "{case}: {}",
            outcome.calls
        );
        assert_eq!(
            std::fs::read_dir(tmpdir.path())
                .expect("the temporary directory")
                .count(),
            0,
            "{case}"
        );
    }
}
