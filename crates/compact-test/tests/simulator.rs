//! The built-in `@openzeppelin/compact-simulator`: which module a spec gets under each
//! `[test] simulator` value, the notice for a shadowed installed copy, and
//! `--write-types`.
//!
//! Each case builds its project in a temp directory: the specs, a `compact.toml`,
//! `node_modules` linked to the engine's pinned runtime install (the built-in imports
//! `@midnight-ntwrk/compact-runtime`), and, one level up, a fake installed package.

#![cfg(unix)]

mod support;

use std::path::{Path, PathBuf};

use compact_test::{Listener, RunOptions, RunReport, TestStatus};
use tempfile::TempDir;

use support::{first_messages, statuses};

/// The engine fixture whose install holds `@midnight-ntwrk/compact-runtime` 0.21.0.
fn runtime_install() -> PathBuf {
    let install = support::fixture("../../../compact-engine/tests/fixtures/pin-0.21/node_modules");
    assert!(
        install.join("@midnight-ntwrk/compact-runtime").is_dir(),
        "run `npm ci --ignore-scripts --prefix crates/compact-engine/tests/fixtures/pin-0.21` first"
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
    assert!(stderr.contains(&foreign.display().to_string()), "{stderr}");
}
