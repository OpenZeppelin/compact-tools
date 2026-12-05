//! Runs spec files written against vitest's API (`describe`, `it`, `expect`, hooks) in
//! `compact-engine`, one runtime per file, with no Node process.
//!
//! The library reads nothing from the process: the environment, the CI flag, the worker
//! count, colour and the temp directory are [`RunOptions`] fields that only the binary
//! fills from the host.
//!
//! `config` reads the `[test]` table and `discover` lists the spec files. `schedule` runs
//! them on worker threads; `file` runs one file on its own JS thread and assembles its
//! report from what the `ops` received, and `mock` serves `vi.mock` facades through the
//! engine's module hook, which also keeps specs out of the runner's and the simulator's
//! internal modules. `result` holds the report types and `report` renders them. The test
//! API itself is JavaScript under `src/js/`.

#![forbid(unsafe_code)]
#![warn(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)]

pub mod cli;
mod config;
mod discover;
mod error;
mod file;
mod mock;
mod ops;
pub mod report;
mod result;
mod schedule;

use std::borrow::Cow;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub use error::Error;
pub use result::{
    ConsoleChunk, Counts, Failure, FileError, FileErrorKind, FileReport, FileStatus, RunReport,
    TestReport, TestStatus, UnhandledError, UnhandledKind,
};

/// vitest's default test timeout.
pub const DEFAULT_TEST_TIMEOUT_MS: u32 = 5_000;
/// vitest's default hook timeout.
pub const DEFAULT_HOOK_TIMEOUT_MS: u32 = 10_000;

/// Everything a run depends on. Nothing else is read from the process.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RunOptions {
    /// Absolute directory where config discovery starts and globs resolve.
    pub start: PathBuf,
    /// Absolute directory specs see as `process.cwd()`.
    pub cwd: PathBuf,
    /// The whole of each spec's `process.env`.
    pub env: Vec<(String, String)>,
    /// Whether a `.only` fails its test, as under a CI host.
    pub ci: bool,
    /// Files run at once.
    pub jobs: NonZeroUsize,
    /// Whether the default reporter colours its output.
    pub color: bool,
    /// Absolute directory where generated files go. It should be outside the project:
    /// one inside it is not refused.
    pub temp_dir: PathBuf,
    /// Keep files whose root-relative path contains one of these; all when empty.
    pub filters: Vec<String>,
    /// A JS regular expression over `ancestor > title`.
    pub test_name_pattern: Option<String>,
    /// Overrides the default test timeout.
    pub test_timeout: Option<u32>,
    /// Overrides the default hook timeout.
    pub hook_timeout: Option<u32>,
    /// More built-in modules for every file's runtime: specifier and source.
    pub builtins: Vec<(String, Cow<'static, str>)>,
    /// A module that resolves to a file under a directory is served by the built-in
    /// named by the prefix plus the file's `/`-separated path under it, or fails when
    /// there is none: nothing under the directory loads from disk except the specs. Each
    /// directory must exist; it is canonicalised once per run.
    #[doc(hidden)]
    pub redirects: Vec<(PathBuf, String)>,
    /// How long loading a spec may take before its file is stopped.
    #[doc(hidden)]
    pub collect_deadline: Duration,
}

impl RunOptions {
    /// Options for a run from `start`, with `cwd` as the specs' cwd and generated files
    /// under `temp_dir`: an empty environment, not CI, one job, no colour.
    #[must_use]
    pub fn new(
        start: impl Into<PathBuf>,
        cwd: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            start: start.into(),
            cwd: cwd.into(),
            env: Vec::new(),
            ci: false,
            jobs: NonZeroUsize::MIN,
            color: false,
            temp_dir: temp_dir.into(),
            filters: Vec::new(),
            test_name_pattern: None,
            test_timeout: None,
            hook_timeout: None,
            builtins: Vec::new(),
            redirects: Vec::new(),
            collect_deadline: Duration::from_mins(1),
        }
    }
}

/// Receives events while a run goes.
pub trait Listener {
    /// The test root is known and no file has run yet.
    fn started(&mut self, _root: &Path) {}
    /// A file finished. Files arrive in completion order.
    fn file_done(&mut self, _file: &FileReport) {}
    /// A symlink under the root was skipped, since symlinks are not followed. Called once
    /// per link, after [`started`](Self::started), with its root-relative `/`-separated
    /// path, in byte order. A link counts when, followed, it could hold a spec of the run:
    /// a link to a file that `include`, `exclude` and the filters would keep, or a link to
    /// a directory that `exclude` keeps and the filters reach (all of them with no filter).
    fn skipped_symlink(&mut self, _relative: &str) {}
    /// Specs get the built-in `@openzeppelin/compact-simulator` while a copy is installed
    /// in a `node_modules` at or above the test root, and `compact.toml` has no
    /// `[test] simulator` key. Called once per run, after [`started`](Self::started),
    /// with the installed package's directory and version (`unknown` when its
    /// `package.json` cannot be read), equal versions included: the built-in sources can
    /// be ahead of the release that shares their version.
    fn simulator_shadowed(&mut self, _installed: &Path, _version: &str) {}
}

/// A listener that ignores every event.
impl Listener for () {}

/// Reads the `[test]` table, discovers the spec files and runs each in its own runtime.
/// Unless `[test] simulator = "installed"`, every runtime gets the embedded
/// `@openzeppelin/compact-simulator` as built-in modules, so an installed copy is never
/// loaded. An entry of [`RunOptions::builtins`] with the same name replaces one of them.
///
/// # Errors
/// [`Error`] when the run cannot start: a relative or unreadable start directory, a
/// relative temp directory, a missing redirect directory, an invalid `compact.toml`, an
/// invalid glob, or a built-in simulator source that cannot be stripped. Nothing has run
/// then. A failing spec is a result in the report, never an error.
pub fn run(options: &RunOptions, listener: &mut dyn Listener) -> Result<RunReport, Error> {
    let start = SystemTime::now();
    let clock = Instant::now();
    // A relative temp dir resolves against the process cwd, usually the project.
    if !options.temp_dir.is_absolute() {
        return Err(Error::Relative {
            path: options.temp_dir.clone(),
        });
    }
    let redirects = options
        .redirects
        .iter()
        .map(|(dir, prefix)| Ok((redirect_dir(dir)?, prefix.clone())))
        .collect::<Result<Vec<_>, Error>>()?;
    let config = config::discover(&canonical_dir(&options.start)?)?;
    let discovered = discover::discover(
        &config.root,
        &config.include,
        &config.exclude,
        &options.filters,
    )?;
    // The simulator's built-ins go first, so a library user's entry of the same name wins.
    let mut builtins = Vec::new();
    if config.simulator != config::Simulator::Installed {
        let simulator = compact_simulate::builtins().map_err(Error::Simulator)?;
        builtins.extend(simulator.iter().map(|builtin| {
            let source: &'static str = &builtin.source;
            (builtin.specifier.clone(), Cow::Borrowed(source))
        }));
    }
    builtins.extend(options.builtins.iter().cloned());
    listener.started(&config.root);
    for link in &discovered.skipped_symlinks {
        listener.skipped_symlink(link);
    }
    if config.simulator == config::Simulator::Default
        && let Some((installed, version)) = installed_simulator(&config.root)
    {
        listener.simulator_shadowed(&installed, &version);
    }
    let files = discovered.files;
    // `[test.env]` goes on top: the engine keeps the last value given for a name.
    let mut env = options.env.clone();
    env.extend(config.env);
    let context = Arc::new(file::Context {
        root: config.root,
        cwd: options.cwd.clone(),
        env,
        ci: options.ci,
        test_timeout: options
            .test_timeout
            .or(config.test_timeout)
            .unwrap_or(DEFAULT_TEST_TIMEOUT_MS),
        hook_timeout: options
            .hook_timeout
            .or(config.hook_timeout)
            .unwrap_or(DEFAULT_HOOK_TIMEOUT_MS),
        name_pattern: options.test_name_pattern.clone(),
        builtins,
        redirects,
        collect_deadline: options.collect_deadline,
        temp_dir: options.temp_dir.clone(),
    });
    let mut reports = Vec::with_capacity(files.len());
    schedule::schedule(
        files,
        options.jobs,
        |spec| file::run_file(&context, spec),
        |report| {
            listener.file_done(&report);
            reports.push(report);
        },
    );
    reports.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(RunReport {
        files: reports,
        start,
        duration: clock.elapsed(),
        name_pattern: options.test_name_pattern.is_some(),
    })
}

/// The nearest installed `@openzeppelin/compact-simulator` at or above `root`, with its
/// version. Each ancestor's `node_modules` counts: a workspace hoists packages to its
/// root, above the test root.
fn installed_simulator(root: &Path) -> Option<(PathBuf, String)> {
    let dir = root
        .ancestors()
        .map(|dir| dir.join("node_modules").join(compact_simulate::SPECIFIER))
        .find(|dir| dir.is_dir())?;
    let version = std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|package| package.get("version")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned());
    Some((dir, version))
}

/// The real path of a redirect directory. A missing one fails the run: silently off, it
/// would let the sources load from disk.
fn redirect_dir(dir: &Path) -> Result<PathBuf, Error> {
    let redirect = |source| Error::Redirect {
        path: dir.to_owned(),
        source,
    };
    let real = std::fs::canonicalize(dir).map_err(redirect)?;
    if real.is_dir() {
        Ok(real)
    } else {
        Err(redirect(std::io::Error::from(
            std::io::ErrorKind::NotADirectory,
        )))
    }
}

/// The real path of `dir`, which must be absolute: resolving a relative one reads the
/// process cwd.
fn canonical_dir(dir: &Path) -> Result<PathBuf, Error> {
    if !dir.is_absolute() {
        return Err(Error::Relative {
            path: dir.to_owned(),
        });
    }
    let root = std::fs::canonicalize(dir).map_err(|source| Error::Root {
        path: dir.to_owned(),
        source,
    })?;
    if root.is_dir() {
        Ok(root)
    } else {
        Err(Error::Root {
            path: dir.to_owned(),
            source: std::io::Error::from(std::io::ErrorKind::NotADirectory),
        })
    }
}
