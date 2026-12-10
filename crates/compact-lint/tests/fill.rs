//! `compact-lint fill-constraints` end to end, against a fake `compact` binary.
//!
//! The fake at `tests/fixtures/fill-fake-compact/bin/compact` prints the compiler's
//! progress lines for a hard-coded table and writes a matching contract report, so the
//! pty path is exercised where the real toolchain is absent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use assert_cmd::prelude::*;
use tempfile::TempDir;

/// Exit code for an error-level diagnostic, or a warning under `--error-on-warnings`.
const EXIT_FINDINGS: i32 = 1;

/// Exit code for a config, IO or compiler error.
const EXIT_ERROR: i32 = 2;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn case(name: &str) -> PathBuf {
    fixtures()
        .join(format!("fill-{name}"))
        .canonicalize()
        .expect("the fixture case exists")
}

fn fake_compact() -> PathBuf {
    fixtures()
        .join("fill-fake-compact/bin/compact")
        .canonicalize()
        .expect("the fake compiler exists")
}

fn binary() -> Command {
    Command::cargo_bin("compact-lint").expect("the binary is built alongside this test")
}

/// Copies the case's config and `before/` tree into a fresh temporary directory.
fn work(name: &str) -> TempDir {
    let directory = TempDir::new().expect("a temporary directory is available");
    let root = case(name);

    std::fs::copy(
        root.join("compact.toml"),
        directory.path().join("compact.toml"),
    )
    .expect("the case has a config");
    copy_tree(&root.join("before"), directory.path());

    directory
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("the tree is readable") {
        let entry = entry.expect("the entry is readable");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            std::fs::create_dir_all(&target).expect("the target is writable");
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("the file is copyable");
        }
    }
}

/// Every `.compact` file under `root`, keyed by its path relative to it.
fn sources(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    collect(root, root, true, &mut found);
    found
}

/// Every file under `root`, artifacts included, keyed by its path relative to it.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    collect(root, root, false, &mut found);
    found
}

fn collect(
    root: &Path,
    directory: &Path,
    only_sources: bool,
    out: &mut BTreeMap<PathBuf, Vec<u8>>,
) {
    for entry in std::fs::read_dir(directory).expect("the tree is readable") {
        let entry = entry.expect("the entry is readable");
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, only_sources, out);
        } else if !only_sources
            || path
                .extension()
                .is_some_and(|extension| extension == "compact")
        {
            let relative = path.strip_prefix(root).expect("the path is under the root");
            out.insert(
                relative.to_owned(),
                std::fs::read(&path).expect("the source is readable"),
            );
        }
    }
}

fn expected(name: &str, file: &str) -> String {
    std::fs::read_to_string(case(name).join(file)).expect("the case has an expectation")
}

/// Runs `fill-constraints` inside `directory`, pointed at the fake compiler.
fn fill(directory: &Path, extra: &[&str]) -> Output {
    fill_with_env(directory, extra, &[])
}

fn fill_with_env(directory: &Path, extra: &[&str], env: &[(&str, &str)]) -> Output {
    binary()
        .current_dir(directory)
        .args(["fill-constraints", "--colors=off", "--compact-bin"])
        .arg(fake_compact())
        .args(extra)
        .envs(env.iter().copied())
        .output()
        .expect("the binary ran")
}

fn code_and_stdout(output: &Output) -> (i32, String) {
    (
        output.status.code().expect("the binary was not signalled"),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

/// Runs another subcommand inside `directory` and returns its exit code and stdout.
fn run(directory: &Path, args: &[&str]) -> (i32, String) {
    let output = binary()
        .current_dir(directory)
        .args(args)
        .arg("--colors=off")
        .output()
        .expect("the binary ran");
    code_and_stdout(&output)
}

/// The whole contract of a measurable case: it fills, it lands, it settles, it previews.
///
/// A case holds `expected.txt` for the write run, `expected-settled.txt` for what a
/// second run still reports, and `expected-dry-run.txt` for the preview.
fn assert_case(name: &str, extra: &[&str], exit: i32) {
    let directory = work(name);
    let root = directory.path();

    let (code, stdout) = code_and_stdout(&fill(root, extra));
    assert_eq!(
        stdout,
        expected(name, "expected.txt"),
        "stdout for case {name}"
    );
    assert_eq!(code, exit, "exit code for case {name}");
    assert_eq!(
        sources(root),
        sources(&case(name).join("after")),
        "rewritten sources for case {name}"
    );

    let (code, stdout) = run(root, &["check", "--strict", "--no-format"]);
    assert_eq!(stdout, "", "check is clean after filling case {name}");
    assert_eq!(code, 0, "check exit code after filling case {name}");

    let (code, stdout) = code_and_stdout(&fill(root, extra));
    assert_eq!(
        stdout,
        expected(name, "expected-settled.txt"),
        "a second run on case {name}"
    );
    assert_eq!(code, exit, "second run exit code for case {name}");

    let preview = work(name);
    let before = tree(preview.path());
    let mut arguments = extra.to_vec();
    arguments.push("--dry-run");
    let (code, stdout) = code_and_stdout(&fill(preview.path(), &arguments));
    assert_eq!(
        stdout,
        expected(name, "expected-dry-run.txt"),
        "dry-run stdout for case {name}"
    );
    assert_eq!(code, exit, "dry-run exit code for case {name}");
    assert_eq!(tree(preview.path()), before, "dry-run wrote to case {name}");
}

#[test]
fn placeholders_and_stale_values_take_the_measurement() {
    assert_case("basic", &[], 0);
}

#[test]
fn a_preset_matching_a_self_glob_compiles_itself() {
    assert_case("self", &[], 0);
}

#[test]
fn an_override_names_the_contract_that_measures_a_file() {
    assert_case("override", &[], 0);
}

#[test]
fn a_seeded_artifact_fills_without_a_compiler() {
    assert_case("no-compile", &["--no-compile"], 0);
}

#[test]
fn a_note_stays_while_the_measurement_matches() {
    assert_case("note", &["--no-compile"], 0);
}

#[test]
fn a_circuit_the_report_marks_unproved_stays_unmeasured() {
    let directory = work("basic");
    let (_, stdout) = code_and_stdout(&fill(directory.path(), &[]));

    assert!(
        stdout.contains("Circuit `initialize` has no measurement."),
        "{stdout}"
    );
    assert!(
        !stdout.contains("Set @constraints to k=5, rows=10"),
        "{stdout}"
    );
}

#[test]
fn a_file_with_no_measurement_source_reports_once() {
    let directory = work("missing-source");
    let root = directory.path();
    let before = sources(root);

    let (code, stdout) = code_and_stdout(&fill(root, &[]));

    assert_eq!(stdout, expected("missing-source", "expected.txt"));
    assert_eq!(code, 0);
    assert_eq!(sources(root), before);
}

#[test]
fn with_a_mock_table_the_generated_mock_is_tried_first_under_its_test_dir() {
    let directory = work("mock-source");
    let (_, stdout) = code_and_stdout(&fill(directory.path(), &["--dry-run"]));
    assert!(
        stdout.contains(
            "Tried src/orphan/test/unit/artifacts/FakeOrphan.compact, src/orphan/test/unit/artifacts/MockOrphan.compact, src/orphan/test/mocks/MockOrphan.compact, src/test/mocks/MockOrphan.compact;"
        ),
        "{stdout}"
    );
}

#[test]
fn a_module_measures_through_its_generated_mock_with_no_injected_call() {
    let directory = work("mock-auth");
    let (_, stdout) = code_and_stdout(&fill(directory.path(), &["--dry-run"]));
    assert!(
        stdout.contains("Set @constraints to k=9, rows=467"),
        "{stdout}"
    );
}

#[test]
fn an_unmeasured_circuit_fails_the_run_only_at_error_level_or_with_error_on_warnings() {
    let directory = work("basic");
    let root = directory.path();
    let (code, _) = code_and_stdout(&fill(root, &["--dry-run"]));
    assert_eq!(code, 0, "at the default warn level");

    let (code, _) = code_and_stdout(&fill(root, &["--dry-run", "--error-on-warnings"]));
    assert_eq!(code, EXIT_FINDINGS, "with --error-on-warnings");

    let config = root.join("compact.toml");
    let mut text = std::fs::read_to_string(&config).expect("the config is readable");
    text.push_str("\n[lint.rules]\nconstraints-unmeasured = \"error\"\n");
    std::fs::write(&config, text).expect("the config is writable");
    let (code, _) = code_and_stdout(&fill(root, &["--dry-run"]));
    assert_eq!(code, EXIT_FINDINGS, "at the error level");
}

#[test]
fn a_failed_compile_exits_two_with_the_output_tail() {
    let directory = work("compiler-fails");
    let output = fill(directory.path(), &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(stderr.contains("MockBroken.compact"), "{stderr}");
    assert!(stderr.contains("type mismatch"), "{stderr}");
    assert!(!stderr.contains('\u{1b}'), "the raw pty stream leaked");
}

#[test]
fn a_source_saved_during_the_compile_is_not_overwritten() {
    let directory = work("basic");
    let file = directory.path().join("src/access/Ownable.compact");
    let output = fill_with_env(
        directory.path(),
        &[],
        &[(
            "FAKE_COMPACT_EDIT",
            file.to_str().expect("the path is UTF-8"),
        )],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = std::fs::read_to_string(&file).expect("the source is readable");

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(stderr.contains("Ownable.compact"), "{stderr}");
    assert!(text.ends_with("// saved during the compile\n"), "{text}");
    assert!(text.contains("@constraints k=?, rows=?"), "{text}");
}

#[test]
fn no_color_in_the_environment_still_measures() {
    let directory = work("basic");
    let (code, stdout) =
        code_and_stdout(&fill_with_env(directory.path(), &[], &[("NO_COLOR", "1")]));

    assert_eq!(stdout, expected("basic", "expected.txt"));
    assert_eq!(code, 0);
}

#[test]
fn rows_the_compiler_wraps_onto_one_line_are_all_measured() {
    let directory = work("basic");
    let (code, stdout) = code_and_stdout(&fill_with_env(
        directory.path(),
        &[],
        &[("FAKE_COMPACT_WRAP", "1")],
    ));

    assert_eq!(stdout, expected("basic", "expected.txt"));
    assert_eq!(code, 0);
}

#[test]
fn a_compile_with_no_progress_lines_exits_two_without_writing_circuit_info() {
    let directory = work("no-compile");
    let artifact = directory
        .path()
        .join("artifacts/MockOwnable/circuit-info.json");
    let before = std::fs::read(&artifact).expect("the seeded artifact is readable");

    let output = fill_with_env(directory.path(), &[], &[("FAKE_COMPACT_SILENT", "1")]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(stderr.contains("MockOwnable.compact"), "{stderr}");
    assert!(stderr.contains("owner"), "{stderr}");
    assert_eq!(
        std::fs::read(&artifact).expect("the artifact is still readable"),
        before
    );
}

#[test]
fn a_missing_artifact_exits_two_and_names_the_flag() {
    let directory = work("basic");
    let output = fill(directory.path(), &["--no-compile"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(
        stderr.contains("artifacts/MockOwnable/circuit-info.json"),
        "{stderr}"
    );
    assert!(stderr.contains("--no-compile"), "{stderr}");
}

#[test]
fn a_compile_writes_the_artifact_circuit_info() {
    let directory = work("override");
    fill(directory.path(), &[]);

    let artifact = std::fs::read_to_string(
        directory
            .path()
            .join("artifacts/MockUtilities/circuit-info.json"),
    )
    .expect("the artifact was written");

    assert!(artifact.contains("\"generatedAt\""), "{artifact}");
    assert!(
        artifact.contains("\"source\": \"src/utils/test/mocks/MockUtilities.compact\""),
        "{artifact}"
    );
    assert!(artifact.contains("\"rows\": 310"), "{artifact}");
    assert!(
        directory
            .path()
            .join("artifacts/MockUtilities/compiler/contract-info.json")
            .is_file(),
        "the compiler's own report sits beside it"
    );
}

#[test]
fn a_hierarchical_artifact_tree_is_found_by_stem() {
    let directory = work("no-compile");
    let artifacts = directory.path().join("artifacts");
    std::fs::create_dir_all(artifacts.join("access")).expect("the tree is writable");
    std::fs::rename(
        artifacts.join("MockOwnable"),
        artifacts.join("access/MockOwnable"),
    )
    .expect("the contract directory is movable");

    let (code, stdout) = code_and_stdout(&fill(directory.path(), &["--no-compile"]));

    assert_eq!(stdout, expected("no-compile", "expected.txt"));
    assert_eq!(code, 0);
}

#[test]
fn two_artifacts_with_one_stem_are_an_error() {
    let directory = work("no-compile");
    let artifacts = directory.path().join("artifacts");
    for subdirectory in ["access", "token"] {
        let target = artifacts.join(subdirectory).join("MockOwnable");
        std::fs::create_dir_all(&target).expect("the tree is writable");
        std::fs::copy(
            artifacts.join("MockOwnable/circuit-info.json"),
            target.join("circuit-info.json"),
        )
        .expect("the artifact is copyable");
    }
    std::fs::remove_dir_all(artifacts.join("MockOwnable")).expect("the tree is writable");

    let output = fill(directory.path(), &["--no-compile"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(stderr.contains("named MockOwnable"), "{stderr}");
    assert!(stderr.contains("access/MockOwnable"), "{stderr}");
    assert!(stderr.contains("token/MockOwnable"), "{stderr}");
}

#[test]
fn two_sources_with_one_file_name_are_an_error_before_any_compile() {
    for flags in [&[][..], &["--dry-run"][..], &["--no-compile"][..]] {
        let directory = work("self");
        let root = directory.path();
        let other = root.join("src/treasury/presets");
        std::fs::create_dir_all(&other).expect("the tree is writable");
        std::fs::copy(
            root.join("src/multisig/presets/Vault.compact"),
            other.join("Vault.compact"),
        )
        .expect("the source is copyable");
        let before = tree(root);

        let output = fill(root, flags);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(
            output.status.code(),
            Some(EXIT_ERROR),
            "{flags:?}: {stderr}"
        );
        assert!(
            stderr.contains("src/multisig/presets/Vault.compact"),
            "{flags:?}: {stderr}"
        );
        assert!(
            stderr.contains("src/treasury/presets/Vault.compact"),
            "{flags:?}: {stderr}"
        );
        assert_eq!(
            tree(root),
            before,
            "{flags:?}: nothing is compiled or written"
        );
    }
}

#[test]
fn two_sources_whose_file_names_differ_only_in_case_are_an_error_before_any_compile() {
    // `artifacts/Vault` and `artifacts/vault` are one directory on the default macOS and
    // Windows file systems.
    let directory = work("self");
    let root = directory.path();
    let other = root.join("src/treasury/presets");
    std::fs::create_dir_all(&other).expect("the tree is writable");
    std::fs::copy(
        root.join("src/multisig/presets/Vault.compact"),
        other.join("vault.compact"),
    )
    .expect("the source is copyable");
    let before = tree(root);

    let output = fill(root, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR), "{stderr}");
    assert!(
        stderr.contains("src/multisig/presets/Vault.compact"),
        "{stderr}"
    );
    assert!(
        stderr.contains("src/treasury/presets/vault.compact"),
        "{stderr}"
    );
    assert_eq!(tree(root), before, "nothing is compiled or written");
}

/// The `self` case with a copy of its Vault outside `src` as well, at
/// `multisig/presets/Vault.compact`, and a builder artifact recording
/// `multisig/presets/Vault.compact`: relative to the config's directory that is the copy, and
/// relative to the source root it is `src/multisig/presets/Vault.compact`.
fn vault_twins() -> TempDir {
    let directory = work("self");
    let root = directory.path();
    std::fs::create_dir_all(root.join("multisig/presets")).expect("the tree is writable");
    std::fs::copy(
        root.join("src/multisig/presets/Vault.compact"),
        root.join("multisig/presets/Vault.compact"),
    )
    .expect("the source is copyable");
    let artifact = root.join("artifacts/Vault");
    std::fs::create_dir_all(&artifact).expect("the tree is writable");
    std::fs::write(
        artifact.join("circuit-info.json"),
        r#"{
  "generatedAt": "2026-01-01T00:00:00.000Z",
  "source": "multisig/presets/Vault.compact",
  "circuits": [
    { "name": "deposit", "k": 7, "rows": 74 },
    { "name": "withdraw", "k": 8, "rows": 140 }
  ]
}
"#,
    )
    .expect("the artifact is writable");
    directory
}

#[test]
fn an_artifact_naming_two_existing_files_is_not_applied_to_either() {
    for paths in [
        &["src/multisig/presets/Vault.compact"][..],
        &["multisig/presets/Vault.compact"][..],
        &[
            "multisig/presets/Vault.compact",
            "src/multisig/presets/Vault.compact",
        ][..],
    ] {
        let directory = vault_twins();
        let root = directory.path();
        let before = sources(root);

        let mut args = vec!["--no-compile"];
        args.extend(paths);
        let output = fill(root, &args);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(
            output.status.code(),
            Some(EXIT_ERROR),
            "{paths:?}: {stderr}"
        );
        assert!(
            stderr.contains("src/multisig/presets/Vault.compact"),
            "{paths:?}: {stderr}"
        );
        assert_eq!(sources(root), before, "{paths:?}: no value is applied");
    }
}

#[test]
fn a_builder_artifact_applies_from_a_subdirectory_through_a_relative_artifacts_flag() {
    let directory = relocated("src", "artifacts", "");
    let root = directory.path();

    let output = binary()
        .current_dir(root.join("src"))
        .args(["fill-constraints", "--colors=off", "--no-compile"])
        .args(["--artifacts", "../artifacts", "access/Ownable.compact"])
        .output()
        .expect("the binary ran");

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        sources(&root.join("src")),
        sources(&case("no-compile").join("after/src"))
    );
}

#[test]
fn an_artifacts_flag_does_not_move_the_source_root() {
    let directory = relocated("src", "build/artifacts", "");
    let root = directory.path();

    let output = fill(root, &["--no-compile", "--artifacts", "build/artifacts"]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        sources(&root.join("src")),
        sources(&case("no-compile").join("after/src"))
    );
}

#[test]
fn one_source_under_two_spellings_is_one_contract() {
    for flags in [&[][..], &["--no-compile"][..]] {
        let directory = work("no-compile");
        let root = directory.path();
        // A second module measured through the same mock, named with a `..` part.
        std::fs::copy(
            root.join("src/access/Ownable.compact"),
            root.join("src/access/OwnableTwin.compact"),
        )
        .expect("the source is copyable");
        let config =
            std::fs::read_to_string(root.join("compact.toml")).expect("the config is readable");
        std::fs::write(
            root.join("compact.toml"),
            format!(
                "{config}\n[lint.constraints.overrides]\n\"src/access/OwnableTwin.compact\" = \"src/access/test/../test/mocks/MockOwnable.compact\"\n"
            ),
        )
        .expect("the config is writable");

        let output = fill(root, flags);

        assert_eq!(
            output.status.code(),
            Some(0),
            "{flags:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let filled = std::fs::read_to_string(root.join("src/access/Ownable.compact"))
            .expect("the source is readable");
        assert_eq!(
            std::fs::read_to_string(root.join("src/access/OwnableTwin.compact"))
                .expect("the twin is readable"),
            filled,
            "{flags:?}: both files take the one measurement"
        );
    }
}

#[test]
fn a_builder_artifact_is_not_taken_for_a_deeper_file_of_the_same_path() {
    let directory = work("self");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src/presets")).expect("the tree is writable");
    std::fs::copy(
        root.join("src/multisig/presets/Vault.compact"),
        root.join("src/presets/Vault.compact"),
    )
    .expect("the source is copyable");
    // compact-builder records the source relative to `src`, so this one is
    // src/presets/Vault.compact, not src/multisig/presets/Vault.compact.
    let artifact = root.join("artifacts/Vault");
    std::fs::create_dir_all(&artifact).expect("the tree is writable");
    std::fs::write(
        artifact.join("circuit-info.json"),
        r#"{
  "generatedAt": "2026-01-01T00:00:00.000Z",
  "source": "presets/Vault.compact",
  "circuits": [
    { "name": "deposit", "k": 7, "rows": 74 },
    { "name": "withdraw", "k": 8, "rows": 140 }
  ]
}
"#,
    )
    .expect("the artifact is writable");
    let before = sources(root);

    let output = fill(root, &["--no-compile"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR), "{stderr}");
    assert!(
        stderr.contains("src/multisig/presets/Vault.compact"),
        "{stderr}"
    );
    assert_eq!(sources(root), before, "no value is applied");
}

#[test]
fn an_artifact_recording_another_source_is_an_error() {
    let directory = work("no-compile");
    let root = directory.path();
    let artifact = root.join("artifacts/MockOwnable/circuit-info.json");
    let seeded = std::fs::read_to_string(&artifact).expect("the seeded artifact is readable");
    std::fs::write(
        &artifact,
        seeded.replace(
            "src/access/test/mocks/MockOwnable.compact",
            "src/token/test/mocks/MockOwnable.compact",
        ),
    )
    .expect("the artifact is writable");
    let before = sources(root);

    let output = fill(root, &["--no-compile"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(EXIT_ERROR));
    assert!(
        stderr.contains("src/token/test/mocks/MockOwnable.compact"),
        "{stderr}"
    );
    assert!(
        stderr.contains("src/access/test/mocks/MockOwnable.compact"),
        "{stderr}"
    );
    assert!(stderr.contains("constraints.source_root"), "{stderr}");
    assert_eq!(sources(root), before, "no value is applied");
}

#[test]
fn an_artifact_recording_an_empty_source_is_an_error() {
    let directory = work("no-compile");
    let root = directory.path();
    let artifact = root.join("artifacts/MockOwnable/circuit-info.json");
    let seeded = std::fs::read_to_string(&artifact).expect("the seeded artifact is readable");
    std::fs::write(
        &artifact,
        seeded.replace("\"src/access/test/mocks/MockOwnable.compact\"", "\"\""),
    )
    .expect("the artifact is writable");
    let before = sources(root);

    let output = fill(root, &["--no-compile"]);

    assert_eq!(
        output.status.code(),
        Some(EXIT_ERROR),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(sources(root), before, "no value is applied");
}

#[test]
fn an_artifact_recording_its_source_relative_to_src_still_applies() {
    let directory = work("no-compile");
    let root = directory.path();
    let artifact = root.join("artifacts/MockOwnable/circuit-info.json");
    let seeded = std::fs::read_to_string(&artifact).expect("the seeded artifact is readable");
    // The TypeScript builder records the file relative to its own source directory.
    std::fs::write(
        &artifact,
        seeded.replace(
            "\"src/access/test/mocks/MockOwnable.compact\"",
            "\"access/test/mocks/MockOwnable.compact\"",
        ),
    )
    .expect("the artifact is writable");

    let (code, stdout) = code_and_stdout(&fill(root, &["--no-compile"]));

    assert_eq!(stdout, expected("no-compile", "expected.txt"));
    assert_eq!(code, 0);
}

/// The `no-compile` case with its sources under `sources`, its artifacts under `artifacts`,
/// `constraints` appended to its config, and its artifact recording the builder's
/// `access/test/mocks/MockOwnable.compact`.
fn relocated(sources: &str, artifacts: &str, constraints: &str) -> TempDir {
    let directory = TempDir::new().expect("a temporary directory is available");
    let root = directory.path();
    let case = case("no-compile");

    let config = std::fs::read_to_string(case.join("compact.toml")).expect("the case has a config");
    std::fs::write(
        root.join("compact.toml"),
        format!("{config}\n[lint.constraints]\n{constraints}"),
    )
    .expect("the config is writable");
    for (from, to) in [("src", sources), ("artifacts", artifacts)] {
        std::fs::create_dir_all(root.join(to)).expect("the tree is writable");
        copy_tree(&case.join("before").join(from), &root.join(to));
    }

    let artifact = root.join(artifacts).join("MockOwnable/circuit-info.json");
    let seeded = std::fs::read_to_string(&artifact).expect("the seeded artifact is readable");
    std::fs::write(
        &artifact,
        seeded.replace(
            "\"src/access/test/mocks/MockOwnable.compact\"",
            "\"access/test/mocks/MockOwnable.compact\"",
        ),
    )
    .expect("the artifact is writable");
    directory
}

#[test]
fn a_builder_artifact_applies_when_the_config_sits_above_the_package() {
    let directory = relocated(
        "contracts/src",
        "contracts/artifacts",
        "artifacts = \"contracts/artifacts\"\n",
    );
    let root = directory.path();

    let output = fill(root, &["--no-compile"]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        sources(&root.join("contracts/src")),
        sources(&case("no-compile").join("after/src"))
    );
}

#[test]
fn a_builder_artifact_applies_relative_to_a_configured_source_root() {
    let directory = relocated("lib", "artifacts", "source_root = \"lib\"\n");
    let root = directory.path();

    let output = fill(root, &["--no-compile"]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        sources(&root.join("lib")),
        sources(&case("no-compile").join("after/src"))
    );
}

#[test]
fn the_summary_goes_to_stderr_and_the_changes_to_stdout() {
    let directory = work("basic");
    let output = fill(directory.path(), &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(stderr.starts_with("Checked 1 file in "), "{stderr}");
    assert!(
        stderr.ends_with(". Filled 2 values in 1 file.\nFound 1 warning.\n"),
        "{stderr}"
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(" fill  FIXED  "),
        "the changes belong on stdout"
    );
}

#[test]
fn kept_artifacts_land_in_the_directory_the_flag_names() {
    let directory = work("override");
    let artifacts = directory.path().join("artifacts");
    fill(
        directory.path(),
        &[
            "--artifacts",
            artifacts.to_str().expect("the path is UTF-8"),
        ],
    );

    assert!(
        artifacts
            .join("MockUtilities/compiler/contract-info.json")
            .is_file()
    );
}
