//! The `compact-mock build` that `compact-compiler` runs first when `compact.toml` has a
//! `[mock]` table.

#![cfg(unix)]

mod support;

use support::{Outcome, Workspace, assert_files, assert_transcript, bin_dir, changed_files};

const BIN: &str = "compact-compiler";

fn assert_run(case: &str, run: &str, args: &[&str]) -> Outcome {
    let workspace = Workspace::new(case);
    let before = workspace.snapshot();
    let outcome = workspace.command(BIN).args(args).run();
    assert_transcript(case, run, &outcome);
    assert_files(case, run, &changed_files(&before, &workspace.snapshot()));
    outcome
}

fn mock_stub() -> std::path::PathBuf {
    bin_dir().join("compact-mock-stub")
}

#[test]
fn mocks_build_in_process_before_the_compile_and_stay_out_of_it() {
    let outcome = assert_run("mock", "default", &["--skip-zk"]);

    assert_eq!(outcome.code, 0);
}

#[test]
fn mock_lines_and_compiler_stderr_interleave_in_order() {
    let outcome = assert_run("mock-failure", "default", &[]);

    assert_eq!(outcome.code, 1);
    let order = [
        "ℹ [COMPILE] Building mocks (compact-mock)",
        "compact-mock: 3 mocks, 3 written, 0 unchanged, 0 removed.",
        "Error: compilation aborted",
        "compact-mock: compact compile failed for src/lib/test/artifacts/MockFail.compact (exit 3)",
        "✖ [COMPILE] Mock build failed (compact-mock exit 1)",
    ];
    let positions: Vec<usize> = order
        .iter()
        .map(|line| {
            outcome
                .stderr
                .find(line)
                .unwrap_or_else(|| panic!("{line:?} missing:\n{}", outcome.stderr))
        })
        .collect();
    assert!(positions.is_sorted(), "{}", outcome.stderr);
    assert!(
        outcome
            .calls_of("compact")
            .iter()
            .all(|call| !call.contains("[--version]")),
        "the compile ran after a failed mock build:\n{}",
        outcome.calls
    );
}

#[test]
fn no_mocks_appends_the_excludes_and_skips_the_build() {
    let workspace = Workspace::new("mock");
    workspace.write("src/lib/test/artifacts/MockAlpha.compact", "");
    workspace.write("src/lib/Part.fragment.compact", "");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .args(&["--no-mocks", "--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(!outcome.stderr.contains("Building mocks"));
    assert!(outcome.calls_of("compact-mock-stub").is_empty());
    assert_eq!(
        outcome
            .calls_of("compact")
            .into_iter()
            .filter(|call| !call.ends_with("[--version]"))
            .collect::<Vec<_>>(),
        [
            "compact [compile] [--skip-zk] [src/lib/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/lib/Zeta.compact] [artifacts/Zeta]",
        ]
    );
}

#[test]
fn compact_mock_binary_spawns_that_binary_with_the_build_arguments() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .args(&[
            "--exclude",
            "x",
            "--out",
            "o",
            "--hierarchical",
            "--only",
            "A*",
            "+0.1",
            "--skip-zk",
            "a b",
        ])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls_of("compact-mock-stub"),
        [
            "compact-mock-stub [build] [+0.1] [--skip-zk] [--dir] [src] [--only] [A*] [--config] [<root>/compact.toml] [--] [a b]"
        ]
    );
}

#[test]
fn a_spawned_mock_killed_by_sigkill_exits_two_and_names_the_signal() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .env("STUB_MOCK_EXIT", "kill")
        .run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Mock build failed (compact-mock killed by SIGKILL)\n"),
        "{}",
        outcome.stderr
    );
    assert!(outcome.calls_of("compact").is_empty());
}

#[test]
fn a_spawned_mock_exiting_one_exits_one() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .env("STUB_MOCK_EXIT", "1")
        .run();

    assert_eq!(outcome.code, 1);
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Mock build failed (compact-mock exit 1)\n")
    );
}

#[test]
fn a_missing_search_dir_skips_the_mock_build_silently() {
    let workspace = Workspace::new("mock");

    let outcome = workspace.command(BIN).args(&["--dir", "nope"]).run();

    assert_eq!(outcome.code, 2);
    assert!(
        !outcome.stderr.contains("Building mocks"),
        "{}",
        outcome.stderr
    );
    assert!(
        outcome
            .stderr
            .contains("Target directory src/nope does not exist")
    );
}

#[test]
fn a_toml_parse_error_wins_over_a_usage_error_in_compact_compiler() {
    let workspace = Workspace::new("mock");
    workspace.write("compact.toml", "[mock\n");

    let outcome = workspace.command(BIN).args(&["--dir"]).run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .starts_with("ℹ [COMPILE] Compact compiler started\n✖ [COMPILE] Error: cannot parse <root>/compact.toml: "),
        "{}",
        outcome.stderr
    );
    assert_eq!(outcome.stdout, "");
    assert_eq!(outcome.calls, "");
}

#[test]
fn an_empty_compact_mock_compact_bin_behaves_as_compact_mock_does() {
    // compact-mock's clap `env` passes an empty value through, so `compact-mock build`
    // fails with `cannot run ;` and exit 2.
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_COMPACT_BIN", "")
        .run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome.stderr.contains(
            "compact-mock: cannot run ; install the Compact toolchain or pass --compact-bin\n"
        ),
        "{}",
        outcome.stderr
    );
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Mock build failed (compact-mock exit 2)\n")
    );
}

#[test]
fn the_in_process_mock_compile_prefers_compact_mock_compact_bin() {
    let workspace = Workspace::new("mock");
    let missing = workspace.path().join("no/compact");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_COMPACT_BIN", &missing)
        .run();

    assert_eq!(outcome.code, 2);
    assert!(
        outcome
            .stderr
            .contains("compact-mock: cannot run <root>/no/compact;"),
        "{}",
        outcome.stderr
    );
}
