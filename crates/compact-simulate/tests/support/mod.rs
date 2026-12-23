//! The guard's tree: every path into `packages/simulator` and the crate's fixtures.

#![allow(dead_code, reason = "each test binary uses a subset")]

use std::borrow::Cow;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use compact_test::{RunOptions, RunReport, TestStatus};
use tempfile::TempDir;

/// The TypeScript package the built-in is made from.
pub fn package_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/simulator")
}

/// `crates/compact-simulate/tests/fixtures`.
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The command that installs the guard's fixture, run from the repo root.
pub const NPM_CI: &str = "npm ci --ignore-scripts --no-audit --no-fund --prefix crates/compact-simulate/tests/fixtures/package-specs";

/// The fixture's `node_modules`. A missing install fails, naming the command: the guard
/// never skips.
pub fn require_install(dir: &Path) -> PathBuf {
    let modules = dir.join("node_modules");
    assert!(
        modules
            .join("@midnightntwrk/compact-runtime-v1/package.json")
            .is_file(),
        "the guard's fixture install is missing: run `{NPM_CI}` from the repo root"
    );
    modules
}

/// What the tree's `src` holds.
#[derive(Clone, Copy)]
pub enum Src {
    /// The package's sources as they are.
    Package,
    /// Each source starts with a throw, so loading one from disk fails.
    Throwing,
}

/// A copy of the package's specs ready for `compact-test`: `test/` without the ignored
/// artifacts, `src/`, `package.json` (its `"type": "module"` makes the compiled contracts
/// ES modules), the committed artifacts, a `compact.toml`, and `node_modules` linked to
/// the fixture install. Only `node_modules` is a link: `compact-test` skips linked specs.
pub struct Tree {
    temp: TempDir,
}

impl Tree {
    pub fn new(src: Src) -> Self {
        let modules = require_install(&fixtures().join("package-specs"));
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let package = package_dir();
        let artifacts = package.join("test/fixtures/artifacts");
        copy_dir(&package.join("test"), &root.join("test"), &|path| {
            path == artifacts
        });
        copy_dir(
            &fixtures().join("artifacts"),
            &root.join("test/fixtures/artifacts"),
            &|_| false,
        );
        copy_dir(&package.join("src"), &root.join("src"), &|_| false);
        if let Src::Throwing = src {
            for path in files(&root.join("src")) {
                let text = std::fs::read_to_string(&path).unwrap();
                let name = path.strip_prefix(root).unwrap().display().to_string();
                let thrown = format!("throw new Error('src loaded from disk: {name}');\n{text}");
                std::fs::write(&path, thrown).unwrap();
            }
        }
        std::fs::copy(package.join("package.json"), root.join("package.json")).unwrap();
        std::fs::write(
            root.join("compact.toml"),
            "[test]\ninclude = [\"test/**/*.test.ts\"]\n\n[test.env]\nMIDNIGHT_BACKEND = \"dry\"\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(modules, root.join("node_modules")).unwrap();
        Self { temp }
    }

    pub fn root(&self) -> &Path {
        self.temp.path()
    }

    /// Runs every spec of the tree. With `redirect`, the tree's `src` is served by the
    /// built-ins, as the package's specs import it by path. `builtins` override those of
    /// the same name.
    pub fn run(&self, redirect: bool, builtins: Vec<(String, Cow<'static, str>)>) -> RunReport {
        self.run_only(&[], redirect, builtins)
    }

    /// As [`run`](Self::run), for the spec files whose path contains one of `filters`
    /// (all of them when empty).
    pub fn run_only(
        &self,
        filters: &[&str],
        redirect: bool,
        builtins: Vec<(String, Cow<'static, str>)>,
    ) -> RunReport {
        let temp = tempfile::tempdir().unwrap();
        let mut options = RunOptions::new(self.root(), self.root(), temp.path());
        options.jobs = NonZeroUsize::new(4).unwrap();
        options.builtins = builtins;
        options.filters = filters.iter().map(|filter| (*filter).to_owned()).collect();
        if redirect {
            options.redirects = vec![(
                self.root().join("src"),
                compact_simulate::INTERNAL_PREFIX.to_owned(),
            )];
        }
        compact_test::run(&options, &mut ()).unwrap()
    }

    /// Writes `text` at `relative` under the tree, creating its directory.
    pub fn write(&self, relative: &str, text: &str) {
        let path = self.root().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// Every entry under `dir` that is not a directory, links included and not followed,
/// sorted.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(at) = pending.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// Copies `from` into `to`, files only, leaving out every path `skip` names.
fn copy_dir(from: &Path, to: &Path, skip: &dyn Fn(&Path) -> bool) {
    for path in files(from) {
        if path.ancestors().any(skip) {
            continue;
        }
        let target = to.join(path.strip_prefix(from).unwrap());
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(&path, &target).unwrap();
    }
}

/// The package's spec files: vitest's `include` is `test/**/*.test.ts`.
pub fn spec_count() -> usize {
    files(&package_dir().join("test"))
        .iter()
        .filter(|path| path.to_string_lossy().ends_with(".test.ts"))
        .count()
}

/// Each file error, unhandled error and test that did not pass, as one line.
pub fn not_passed(report: &RunReport) -> Vec<String> {
    let mut lines = Vec::new();
    for file in &report.files {
        for error in &file.errors {
            lines.push(format!("{}: {}", file.relative, error.failure.headline()));
        }
        for error in &file.unhandled {
            lines.push(format!(
                "{}: unhandled {}",
                file.relative,
                error.failure.headline()
            ));
        }
        for test in &file.tests {
            if test.status != TestStatus::Passed {
                let why = test.failures.first().map(compact_test::Failure::headline);
                lines.push(format!(
                    "{} > {}: {:?} {}",
                    file.relative,
                    test.full_name(),
                    test.status,
                    why.unwrap_or_default()
                ));
            }
        }
    }
    lines
}

/// The test count over every file.
pub fn test_count(report: &RunReport) -> usize {
    report.files.iter().map(|file| file.tests.len()).sum()
}
