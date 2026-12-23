//! The built-in `@openzeppelin/compact-simulator`: which module a spec gets under each
//! `[test] simulator` value, the notice for a shadowed installed copy, and
//! `--write-types`.
//!
//! Each case builds its project in a temp directory: the specs, a `compact.toml`,
//! `node_modules` linked to the engine's pinned runtime install (the built-in imports
//! `@midnightntwrk/compact-runtime-v1`), and, one level up, a fake installed package.

#![cfg(unix)]

mod support;

use std::path::{Path, PathBuf};

use compact_test::{Listener, RunOptions, RunReport, TestStatus};
use tempfile::TempDir;

use support::{first_messages, statuses};

/// The engine fixture whose install holds `@midnightntwrk/compact-runtime-v1` 0.23.0.
fn runtime_install() -> PathBuf {
    let install = support::fixture("../../../compact-engine/tests/fixtures/pin-0.23/node_modules");
    assert!(
        install.join("@midnightntwrk/compact-runtime-v1").is_dir(),
        "run `npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/pin-0.23` first"
    );
    install
}

const WHICH_SPEC: &str = "import { expect, it } from 'vitest';

it('gets the expected simulator', async () => {
  const simulator = await import('@openzeppelin/compact-simulator');
  const which = 'defineSimulator' in simulator ? 'builtin' : simulator.which;
  expect(which).toBe(process.env.WHICH);
});
";

/// A fake installed simulator: its `package.json` and an entry exporting `which`.
fn install_fake(node_modules: &Path, package_json: &str) -> PathBuf {
    let dir = node_modules.join("@openzeppelin/compact-simulator");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("package.json"), package_json).unwrap();
    std::fs::write(dir.join("index.js"), "export const which = 'installed';\n").unwrap();
    std::fs::canonicalize(dir).unwrap()
}

fn fake_package_json(version: &str) -> String {
    format!(
        "{{ \"name\": \"@openzeppelin/compact-simulator\", \"version\": \"{version}\", \
         \"type\": \"module\", \"exports\": {{ \".\": \"./index.js\" }} }}\n"
    )
}

/// `<temp>/<project>` with `compact.toml`, the specs and the runtime link.
fn project(
    temp: &TempDir,
    at: &str,
    key: Option<&str>,
    which: &str,
    specs: &[(&str, &str)],
) -> PathBuf {
    let project = temp.path().join(at);
    std::fs::create_dir_all(&project).unwrap();
    let key = key.map_or_else(String::new, |value| format!("simulator = \"{value}\"\n"));
    std::fs::write(
        project.join("compact.toml"),
        format!("[test]\n{key}\n[test.env]\nWHICH = \"{which}\"\n"),
    )
    .unwrap();
    std::os::unix::fs::symlink(runtime_install(), project.join("node_modules")).unwrap();
    for (name, text) in specs {
        std::fs::write(project.join(name), text).unwrap();
    }
    project
}

/// Every notice the run gave.
#[derive(Default)]
struct Notices(Vec<(PathBuf, String)>);

impl Listener for Notices {
    fn simulator_shadowed(&mut self, installed: &Path, version: &str) {
        self.0.push((installed.to_owned(), version.to_owned()));
    }
}

fn run(project: &Path, jobs: usize) -> (RunReport, Vec<(PathBuf, String)>) {
    let temp = tempfile::tempdir().unwrap();
    let mut options = RunOptions::new(project, project, temp.path());
    options.jobs = std::num::NonZeroUsize::new(jobs).unwrap();
    let mut notices = Notices::default();
    let report = compact_test::run(&options, &mut notices).unwrap();
    (report, notices.0)
}

fn assert_passed(report: &RunReport) {
    for file in &report.files {
        assert!(file.errors.is_empty(), "{file:?}");
        for (name, status) in statuses(file) {
            assert_eq!(
                status,
                TestStatus::Passed,
                "{}: {name}: {file:?}",
                file.relative
            );
        }
    }
}

#[test]
fn the_simulator_key_decides_the_module_and_the_notice() {
    for (key, installed, which, notified) in [
        (None, true, "builtin", true),
        (None, false, "builtin", false),
        (Some("builtin"), true, "builtin", false),
        (Some("builtin"), false, "builtin", false),
        (Some("installed"), true, "installed", false),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fake = installed.then(|| {
            install_fake(
                &temp.path().join("node_modules"),
                &fake_package_json("0.5.0"),
            )
        });
        let project = project(
            &temp,
            "project",
            key,
            which,
            &[("which.test.ts", WHICH_SPEC)],
        );
        let (report, notices) = run(&project, 1);
        assert_passed(&report);
        let expected: Vec<(PathBuf, String)> = fake
            .filter(|_| notified)
            .map(|dir| (dir, "0.5.0".to_owned()))
            .into_iter()
            .collect();
        assert_eq!(notices, expected, "{key:?} installed={installed}");
    }
}

#[test]
fn the_installed_choice_never_falls_back_to_the_builtin() {
    let temp = tempfile::tempdir().unwrap();
    let project = project(
        &temp,
        "project",
        Some("installed"),
        "installed",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let (report, notices) = run(&project, 1);
    let message = first_messages(&report.files[0])[0]
        .clone()
        .unwrap_or_default();
    assert!(
        message.contains("Cannot find package '@openzeppelin/compact-simulator'"),
        "{message}"
    );
    assert!(notices.is_empty());
}

#[test]
fn the_shadow_notice_prints_once_with_four_jobs() {
    let temp = tempfile::tempdir().unwrap();
    install_fake(
        &temp.path().join("node_modules"),
        &fake_package_json("0.5.0"),
    );
    let specs: Vec<(String, &str)> = (0..6)
        .map(|index| (format!("which{index}.test.ts"), WHICH_SPEC))
        .collect();
    let specs: Vec<(&str, &str)> = specs
        .iter()
        .map(|(name, text)| (name.as_str(), *text))
        .collect();
    let project = project(&temp, "project", None, "builtin", &specs);
    let (report, notices) = run(&project, 4);
    assert_eq!(report.files.len(), 6);
    assert_passed(&report);
    assert_eq!(notices.len(), 1, "{notices:?}");
}

#[test]
fn the_shadow_walk_tolerates_a_broken_package_json() {
    let temp = tempfile::tempdir().unwrap();
    let fake = install_fake(&temp.path().join("node_modules"), "{ \"version\": ");
    let project = project(
        &temp,
        "workspace/project",
        None,
        "builtin",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let (report, notices) = run(&project, 1);
    assert_passed(&report);
    assert_eq!(notices, [(fake, "unknown".to_owned())]);
}

#[test]
fn the_shadow_notice_names_an_installed_copy_of_the_same_version() {
    let temp = tempfile::tempdir().unwrap();
    let fake = install_fake(
        &temp.path().join("node_modules"),
        &fake_package_json(compact_simulate::VERSION),
    );
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let (_, notices) = run(&project, 1);
    assert_eq!(notices, [(fake, compact_simulate::VERSION.to_owned())]);
}

#[test]
fn the_shadow_notice_names_a_copy_installed_below_the_root() {
    let temp = tempfile::tempdir().unwrap();
    let project = project(&temp, "project", None, "builtin", &[]);
    let fake = install_fake(
        &project.join("pkg/node_modules"),
        &fake_package_json("0.5.0"),
    );
    std::fs::write(project.join("pkg/which.test.ts"), WHICH_SPEC).unwrap();
    let (report, notices) = run(&project, 1);
    assert_eq!(report.files.len(), 1);
    assert_passed(&report);
    assert_eq!(notices, [(fake, "0.5.0".to_owned())]);
}

#[test]
fn the_shadow_notice_strips_control_characters_and_cuts_the_version() {
    let temp = tempfile::tempdir().unwrap();
    let version = "1.0\n\u{1b}[31mcompact-test: FAKE LINE and more";
    let package_json = serde_json::json!({
        "name": "@openzeppelin/compact-simulator",
        "version": version,
        "type": "module",
        "exports": { ".": "./index.js" },
    });
    let fake = install_fake(&temp.path().join("node_modules"), &package_json.to_string());
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let shown = "1.0[31mcompact-test:FAKELINEandm";
    let (_, notices) = run(&project, 1);
    assert_eq!(notices, [(fake.clone(), shown.to_owned())]);
    // Format characters, line and paragraph separators and spaces are dropped too; a
    // version left empty reads as a missing one.
    for (version, expected) in [
        ("1.0\u{202e}\u{2028}\u{2029} 2", "1.02"),
        ("\u{202e} \u{2028}", "unknown"),
        ("", "unknown"),
    ] {
        let package_json = serde_json::json!({ "version": version });
        std::fs::write(fake.join("package.json"), package_json.to_string()).unwrap();
        let (_, notices) = run(&project, 1);
        assert_eq!(
            notices,
            [(fake.clone(), expected.to_owned())],
            "{version:?}"
        );
    }
    std::fs::write(
        fake.join("package.json"),
        serde_json::json!({ "version": version }).to_string(),
    )
    .unwrap();
    let output = support::binary(&project)
        .args(["--json", "-"])
        .env("TMPDIR", temp.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!(
            "compact-test: specs get the built-in @openzeppelin/compact-simulator {}; the installed {shown} at {} is not loaded (set [test] simulator = \"installed\" to load it)\n",
            compact_simulate::VERSION,
            fake.display()
        )
    );
}

#[test]
fn no_shadow_notice_when_no_module_imports_the_package() {
    let temp = tempfile::tempdir().unwrap();
    install_fake(
        &temp.path().join("node_modules"),
        &fake_package_json("0.5.0"),
    );
    let spec =
        "import { expect, it } from 'vitest';\n\nit('runs', () => {\n  expect(1).toBe(1);\n});\n";
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[("plain.test.ts", spec)],
    );
    let (report, notices) = run(&project, 1);
    assert_passed(&report);
    assert!(notices.is_empty(), "{notices:?}");
}

#[test]
fn a_spec_imports_the_package_by_name_and_gets_one_module() {
    let temp = tempfile::tempdir().unwrap();
    // A package that imports the simulator by name, found walking up from the project.
    let uses = temp.path().join("node_modules/uses-simulator");
    std::fs::create_dir_all(&uses).unwrap();
    std::fs::write(
        uses.join("package.json"),
        "{ \"name\": \"uses-simulator\", \"type\": \"module\", \"exports\": \"./index.js\" }\n",
    )
    .unwrap();
    std::fs::write(
        uses.join("index.js"),
        "export { defineSimulator } from '@openzeppelin/compact-simulator';\n",
    )
    .unwrap();
    let spec = "import { expect, it } from 'vitest';
import * as entry from '@openzeppelin/compact-simulator';
import { defineSimulator as fromPackage } from 'uses-simulator';
import { defineSimulator as fromHelper } from './helper.ts';

it('every spelling of the package is one module', async () => {
  const byUrl = await import('engine:@openzeppelin/compact-simulator');
  expect(typeof entry.defineSimulator).toBe('function');
  expect(fromHelper).toBe(entry.defineSimulator);
  expect(fromPackage).toBe(entry.defineSimulator);
  expect(byUrl.defineSimulator).toBe(entry.defineSimulator);
});
";
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[
            ("identity.test.ts", spec),
            (
                "helper.ts",
                "export { defineSimulator } from '@openzeppelin/compact-simulator';\n",
            ),
        ],
    );
    let (report, _) = run(&project, 1);
    assert_eq!(report.files.len(), 1);
    assert_passed(&report);
}

#[test]
fn the_shadow_notice_leaves_json_stdout_clean() {
    let temp = tempfile::tempdir().unwrap();
    let fake = install_fake(
        &temp.path().join("node_modules"),
        &fake_package_json("0.5.0"),
    );
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let output = support::binary(&project)
        .args(["--json", "-"])
        .env("TMPDIR", temp.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["numPassedTests"], 1);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        format!(
            "compact-test: specs get the built-in @openzeppelin/compact-simulator {}; the installed 0.5.0 at {} is not loaded (set [test] simulator = \"installed\" to load it)\n",
            compact_simulate::VERSION,
            fake.display()
        )
    );
}

/// Sets every time field of a JSON report to zero.
fn zero_times(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                if matches!(key.as_str(), "startTime" | "endTime" | "duration") {
                    *field = serde_json::Value::from(0);
                } else {
                    zero_times(field);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(zero_times),
        _ => {}
    }
}

#[test]
fn the_notice_follows_the_key_and_leaves_the_json_report_equal() {
    let temp = tempfile::tempdir().unwrap();
    let project = project(
        &temp,
        "project",
        None,
        "builtin",
        &[("which.test.ts", WHICH_SPEC)],
    );
    let json_run = || {
        let output = support::binary(&project)
            .args(["--json", "-"])
            .env("TMPDIR", temp.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let mut report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        zero_times(&mut report);
        let report = serde_json::to_string_pretty(&report).unwrap();
        (report, String::from_utf8(output.stderr).unwrap())
    };
    let (alone, quiet) = json_run();
    install_fake(
        &temp.path().join("node_modules"),
        &fake_package_json("0.5.0"),
    );
    let (shadowing, notice) = json_run();
    // An explicit `"builtin"` is a decision: the binary prints no notice.
    std::fs::write(
        project.join("compact.toml"),
        "[test]\nsimulator = \"builtin\"\n\n[test.env]\nWHICH = \"builtin\"\n",
    )
    .unwrap();
    let (chosen, silent) = json_run();
    assert_eq!(quiet, "");
    assert!(
        notice.starts_with("compact-test: specs get the built-in "),
        "{notice}"
    );
    assert_eq!(silent, "");
    assert_eq!(shadowing, alone);
    assert_eq!(chosen, alone);
}

#[test]
fn simulator_tampering_stays_in_its_file() {
    let spec =
        "import { AbstractSimulator, createSimulator } from '@openzeppelin/compact-simulator';
import { expect, it } from 'vitest';

it('sees a pristine simulator, then tampers with it', () => {
  expect(Object.hasOwn(AbstractSimulator.prototype.as, 'tampered')).toBe(false);
  expect(Object.hasOwn(createSimulator, 'tampered')).toBe(false);
  AbstractSimulator.prototype.as = Object.assign(() => undefined, { tampered: true });
  Object.assign(createSimulator, { tampered: true });
});
";
    let temp = tempfile::tempdir().unwrap();
    let project = project(
        &temp,
        "project",
        Some("builtin"),
        "builtin",
        &[("a.test.ts", spec), ("b.test.ts", spec)],
    );
    let (report, _) = run(&project, 1);
    assert_eq!(report.files.len(), 2);
    for file in &report.files {
        assert_eq!(file.tests.len(), 1, "{file:?}");
    }
    assert_passed(&report);
}

/// Laid out as the spec vitest 5.1.1 ran: the call is at line 5, column 3.
const STACK_SPEC: &str = "import { composePrivateState } from '@openzeppelin/compact-simulator';
import { it } from 'vitest';

it('shows where the simulator threw', () => {
  composePrivateState(
    () => ({ a: 1 }),
    () => ({ a: 2 }),
  );
});
";

#[test]
fn simulator_frames_keep_their_ts_positions() {
    let temp = tempfile::tempdir().unwrap();
    let project = project(
        &temp,
        "project",
        Some("builtin"),
        "builtin",
        &[("stack.test.ts", STACK_SPEC)],
    );
    let (report, _) = run(&project, 1);
    let failure = &report.files[0].tests[0].failures[0];
    let stack = failure.stack.as_deref().unwrap();
    let source = compact_simulate::sources()
        .iter()
        .find(|source| source.path == "factory/composeParts.ts")
        .unwrap()
        .text;
    let prefix = "engine:compact-simulate/internal/factory/composeParts.ts:";
    let mut pointed = Vec::new();
    for frame in stack.lines() {
        let Some((_, position)) = frame.split_once(prefix) else {
            continue;
        };
        let (line, column) = position.trim_end_matches(')').split_once(':').unwrap();
        let line: usize = line.parse().unwrap();
        let column: usize = column.parse().unwrap();
        let text = source.lines().nth(line - 1).unwrap();
        pointed.push(text.get(column - 1..).unwrap_or_default());
    }
    // vitest names these four positions in composeParts.ts for this spec, outermost last.
    let calls = ["new Error(", "forEach(", "mergeParts(", "composeParts("];
    assert_eq!(pointed.len(), calls.len(), "{stack}");
    for (text, call) in pointed.iter().zip(calls) {
        assert!(text.starts_with(call), "{call} at {text:?}\n{stack}");
    }
    assert_eq!(
        stack.lines().last(),
        Some("at stack.test.ts:5:3"),
        "{stack}"
    );
}

#[test]
fn write_types_runs_no_spec_and_reads_no_config() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("compact.toml"), "[[").unwrap();
    std::fs::write(
        temp.path().join("ran.test.ts"),
        "console.log('SPEC RAN');\nimport { it } from 'vitest';\nit('ran', () => {});\n",
    )
    .unwrap();
    let output = support::bare_binary(temp.path())
        .args(["--write-types", "types/compact-simulator"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let index = temp.path().join("types/compact-simulator/index.ts");
    assert!(index.is_file());

    let foreign = temp.path().join("types/compact-simulator/src/index.ts");
    std::fs::write(&foreign, "export const mine = 1;\n").unwrap();
    let output = support::bare_binary(temp.path())
        .args(["--write-types", "types/compact-simulator"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        stderr,
        format!(
            "compact-test: cannot write types into {}: {} was not written by compact-test\n",
            temp.path().join("types/compact-simulator").display(),
            foreign.display()
        )
    );
}

#[test]
fn write_types_resolves_a_leading_dot_dot_and_refuses_a_later_one() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir_all(project.join("types/src")).unwrap();
    std::fs::write(project.join("index.ts"), "export const mine = 1;\n").unwrap();
    std::fs::write(project.join("types/src/index.ts"), "export {};\n").unwrap();
    for target in ["nope/..", "types/nope/..", "nope/../types"] {
        let output = support::bare_binary(&project)
            .args(["--write-types", target])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{target}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let shown = project.join(target);
        assert_eq!(
            stderr,
            format!(
                "compact-test: cannot write types into {}: {} holds \"..\" after a directory name\n",
                shown.display(),
                shown.display()
            ),
            "{target}"
        );
        assert!(!project.join("nope").exists(), "{target}");
    }
    assert_eq!(
        std::fs::read_to_string(project.join("index.ts")).unwrap(),
        "export const mine = 1;\n"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("types/src/index.ts")).unwrap(),
        "export {};\n"
    );
    for (target, written) in [("../sibling", "sibling"), ("./../other/.", "other")] {
        let output = support::bare_binary(&project)
            .args(["--write-types", target])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{target}: {output:?}");
        assert!(
            temp.path().join(written).join("index.ts").is_file(),
            "{target}"
        );
    }
}

#[test]
fn write_types_with_another_argument_is_a_usage_error() {
    let temp = tempfile::tempdir().unwrap();
    for args in [
        &["--write-types", "types", "--json", "report.json"][..],
        &["--write-types", "types", "somefilter"],
        &["--root", "elsewhere", "--write-types", "types"],
        &["-t", "name", "--write-types", "types"],
    ] {
        let output = support::bare_binary(temp.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert!(!temp.path().join("types").exists(), "{args:?}");
        assert!(!temp.path().join("report.json").exists(), "{args:?}");
    }
}
