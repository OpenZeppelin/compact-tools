//! The `[mock]` table of the nearest `compact.toml`: the excludes it implies, and the
//! `compact-mock build` that `compact-compiler` runs before compiling.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use compact_mock::config::{self as mock_config, Paths};
use compact_mock::error::ConfigError;
use compact_mock::run::{self as mock_run, Halt, Streams};
use compact_toolchain::command::SKIP_ZK_FLAG;
use thiserror::Error;

use crate::args::{self, ArgsError, CompilerOptions, NO_MOCKS_FLAG};
use crate::env::Env;
use crate::error::{EXIT_ERROR, EXIT_FAILED, ToExitCode};
use crate::ui::{Tone, Ui};

/// Fragments are spliced into other sources and never compile alone.
pub const FRAGMENT_GLOB: &str = "*.fragment.compact";

/// The `test_dir` tail of a config without `[mock]`, or with a malformed one.
const DEFAULT_TEST_TAIL: &str = "test";

#[derive(Debug, Error)]
#[error("cannot parse {}: {reason}", path.display())]
pub struct TomlError {
    pub path: PathBuf,
    /// The read or TOML error, without trailing whitespace.
    pub reason: String,
}

/// Why the mock build failed. Exits 1 only when compact-mock exits 1, which is a failed
/// mock compile.
#[derive(Debug, Error)]
pub enum MockError {
    /// Only a spawned `COMPACT_MOCK_BINARY` fails this way.
    #[error("cannot run {command}: {reason}")]
    CannotRun { command: String, reason: io::Error },
    #[error("compact-mock exit {code}")]
    Exit { code: i32 },
    #[error("compact-mock killed by {signal}")]
    Killed { signal: String },
}

#[derive(Debug, Error)]
pub enum PrepareError {
    #[error(transparent)]
    Toml(#[from] TomlError),
    #[error(transparent)]
    Args(#[from] ArgsError),
    #[error(transparent)]
    Mock(#[from] MockError),
}

impl ToExitCode for TomlError {
    fn exit_code(&self) -> u8 {
        EXIT_ERROR
    }
}

impl ToExitCode for MockError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Exit { code } if *code == i32::from(mock_run::EXIT_COMPILE) => EXIT_FAILED,
            Self::Exit { .. } | Self::Killed { .. } | Self::CannotRun { .. } => EXIT_ERROR,
        }
    }
}

impl ToExitCode for PrepareError {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Toml(error) => error.exit_code(),
            Self::Args(error) => error.exit_code(),
            Self::Mock(error) => error.exit_code(),
        }
    }
}

/// The nearest `compact.toml` at or above `cwd`, and whether it has a `[mock]` table.
/// # Errors
/// [`TomlError`] when that file cannot be read or parsed.
pub fn nearest_config(cwd: &Path) -> Result<Option<(PathBuf, bool)>, TomlError> {
    let Some(path) = mock_config::discover(cwd) else {
        return Ok(None);
    };
    let paths = Paths {
        cwd: cwd.to_owned(),
    };
    match mock_config::has_mock_table(&path, &paths) {
        Ok(has_mock) => Ok(Some((path, has_mock))),
        Err(error) => {
            let reason = match &error {
                ConfigError::Read { source, .. } => source.to_string(),
                ConfigError::Parse { source, .. } => source.to_string(),
                // has_mock_table returns only the two above.
                other => other.to_string(),
            };
            Err(TomlError {
                path,
                reason: reason.trim_end().to_owned(),
            })
        }
    }
}

/// What compact-mock writes under `<module>/<tail>/artifacts`, and fragments.
#[must_use]
pub fn mock_excludes(test_tail: &[String]) -> Vec<String> {
    vec![
        format!("*/{}/artifacts/*", test_tail.join("/")),
        FRAGMENT_GLOB.to_owned(),
    ]
}

/// What `compact-builder` never compiles or ships: [`mock_excludes`] of the nearest
/// config, with the default `test` tail when it has no `[mock]` table.
/// # Errors
/// [`TomlError`].
pub fn builder_excludes(cwd: &Path) -> Result<Vec<String>, TomlError> {
    let tail = match nearest_config(cwd)? {
        Some((path, true)) => test_tail(&path),
        _ => vec![DEFAULT_TEST_TAIL.to_owned()],
    };
    Ok(mock_excludes(&tail))
}

/// Strips `--no-mocks`, runs the mock build when the nearest config has `[mock]`, and
/// returns the compiler arguments. Excludes are appended whenever `[mock]` exists; a
/// failed mock build ends the run before any compiler call. That includes an in-process
/// build that cannot write to stdout or stderr: exit 2.
///
/// The in-process build's own compiles run in the process cwd, so `cwd` must be it.
/// # Errors
/// [`PrepareError`].
pub fn prepare_compile(
    args: &[String],
    cwd: &Path,
    env: &Env,
    ui: &mut Ui<'_>,
) -> Result<Vec<String>, PrepareError> {
    let no_mocks = args.iter().any(|arg| arg == NO_MOCKS_FLAG);
    let args = args::strip_no_mocks(args);

    let Some((config, true)) = nearest_config(cwd)? else {
        return Ok(args);
    };
    let mut compiler_args = args.clone();
    for glob in mock_excludes(&test_tail(&config)) {
        compiler_args.push("--exclude".to_owned());
        compiler_args.push(glob);
    }
    if no_mocks {
        return Ok(compiler_args);
    }
    let options = CompilerOptions::parse(&args, env.skip_zk)?;
    // A missing directory is the compiler's to report.
    if !cwd.join(options.search_dir()).is_dir() {
        return Ok(compiler_args);
    }

    ui.info("[COMPILE] Building mocks (compact-mock)", Tone::Blue);
    if let Some(binary) = &env.mock_binary {
        spawn_mock(binary, &mock_build_argv(&options, &config), cwd, ui)?;
        return Ok(compiler_args);
    }
    // The spawned binary rejects an empty `--dir` with exit 2, before writing anything.
    if options.search_dir().is_empty() {
        return Err(MockError::Exit {
            code: i32::from(mock_run::EXIT_ERROR),
        }
        .into());
    }
    let request = mock_build_request(&options, &config, env);
    let paths = Paths {
        cwd: mock_config::normalize(cwd),
    };
    let (out, err) = ui.streams();
    match mock_run::build(&request, &paths, &mut Streams { out, err }) {
        Ok(()) => Ok(compiler_args),
        Err(Halt::Exit(code)) => Err(MockError::Exit {
            code: i32::from(code),
        }
        .into()),
        // The spawned binary panics here; its exit 101 maps to exit 2 as well.
        Err(Halt::Stderr(_)) => Err(MockError::Exit {
            code: i32::from(mock_run::EXIT_ERROR),
        }
        .into()),
    }
}

/// Argv for a spawned `COMPACT_MOCK_BINARY`. Never forwards `--exclude`, `--out` or
/// `--hierarchical`; `--skip-zk` at most once, `--` only when flags remain.
#[must_use]
pub fn mock_build_argv(options: &CompilerOptions, config: &Path) -> Vec<String> {
    let mut argv = vec!["build".to_owned()];
    if let Some(version) = &options.version {
        argv.push(format!("+{version}"));
    }
    if has_skip_zk(options) {
        argv.push(SKIP_ZK_FLAG.to_owned());
    }
    push_value(&mut argv, "--dir", options.search_dir());
    for glob in &options.only {
        push_value(&mut argv, "--only", glob.clone());
    }
    push_value(&mut argv, "--config", config.to_string_lossy().into_owned());
    let compile_args = compile_args(options);
    if !compile_args.is_empty() {
        argv.push("--".to_owned());
        argv.extend(compile_args);
    }
    argv
}

/// The [`mock_build_argv`] request, typed, for the in-process build. Its compiler is
/// `COMPACT_MOCK_COMPACT_BIN`, then `COMPACT_BUILD_COMPACT_BIN`, then `compact`.
#[must_use]
pub fn mock_build_request(options: &CompilerOptions, config: &Path, env: &Env) -> mock_run::Build {
    mock_run::Build {
        selection: mock_run::Selection {
            names: Vec::new(),
            config: Some(config.to_owned()),
            dir: Some(PathBuf::from(options.search_dir())),
            only: options.only.clone(),
        },
        version: options.version.clone(),
        skip_zk: has_skip_zk(options) || env.skip_zk,
        compact_bin: env
            .mock_compact_bin
            .clone()
            .unwrap_or_else(|| env.compact_bin.clone()),
        compile_args: compile_args(options),
    }
}

/// `flag value` as two arguments, or `flag=value` when the value starts with `-`, which
/// clap would read as a flag.
fn push_value(argv: &mut Vec<String>, flag: &str, value: String) {
    if value.starts_with('-') {
        argv.push(format!("{flag}={value}"));
    } else {
        argv.push(flag.to_owned());
        argv.push(value);
    }
}

fn has_skip_zk(options: &CompilerOptions) -> bool {
    options.flags.iter().any(|flag| flag == SKIP_ZK_FLAG)
}

fn compile_args(options: &CompilerOptions) -> Vec<String> {
    options
        .flags
        .iter()
        .filter(|flag| *flag != SKIP_ZK_FLAG)
        .cloned()
        .collect()
}

/// `[mock].test_dir` after `{dir}/`, or the default when it is malformed.
fn test_tail(config: &Path) -> Vec<String> {
    mock_config::mock_test_tail(config).unwrap_or_else(|| vec![DEFAULT_TEST_TAIL.to_owned()])
}

/// Runs `binary` with inherited stdio and env. A signal-killed child fails.
fn spawn_mock(
    binary: &OsString,
    argv: &[String],
    cwd: &Path,
    ui: &mut Ui<'_>,
) -> Result<(), MockError> {
    ui.flush();
    let status = Command::new(binary)
        .args(argv)
        .current_dir(cwd)
        .status()
        .map_err(|reason| MockError::CannotRun {
            command: binary.to_string_lossy().into_owned(),
            reason,
        })?;
    if status.success() {
        return Ok(());
    }
    Err(match (status.code(), status.signal()) {
        (Some(code), _) => MockError::Exit { code },
        (None, Some(signal)) => MockError::Killed {
            signal: signal_name(signal),
        },
        (None, None) => MockError::Killed {
            signal: "an unknown signal".to_owned(),
        },
    })
}

/// `SIG<NAME>` for the POSIX-portable signal numbers, else `signal <n>`.
fn signal_name(signal: i32) -> String {
    let name = match signal {
        1 => "HUP",
        2 => "INT",
        3 => "QUIT",
        4 => "ILL",
        5 => "TRAP",
        6 => "ABRT",
        8 => "FPE",
        9 => "KILL",
        11 => "SEGV",
        13 => "PIPE",
        14 => "ALRM",
        15 => "TERM",
        other => return format!("signal {other}"),
    };
    format!("SIG{name}")
}

#[cfg(test)]
mod tests {
    use super::{
        MockError, PrepareError, TomlError, builder_excludes, mock_build_argv, mock_build_request,
        mock_excludes, nearest_config, signal_name, spawn_mock,
    };
    use crate::args::{ArgsError, CompilerOptions, ValueFlag};
    use crate::env::Env;
    use crate::error::ToExitCode;
    use crate::ui::Ui;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    fn options(args: &[&str]) -> CompilerOptions {
        let args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
        CompilerOptions::parse(&args, false).expect("the arguments parse")
    }

    #[test]
    fn the_spawned_argv_and_the_in_process_request_agree() {
        let options = options(&[
            "--exclude",
            "x",
            "--out",
            "o",
            "--hierarchical",
            "--only",
            "A*",
            "--dir",
            "lib",
            "+0.1",
            "--skip-zk",
            "a b",
            "--skip-zk",
        ]);
        let config = Path::new("/w/compact.toml");

        assert_eq!(
            mock_build_argv(&options, config),
            [
                "build",
                "+0.1",
                "--skip-zk",
                "--dir",
                "src/lib",
                "--only",
                "A*",
                "--config",
                "/w/compact.toml",
                "--",
                "a b"
            ]
        );
        let request = mock_build_request(&options, config, &Env::default());
        assert!(request.selection.names.is_empty());
        assert_eq!(request.selection.config.as_deref(), Some(config));
        assert_eq!(request.selection.dir, Some(PathBuf::from("src/lib")));
        assert_eq!(request.selection.only, ["A*"]);
        assert_eq!(request.version.as_deref(), Some("0.1"));
        assert!(request.skip_zk);
        assert_eq!(request.compile_args, ["a b"]);
        assert_eq!(request.compact_bin, OsString::from("compact"));
    }

    #[test]
    fn a_dash_led_value_reaches_the_spawned_mock_in_one_argument() {
        let options = options(&["--src", "-s", "--only", "-x", "--only", "A*"]);

        assert_eq!(
            mock_build_argv(&options, Path::new("/c.toml")),
            [
                "build",
                "--dir=-s",
                "--only=-x",
                "--only",
                "A*",
                "--config",
                "/c.toml"
            ]
        );
    }

    #[test]
    fn no_remaining_flags_means_no_double_dash() {
        assert_eq!(
            mock_build_argv(&options(&[]), Path::new("/c.toml")),
            ["build", "--dir", "src", "--config", "/c.toml"]
        );
    }

    #[test]
    fn the_in_process_compiler_prefers_compact_mock_compact_bin() {
        let env = |mock: Option<&str>| Env {
            compact_bin: OsString::from("build-bin"),
            mock_compact_bin: mock.map(OsString::from),
            skip_zk: true,
            ..Env::default()
        };
        let request = |env: &Env| mock_build_request(&options(&[]), Path::new("/c"), env);

        assert_eq!(
            request(&env(Some("mock-bin"))).compact_bin,
            OsString::from("mock-bin")
        );
        assert_eq!(request(&env(Some(""))).compact_bin, OsString::new());
        assert_eq!(request(&env(None)).compact_bin, OsString::from("build-bin"));
        assert!(request(&env(None)).skip_zk);
    }

    #[test]
    fn mock_excludes_name_the_test_artifacts_and_fragments() {
        assert_eq!(
            mock_excludes(&["spec".to_owned(), "out".to_owned()]),
            ["*/spec/out/artifacts/*", "*.fragment.compact"]
        );
    }

    #[test]
    fn builder_excludes_follow_the_nearest_config() {
        let root = tempfile::tempdir().expect("a temporary directory");
        let nested = root.path().join("a/b");
        std::fs::create_dir_all(&nested).expect("dirs");
        let excludes = |cwd: &Path| builder_excludes(cwd).expect("the config reads");

        assert_eq!(excludes(&nested)[0], "*/test/artifacts/*");
        std::fs::write(
            root.path().join("compact.toml"),
            "[mock]\ntest_dir = \"{dir}/spec\"\n",
        )
        .expect("written");
        assert_eq!(excludes(&nested)[0], "*/spec/artifacts/*");
        std::fs::write(nested.join("compact.toml"), "[other]\n").expect("written");
        assert_eq!(excludes(&nested)[0], "*/test/artifacts/*");
        std::fs::write(nested.join("compact.toml"), "[mock]\ntest_dir = \"/abs\"\n")
            .expect("written");
        assert_eq!(excludes(&nested)[0], "*/test/artifacts/*");
    }

    #[test]
    fn an_unparseable_config_names_its_absolute_path() {
        let root = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(root.path().join("compact.toml"), "not [ toml").expect("written");

        let error = nearest_config(root.path()).expect_err("the config does not parse");

        assert_eq!(error.path, root.path().join("compact.toml"));
        assert!(
            error
                .to_string()
                .starts_with(&format!("cannot parse {}: ", error.path.display())),
            "{error}"
        );
    }

    #[test]
    fn mock_errors_exit_one_only_for_a_compile_failure() {
        let cases = [
            (MockError::Exit { code: 1 }, 1),
            (MockError::Exit { code: 2 }, 2),
            (MockError::Exit { code: 3 }, 2),
            (
                MockError::Killed {
                    signal: "SIGKILL".to_owned(),
                },
                2,
            ),
            (
                MockError::CannotRun {
                    command: "m".to_owned(),
                    reason: std::io::Error::other("gone"),
                },
                2,
            ),
        ];
        for (error, code) in cases {
            assert_eq!(error.exit_code(), code, "{error}");
            assert_eq!(PrepareError::Mock(error).exit_code(), code);
        }
        let toml = TomlError {
            path: PathBuf::from("/c"),
            reason: "bad".to_owned(),
        };
        assert_eq!(toml.exit_code(), 2);
        assert_eq!(PrepareError::Toml(toml).exit_code(), 2);
        assert_eq!(
            PrepareError::Args(ArgsError::MissingValue(ValueFlag::Dir)).exit_code(),
            2
        );
    }

    #[test]
    fn a_spawned_mock_runs_in_the_given_cwd_not_the_process_cwd() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().expect("a temporary directory");
        let mock = root.path().join("compact-mock");
        std::fs::write(&mock, "#!/bin/sh\npwd > \"$1\"\n").expect("the stub is written");
        std::fs::set_permissions(&mock, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let cwd = root.path().join("project");
        std::fs::create_dir(&cwd).expect("dirs");
        let seen = root.path().join("seen");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut ui = Ui::new(&mut out, &mut err, false, false);

        spawn_mock(
            &mock.as_os_str().to_owned(),
            &[seen.to_string_lossy().into_owned()],
            &cwd,
            &mut ui,
        )
        .expect("the stub runs");

        let shown = cwd.canonicalize().expect("the cwd exists");
        assert_eq!(
            std::fs::read_to_string(&seen).expect("the stub wrote its cwd"),
            format!("{}\n", shown.display())
        );
    }

    #[test]
    fn signals_are_named_like_node_names_them() {
        assert_eq!(signal_name(9), "SIGKILL");
        assert_eq!(signal_name(15), "SIGTERM");
        assert_eq!(signal_name(31), "signal 31");
    }
}
