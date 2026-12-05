//! The redirect seam: modules that resolve to files under a directory are served by
//! built-ins, so a source tree runs as built-in modules with its specs unedited.

mod support;

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use compact_test::{Error, FileReport, RunOptions, RunReport, TestStatus};

use support::statuses;

/// The built-ins the fixture's `src` files redirect to, plus a stand-in for a simulator
/// internal that specs must not reach.
fn builtins() -> Vec<(String, Cow<'static, str>)> {
    [
        (
            "fake-sim/internal/index.ts",
            "export const where = 'builtin';\nexport { helper } from './helper.ts';\n",
        ),
        ("fake-sim/internal/helper.ts", "export const helper = {};\n"),
        (
            "fake-sim/internal/uses-pkg.ts",
            "export { where } from 'fake-pkg';\n\
             export const later = () => import('fake-pkg').then((m) => m.where);\n",
        ),
        ("compact-simulate/internal/index.ts", "export {};\n"),
    ]
    .into_iter()
    .map(|(name, source)| (name.to_owned(), Cow::Borrowed(source)))
    .collect()
}

fn options(temp: &Path, dir: PathBuf) -> RunOptions {
    let mut options = support::options("redirect", temp);
    options.builtins = builtins();
    options.redirects = vec![(dir, "fake-sim/internal/".to_owned())];
    options
}

fn assert_all_passed(file: &FileReport) {
    assert!(
        file.errors.is_empty(),
        "{}: {:?}",
        file.relative,
        file.errors
    );
    assert!(!file.tests.is_empty(), "{}", file.relative);
    for (name, status) in statuses(file) {
        assert_eq!(
            status,
            TestStatus::Passed,
            "{}: {name}: {file:?}",
            file.relative
        );
    }
}

fn relatives(report: &RunReport) -> Vec<&str> {
    report
        .files
        .iter()
        .map(|file| file.relative.as_str())
        .collect()
}

#[test]
fn a_redirected_file_is_served_by_its_builtin() {
    let temp = tempfile::tempdir().unwrap();
    let report = support::run_with(&options(temp.path(), support::fixture("redirect/src")));
    assert_eq!(
        relatives(&report),
        [
            "internal.test.ts",
            "mocked.test.ts",
            "served.test.ts",
            "src/own.test.ts"
        ]
    );
    for file in &report.files {
        assert_all_passed(file);
    }
}

#[test]
fn without_the_redirect_the_files_load_from_disk() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = options(temp.path(), support::fixture("redirect/src"));
    options.redirects.clear();
    options.filters = vec!["served".to_owned()];
    let report = support::run_with(&options);
    let served = &report.files[0];
    assert!(served.tests.is_empty());
    assert_eq!(
        served.errors[0].failure.headline(),
        "Error: src loaded from disk: index.ts"
    );
}

#[cfg(unix)]
#[test]
fn a_redirect_through_a_symlinked_path_still_applies() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(support::fixture("redirect/src"), &link).unwrap();
    let mut options = options(temp.path(), link);
    options.filters = vec!["served".to_owned()];
    let report = support::run_with(&options);
    assert_eq!(relatives(&report), ["served.test.ts"]);
    assert_all_passed(&report.files[0]);
}

#[test]
fn a_static_import_of_a_redirected_file_without_a_builtin_fails_its_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("compact.toml"), "").unwrap();
    std::fs::write(root.join("src/extra.ts"), "export const disk = true;\n").unwrap();
    std::fs::write(
        root.join("static.test.ts"),
        "import { it } from 'vitest';\nimport './src/extra.ts';\n\nit('never runs', () => {});\n",
    )
    .unwrap();
    let mut options = RunOptions::new(&root, &root, temp.path());
    options.redirects = vec![(root.join("src"), "fake-sim/internal/".to_owned())];
    let report = support::run_with(&options);
    let file = &report.files[0];
    assert!(file.tests.is_empty(), "{file:?}");
    assert_eq!(report.exit_code(false), 1);
    let headline = file.errors[0].failure.headline();
    assert!(
        headline.contains("fake-sim/internal/extra.ts"),
        "{headline}"
    );
}

#[test]
fn a_spec_static_import_of_a_simulator_internal_fails_its_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("compact.toml"), "").unwrap();
    std::fs::write(
        root.join("static.test.ts"),
        "import { it } from 'vitest';\nimport 'compact-simulate/internal/index.ts';\n\nit('never runs', () => {});\n",
    )
    .unwrap();
    let report = support::run_with(&RunOptions::new(&root, &root, temp.path()));
    let file = &report.files[0];
    assert!(file.tests.is_empty(), "{file:?}");
    let headline = file.errors[0].failure.headline();
    assert!(headline.contains("runner modules only"), "{headline}");
}

#[test]
fn a_missing_redirect_dir_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    for dir in [
        temp.path().join("missing"),
        support::fixture("redirect/package.json"),
    ] {
        let error = compact_test::run(&options(temp.path(), dir.clone()), &mut ()).unwrap_err();
        assert!(
            matches!(&error, Error::Redirect { path, .. } if *path == dir),
            "{error:?}"
        );
    }
}
