//! Runs the binaries on a copy of a fixture case, with the stub toolchain.
//!
//! A case under `tests/fixtures/<case>/` is an input tree. `expected/<run>.txt` holds a
//! run's exit code, stdout, stderr and stub calls; `expected/<run>/` holds every file the
//! run created or changed, at its path. Fixtures spell the path segments `artifacts` and
//! `dist` as `_artifacts` and `_dist`, because the root `.gitignore` hides both; the
//! harness respells them both ways. `COMPACT_BUILD_BLESS=1` writes actual output over the
//! expectations instead of comparing.

#![allow(dead_code, reason = "each test binary uses part of the harness")]

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Set to `1`, each run writes its actual output to its expectations instead of comparing.
pub const BLESS: &str = "COMPACT_BUILD_BLESS";

/// A run that takes longer fails: a hang must not stall the suite.
pub const TIMEOUT: Duration = Duration::from_mins(1);

const EXPECTED: &str = "expected";

/// Case entries that are expectations or notes, never inputs.
const NOT_INPUTS: [&str; 2] = [EXPECTED, "README.md"];

/// Stands for the run's root directory in a transcript.
pub const ROOT: &str = "<root>";

/// Stands for `tests/fixtures/bin` in a transcript.
pub const BIN: &str = "<bin>";

/// Path segments the root `.gitignore` hides, and how fixtures spell them.
const RESPELLED: [(&str, &str); 2] = [("artifacts", "_artifacts"), ("dist", "_dist")];

/// Variables the binaries or the stubs read. Every run starts without them.
const SCRUBBED: [&str; 18] = [
    "SKIP_ZK",
    "COMPACT_BUILD_COMPACT_BIN",
    "COMPACT_MOCK_BINARY",
    "COMPACT_MOCK_COMPACT_BIN",
    "COMPACT_DIRECTORY",
    "NO_COLOR",
    "FORCE_COLOR",
    "CI",
    "STUB_LOG",
    "STUB_NAME",
    "STUB_FAIL_CALL",
    "STUB_KILL_CALL",
    "STUB_VANISH_AFTER",
    "STUB_TTY",
    "STUB_ENV",
    "STUB_TSC",
    "STUB_MOCK_EXIT",
    "TERM",
];

/// `tests/fixtures`.
#[must_use]
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The stub toolchain: `compact`, `compact-alt`, `tsc` and `compact-mock-stub`.
#[must_use]
pub fn bin_dir() -> PathBuf {
    fixtures().join("bin")
}

/// `sh`, `bash`, `script`, `find`, `cp`, `rm` and `mkdir`, each logging `tripwire <name>`
/// and exiting 97.
#[must_use]
pub fn tripwire_dir() -> PathBuf {
    fixtures().join("tripwire")
}

/// One entry of a tree. Links are recorded by their text, never followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Dir,
    File(Vec<u8>),
    Link(PathBuf),
    Special,
}

/// Every entry under a root, keyed by its `/`-separated relative path.
pub type Tree = BTreeMap<String, Entry>;

/// Every path under `root`, with file bytes and link text.
#[must_use]
pub fn snapshot(root: &Path) -> Tree {
    let mut entries = Tree::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let Ok(listing) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in listing {
            let path = entry.expect("the directory is readable").path();
            let relative = relative_text(root, &path);
            let metadata = std::fs::symlink_metadata(&path).expect("the entry exists");
            let found = if metadata.is_symlink() {
                Entry::Link(std::fs::read_link(&path).expect("the link is readable"))
            } else if metadata.is_dir() {
                pending.push(path);
                Entry::Dir
            } else if metadata.is_file() {
                Entry::File(std::fs::read(&path).expect("the file is readable"))
            } else {
                Entry::Special
            };
            entries.insert(relative, found);
        }
    }
    entries
}

/// The files `after` holds that `before` did not, or held with other bytes. Each
/// `circuit-info.json` has its timestamp checked and masked.
#[must_use]
pub fn changed_files(before: &Tree, after: &Tree) -> BTreeMap<String, Vec<u8>> {
    after
        .iter()
        .filter(|(path, entry)| before.get(*path) != Some(entry))
        .filter_map(|(path, entry)| match entry {
            Entry::File(bytes) if path.ends_with("circuit-info.json") => {
                Some((path.clone(), mask_generated_at(path, bytes)))
            }
            Entry::File(bytes) => Some((path.clone(), bytes.clone())),
            _ => None,
        })
        .collect()
}

/// `tree` minus every path at or below one of `prefixes`.
#[must_use]
pub fn without(tree: &Tree, prefixes: &[&str]) -> Tree {
    tree.iter()
        .filter(|(path, _)| {
            !prefixes
                .iter()
                .any(|prefix| *path == prefix || path.starts_with(&format!("{prefix}/")))
        })
        .map(|(path, entry)| (path.clone(), entry.clone()))
        .collect()
}

/// The paths `before` held and `after` does not.
#[must_use]
pub fn removed(before: &Tree, after: &Tree) -> Vec<String> {
    before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .cloned()
        .collect()
}

/// `"generatedAt": "<generatedAt>"` in place of a `YYYY-MM-DDTHH:MM:SS.mmmZ` value.
fn mask_generated_at(path: &str, bytes: &[u8]) -> Vec<u8> {
    const KEY: &str = "\"generatedAt\": \"";
    let text = std::str::from_utf8(bytes).expect("circuit-info.json is UTF-8");
    let start = text
        .find(KEY)
        .unwrap_or_else(|| panic!("{path}: no generatedAt"))
        + KEY.len();
    let value = text.get(start..start + 24).unwrap_or_default();
    assert!(
        is_iso_millis(value) && text[start + 24..].starts_with('"'),
        "{path}: generatedAt {value:?} is not YYYY-MM-DDTHH:MM:SS.mmmZ"
    );
    format!("{}<generatedAt>{}", &text[..start], &text[start + 24..]).into_bytes()
}

fn is_iso_millis(value: &str) -> bool {
    let shape = b"dddd-dd-ddTdd:dd:dd.dddZ";
    value.len() == shape.len()
        && value.bytes().zip(shape).all(|(byte, &want)| match want {
            b'd' => byte.is_ascii_digit(),
            other => byte == other,
        })
}

fn respell(path: &str, to_disk: bool) -> String {
    path.split('/')
        .map(|segment| {
            RESPELLED
                .iter()
                .find_map(|&(disk, fixture)| {
                    let (from, to) = if to_disk {
                        (fixture, disk)
                    } else {
                        (disk, fixture)
                    };
                    (segment == from).then_some(to)
                })
                .unwrap_or(segment)
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// A fixture path as it lies on disk in a run.
#[must_use]
pub fn on_disk(path: &str) -> String {
    respell(path, true)
}

/// A path on disk as a fixture spells it.
#[must_use]
pub fn in_fixture(path: &str) -> String {
    respell(path, false)
}

fn relative_text(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("the walk stays under its root")
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn blessing() -> bool {
    std::env::var_os(BLESS).is_some_and(|value| value == "1")
}

/// A temporary root holding a copy of a case's inputs, and a separate directory for the
/// stub call log.
pub struct Workspace {
    root: TempDir,
    logs: TempDir,
}

impl Workspace {
    /// A fresh copy of `tests/fixtures/<case>`.
    #[must_use]
    pub fn new(case: &str) -> Self {
        let workspace = Self::empty();
        for (relative, entry) in snapshot(&fixtures().join(case)) {
            let first = relative.split('/').next().unwrap_or_default();
            if NOT_INPUTS.contains(&first) {
                continue;
            }
            if let Entry::File(bytes) = entry {
                workspace.write(&on_disk(&relative), bytes);
            }
        }
        workspace
    }

    #[must_use]
    pub fn empty() -> Self {
        Self {
            root: TempDir::new().expect("a temporary directory"),
            logs: TempDir::new().expect("a temporary directory"),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.root.path()
    }

    /// Writes `contents` at `relative`, creating its parents.
    pub fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.path().join(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs are created");
        std::fs::write(path, contents).expect("the file is written");
    }

    /// A symlink at `relative` whose text is `target`, creating its parents.
    pub fn link(&self, relative: &str, target: impl AsRef<Path>) {
        let path = self.path().join(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs are created");
        std::os::unix::fs::symlink(target, path).expect("the link is created");
    }

    /// A FIFO at `relative`, made by `mkfifo`.
    pub fn fifo(&self, relative: &str) {
        let path = self.path().join(relative);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs are created");
        let made = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "mkfifo {}", path.display());
    }

    /// The text of the file at `relative`.
    #[must_use]
    pub fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.path().join(relative))
            .unwrap_or_else(|error| panic!("{relative}: {error}"))
    }

    #[must_use]
    pub fn snapshot(&self) -> Tree {
        snapshot(self.path())
    }

    /// The stub call log.
    #[must_use]
    pub fn log(&self) -> PathBuf {
        self.logs.path().join("calls.log")
    }

    /// A run of the binary `bin` in the root.
    #[must_use]
    pub fn command(&self, bin: &str) -> Run<'_> {
        let path = format!("{}:/usr/bin:/bin", bin_dir().display());
        Run {
            workspace: self,
            bin: bin.to_owned(),
            args: Vec::new(),
            env: vec![
                ("PATH".to_owned(), OsString::from(path)),
                (
                    "COMPACT_BUILD_COMPACT_BIN".to_owned(),
                    bin_dir().join("compact").into_os_string(),
                ),
            ],
            removed: Vec::new(),
            cwd: self.path().to_owned(),
        }
    }
}

/// One run being set up.
pub struct Run<'w> {
    workspace: &'w Workspace,
    bin: String,
    args: Vec<OsString>,
    env: Vec<(String, OsString)>,
    removed: Vec<String>,
    cwd: PathBuf,
}

impl Run<'_> {
    #[must_use]
    pub fn args<S: AsRef<OsStr>>(mut self, args: &[S]) -> Self {
        self.args
            .extend(args.iter().map(|arg| arg.as_ref().to_owned()));
        self
    }

    /// Sets `name`, replacing the harness default.
    #[must_use]
    pub fn env(mut self, name: &str, value: impl AsRef<OsStr>) -> Self {
        self.env.retain(|(set, _)| set != name);
        self.removed.retain(|gone| gone != name);
        self.env.push((name.to_owned(), value.as_ref().to_owned()));
        self
    }

    /// Unsets `name`, the harness defaults included.
    #[must_use]
    pub fn env_remove(mut self, name: &str) -> Self {
        self.env.retain(|(set, _)| set != name);
        self.removed.push(name.to_owned());
        self
    }

    /// Runs in `relative` under the root instead of the root.
    #[must_use]
    pub fn cwd(mut self, relative: &str) -> Self {
        self.cwd = self.workspace.path().join(relative);
        self
    }

    /// Runs the binary with stderr on `stderr` and stdout discarded; returns the exit code
    /// and the call log. No timeout.
    #[must_use]
    pub fn run_with_stderr(self, stderr: std::process::Stdio) -> (Option<i32>, String) {
        let log = self.workspace.log();
        let _ = std::fs::remove_file(&log);
        let mut command = std::process::Command::new(assert_cmd::cargo::cargo_bin(&self.bin));
        command.current_dir(&self.cwd).args(&self.args);
        for name in SCRUBBED {
            command.env_remove(name);
        }
        command.env("STUB_LOG", &log);
        for (name, value) in &self.env {
            command.env(name, value);
        }
        for name in &self.removed {
            command.env_remove(name);
        }
        let status = command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(stderr)
            .status()
            .expect("the binary starts");
        let calls = std::fs::read(&log).unwrap_or_default();
        (status.code(), self.workspace.shown()(calls))
    }

    /// Runs the binary and reads the call log. Fails on a timeout and on any escape byte
    /// in the output.
    #[must_use]
    pub fn run(self) -> Outcome {
        let log = self.workspace.log();
        let _ = std::fs::remove_file(&log);
        let mut command = assert_cmd::Command::cargo_bin(&self.bin).expect("the binary is built");
        command.current_dir(&self.cwd).args(&self.args);
        for name in SCRUBBED {
            command.env_remove(name);
        }
        command.env("STUB_LOG", &log);
        for (name, value) in &self.env {
            command.env(name, value);
        }
        for name in &self.removed {
            command.env_remove(name);
        }
        command.timeout(TIMEOUT);
        let started = Instant::now();
        let output = command.output().expect("the binary starts");
        let Some(code) = output.status.code() else {
            panic!(
                "{} {:?}: no exit code after {:?} (timed out after {TIMEOUT:?}, or killed)",
                self.bin,
                self.args,
                started.elapsed()
            );
        };
        let calls = std::fs::read(&log).unwrap_or_default();
        let shown = self.workspace.shown();
        let outcome = Outcome {
            code,
            stdout: shown(output.stdout),
            stderr: shown(output.stderr),
            calls: shown(calls),
        };
        assert!(
            !outcome.stdout.contains('\u{1b}') && !outcome.stderr.contains('\u{1b}'),
            "non-TTY output holds an escape:\n{}",
            outcome.transcript()
        );
        outcome
    }
}

impl Workspace {
    /// Output text with the root and the stub directory replaced by placeholders.
    fn shown(&self) -> impl Fn(Vec<u8>) -> String {
        let canonical = self
            .path()
            .canonicalize()
            .expect("the root exists")
            .display()
            .to_string();
        let plain = self.path().display().to_string();
        let bin = bin_dir().display().to_string();
        move |bytes: Vec<u8>| {
            String::from_utf8_lossy(&bytes)
                .replace(&bin, BIN)
                .replace(&canonical, ROOT)
                .replace(&plain, ROOT)
        }
    }
}

/// What one run printed and called.
#[derive(Debug)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub calls: String,
}

impl Outcome {
    #[must_use]
    pub fn transcript(&self) -> String {
        format!(
            "exit: {}\n--- stdout\n{}--- stderr\n{}--- calls\n{}",
            self.code, self.stdout, self.stderr, self.calls
        )
    }

    /// The call log lines whose first field is `name`.
    #[must_use]
    pub fn calls_of(&self, name: &str) -> Vec<&str> {
        self.calls
            .lines()
            .filter(|line| *line == name || line.starts_with(&format!("{name} ")))
            .collect()
    }
}

/// Compares a transcript with `expected/<run>.txt` of `case`, or writes it when blessing.
pub fn assert_transcript(case: &str, run: &str, outcome: &Outcome) {
    let actual = outcome.transcript();
    let path = fixtures()
        .join(case)
        .join(EXPECTED)
        .join(format!("{run}.txt"));
    if blessing() {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs are created");
        std::fs::write(&path, actual).expect("the transcript is writable");
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{case}: {} is missing", path.display()));
    assert_eq!(actual, expected, "{case}/{run}: transcript");
}

/// Compares the files a run created or changed with `expected/<run>/` of `case`, or writes
/// them when blessing.
pub fn assert_files(case: &str, run: &str, produced: &BTreeMap<String, Vec<u8>>) {
    let directory = fixtures().join(case).join(EXPECTED).join(run);
    if blessing() {
        if directory.exists() {
            std::fs::remove_dir_all(&directory).expect("the old expectations are removed");
        }
        for (relative, bytes) in produced {
            let target = directory.join(in_fixture(relative));
            std::fs::create_dir_all(target.parent().expect("a parent")).expect("dirs");
            std::fs::write(target, bytes).expect("the expectation is writable");
        }
        return;
    }
    let expected: BTreeMap<String, Vec<u8>> = snapshot(&directory)
        .into_iter()
        .filter_map(|(path, entry)| match entry {
            Entry::File(bytes) => Some((on_disk(&path), bytes)),
            _ => None,
        })
        .collect();
    assert_eq!(
        produced.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>(),
        "{case}/{run}: files created or changed"
    );
    for (relative, bytes) in &expected {
        assert!(
            produced.get(relative) == Some(bytes),
            "{case}/{run}: {relative} differs from its expectation:\n{}",
            String::from_utf8_lossy(&produced[relative])
        );
    }
}
