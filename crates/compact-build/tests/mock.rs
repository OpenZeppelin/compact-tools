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
fn an_empty_src_fails_the_mock_build_in_process_and_spawned_alike() {
    for spawned in [false, true] {
        let workspace = Workspace::new("mock");
        let before = workspace.snapshot();
        let mut command = workspace.command(BIN).args(&["--src", "", "--skip-zk"]);
        if spawned {
            command = command.env("COMPACT_MOCK_BINARY", mock_stub());
        }

        let outcome = command.run();

        assert_eq!(
            outcome.code,
            2,
            "spawned {spawned}: {}",
            outcome.transcript()
        );
        let refusal = if spawned {
            "error: a value is required for '--dir <DIR>' but none was supplied\n"
        } else {
            ""
        };
        assert!(
            outcome.stderr.ends_with(&format!(
                "ℹ [COMPILE] Building mocks (compact-mock)\n{refusal}\
                 ✖ [COMPILE] Mock build failed (compact-mock exit 2)\n"
            )),
            "spawned {spawned}: {}",
            outcome.stderr
        );
        assert!(outcome.calls_of("compact").is_empty(), "{}", outcome.calls);
        assert_eq!(workspace.snapshot(), before, "spawned {spawned}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_failing_stderr_stops_the_in_process_mock_build_with_exit_two() {
    let workspace = Workspace::new("mock");
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("/dev/full opens");

    let (code, calls) = workspace
        .command(BIN)
        .run_with_stderr(std::process::Stdio::from(full));

    assert_eq!(code, Some(2));
    assert_eq!(calls, "");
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

fn compile_calls<'o>(outcome: &'o Outcome, name: &str) -> Vec<&'o str> {
    outcome
        .calls_of(name)
        .into_iter()
        .filter(|call| !call.ends_with("[--version]"))
        .collect()
}

#[test]
fn the_mock_compiles_use_compact_mock_compact_bin_and_the_main_compiles_do_not() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_COMPACT_BIN", bin_dir().join("compact-alt"))
        .env("COMPACT_BUILD_COMPACT_BIN", bin_dir().join("compact"))
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls_of("compact-alt"),
        [
            "compact-alt [compile] [--skip-zk] [src/lib/test/artifacts/MockAlpha.compact] [src/lib/test/artifacts/MockAlpha]",
            "compact-alt [compile] [--skip-zk] [src/lib/test/artifacts/MockZeta.compact] [src/lib/test/artifacts/MockZeta]",
        ]
    );
    assert_eq!(
        compile_calls(&outcome, "compact"),
        [
            "compact [compile] [--skip-zk] [src/lib/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/lib/Zeta.compact] [artifacts/Zeta]",
        ]
    );
}

#[test]
fn mock_children_inherit_the_environment_unchanged() {
    let parent = "env TERM=dumb NO_COLOR=set COMPACT_DIRECTORY=/x SKIP_ZK=true";
    let pty = "env TERM=xterm-256color NO_COLOR=unset COMPACT_DIRECTORY=/x SKIP_ZK=true";
    let env_lines = |spawned: bool| {
        let workspace = Workspace::new("mock");
        let mut command = workspace
            .command(BIN)
            .env("STUB_ENV", "1")
            .env("NO_COLOR", "1")
            .env("TERM", "dumb")
            .env("COMPACT_DIRECTORY", "/x")
            .env("SKIP_ZK", "true");
        if spawned {
            command = command.env("COMPACT_MOCK_BINARY", mock_stub());
        }
        let outcome = command.run();
        assert_eq!(outcome.code, 0, "{}", outcome.transcript());
        outcome
            .calls
            .lines()
            .filter(|line| line.starts_with("env "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };

    assert_eq!(
        env_lines(false),
        [parent, parent, parent, parent, parent, pty, pty]
    );
    assert_eq!(env_lines(true), [parent, parent, parent, parent, pty, pty]);
}

#[test]
fn an_unrunnable_compact_mock_binary_exits_two() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", workspace.path().join("no/mock"))
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome.stderr.ends_with(
            "✖ [COMPILE] Mock build failed (cannot run <root>/no/mock: No such file or directory (os error 2))\n"
        ),
        "{}",
        outcome.stderr
    );
    assert_eq!(outcome.calls, "");
}

#[test]
fn a_spawned_mock_exiting_three_exits_two() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .env("STUB_MOCK_EXIT", "3")
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert!(
        outcome
            .stderr
            .ends_with("✖ [COMPILE] Mock build failed (compact-mock exit 3)\n"),
        "{}",
        outcome.stderr
    );
    assert_eq!(outcome.calls_of("compact"), Vec::<&str>::new());
}

#[test]
fn a_usage_error_with_a_mock_table_exits_two_before_the_mock_build() {
    let workspace = Workspace::new("mock");

    let outcome = workspace
        .command(BIN)
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .args(&["--dir"])
        .run();

    assert_eq!(outcome.code, 2, "{}", outcome.transcript());
    assert_eq!(
        outcome.stderr,
        "ℹ [COMPILE] Compact compiler started\n✖ [COMPILE] Error: --dir flag requires a directory name\n"
    );
    assert_eq!(outcome.calls, "");
}

#[test]
fn sources_under_an_artifacts_dir_outside_the_test_tail_still_compile() {
    let workspace = Workspace::new("mock");
    workspace.write("src/lib/artifacts/Kept.compact", "");
    workspace.write("src/lib/test/artifacts/MockAlpha.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--no-mocks", "--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome, "compact"),
        [
            "compact [compile] [--skip-zk] [src/lib/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/lib/Zeta.compact] [artifacts/Zeta]",
            "compact [compile] [--skip-zk] [src/lib/artifacts/Kept.compact] [artifacts/Kept]",
        ]
    );
}

#[test]
fn a_nearer_compact_toml_without_mock_hides_a_farther_one() {
    let workspace = Workspace::new("mock");
    workspace.write("proj/compact.toml", "[profile]\n");
    workspace.write("proj/src/lib/A.compact", "");

    let outcome = workspace
        .command(BIN)
        .cwd("proj")
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert!(
        !outcome.stderr.contains("Building mocks"),
        "{}",
        outcome.stderr
    );
    assert_eq!(
        outcome.calls,
        "compact [--version]\n\
         compact [--version]\n\
         compact [compile] [--version]\n\
         compact [compile] [--skip-zk] [src/lib/A.compact] [artifacts/A]\n"
    );
}

#[test]
fn a_custom_test_dir_drops_only_its_own_artifacts_directory() {
    let workspace = Workspace::new("mock");
    workspace.write(
        "compact.toml",
        "[mock]\ntest_dir = \"{dir}/spec\"\n\n[[mock.rules]]\nmodules = [\"lib/*\"]\n",
    );
    workspace.write("src/lib/spec/artifacts/MockAlpha.compact", "");
    workspace.write("src/lib/test/artifacts/Kept.compact", "");

    let outcome = workspace
        .command(BIN)
        .args(&["--no-mocks", "--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        compile_calls(&outcome, "compact"),
        [
            "compact [compile] [--skip-zk] [src/lib/Alpha.compact] [artifacts/Alpha]",
            "compact [compile] [--skip-zk] [src/lib/Zeta.compact] [artifacts/Zeta]",
            "compact [compile] [--skip-zk] [src/lib/test/artifacts/Kept.compact] [artifacts/Kept]",
        ]
    );
}

#[test]
fn a_directory_named_compact_toml_is_skipped_for_the_one_above() {
    let workspace = Workspace::new("mock");
    std::fs::create_dir_all(workspace.path().join("proj/compact.toml"))
        .expect("a directory named compact.toml");
    workspace.write("proj/src/lib/A.compact", "");

    let outcome = workspace
        .command(BIN)
        .cwd("proj")
        .env("COMPACT_MOCK_BINARY", mock_stub())
        .args(&["--skip-zk"])
        .run();

    assert_eq!(outcome.code, 0, "{}", outcome.transcript());
    assert_eq!(
        outcome.calls_of("compact-mock-stub"),
        ["compact-mock-stub [build] [--skip-zk] [--dir] [src] [--config] [<root>/compact.toml]"]
    );
}
