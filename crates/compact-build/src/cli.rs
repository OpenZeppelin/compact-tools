//! The two binaries, minus `main`: sequence, error messages and exit code.
//!
//! Every relative path resolves against `cwd`; only the bins read the process cwd. Every
//! error returns non-zero; nothing runs after the first error.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use crate::args::{
    self, ArgsError, BUILDER_USAGE, BuilderOptions, COMPILER_USAGE, CompilerOptions, Local,
};
use crate::builder::Builder;
use crate::compile::Compiler;
use crate::env::Env;
use crate::error::{BuilderError, CompileError, ToExitCode, chain};
use crate::mock::{MockError, PrepareError, TomlError, builder_excludes, prepare_compile};
use crate::ui::{Tone, Ui};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const INSTALL_HINT: &str = "[COMPILE] Install with: curl --proto '=https' --tlsv1.2 -LsSf https://github.com/midnightntwrk/compact/releases/latest/download/compact-installer.sh | sh";

const AVAILABLE_DIRECTORIES: &str = "\nAvailable directories:
  --dir access    # Compile access control contracts
  --dir archive   # Compile archive contracts
  --dir security  # Compile security contracts
  --dir token     # Compile token contracts
  --dir utils     # Compile utility contracts";

const TROUBLESHOOTING: &str = "\nTroubleshooting:
  • Check that Compact CLI is installed and in PATH
  • Verify the specified Compact version exists
  • Ensure you have proper permissions";

const PERSISTS: &str = "\nIf this error persists, please check:
  • Compact CLI is installed and in PATH
  • Source files exist and are readable
  • Specified Compact version exists
  • File system permissions are correct";

/// Why a `compact-compiler` run stopped.
#[derive(Debug)]
enum CompilerFailure {
    Args(ArgsError),
    Toml(TomlError),
    Mock(MockError),
    Compile(CompileError),
}

impl From<PrepareError> for CompilerFailure {
    fn from(error: PrepareError) -> Self {
        match error {
            PrepareError::Toml(error) => Self::Toml(error),
            PrepareError::Args(error) => Self::Args(error),
            PrepareError::Mock(error) => Self::Mock(error),
        }
    }
}

impl ToExitCode for CompilerFailure {
    fn exit_code(&self) -> u8 {
        match self {
            Self::Args(error) => error.exit_code(),
            Self::Toml(error) => error.exit_code(),
            Self::Mock(error) => error.exit_code(),
            Self::Compile(error) => error.exit_code(),
        }
    }
}

/// `compact-compiler` with `args` (the argv after the program name), returning its exit
/// code. `cwd` is the process cwd as the bin read it.
#[must_use]
pub fn compact_compiler(
    args: Vec<OsString>,
    env: &Env,
    cwd: io::Result<PathBuf>,
    ui: &mut Ui<'_>,
) -> u8 {
    let args = match args::to_strings(args) {
        Ok(args) => args,
        Err(error) => {
            let failure = CompilerFailure::Args(error);
            render_compiler(&failure, ui);
            return failure.exit_code();
        }
    };
    match args::scan_local(&args::strip_no_mocks(&args), false) {
        Some(Local::Help) => {
            let usage = COMPILER_USAGE.strip_prefix('\n').unwrap_or(COMPILER_USAGE);
            ui.print(usage.trim_end_matches('\n'), Tone::Plain);
            return 0;
        }
        Some(Local::Version) => {
            ui.print(&format!("compact-compiler {VERSION}"), Tone::Plain);
            return 0;
        }
        None => {}
    }
    ui.info("[COMPILE] Compact compiler started", Tone::Blue);
    match run_compiler(&args, env, cwd, ui) {
        Ok(()) => 0,
        Err(failure) => {
            render_compiler(&failure, ui);
            failure.exit_code()
        }
    }
}

/// `compact-builder` with `args` (the argv after the program name), returning its exit
/// code. Never builds mocks; applies the `[mock]` excludes anyway.
#[must_use]
pub fn compact_builder(
    args: Vec<OsString>,
    env: &Env,
    cwd: io::Result<PathBuf>,
    ui: &mut Ui<'_>,
) -> u8 {
    let args = match args::to_strings(args) {
        Ok(args) => args,
        Err(error) => return render_builder(&BuilderError::Args(error), ui),
    };
    match args::scan_local(&args, true) {
        Some(Local::Help) => {
            ui.print(BUILDER_USAGE.trim_end_matches('\n'), Tone::Plain);
            return 0;
        }
        Some(Local::Version) => {
            ui.print(&format!("compact-builder {VERSION}"), Tone::Plain);
            return 0;
        }
        None => {}
    }
    ui.info("[BUILD] Compact Builder started", Tone::Blue);
    match run_builder(&args, env, cwd, ui) {
        Ok(()) => 0,
        Err(error) => render_builder(&error, ui),
    }
}

fn run_builder(
    args: &[String],
    env: &Env,
    cwd: io::Result<PathBuf>,
    ui: &mut Ui<'_>,
) -> Result<(), BuilderError> {
    let cwd = cwd.map_err(|source| CompileError::Io {
        what: "cwd".to_owned(),
        source,
    })?;
    let mut options = BuilderOptions::parse(args, env.skip_zk)?;
    options.always_exclude = builder_excludes(&cwd)?;
    Builder::new(options, env.compact_bin.clone(), cwd).build(ui)
}

/// Prints the one failure line and returns the exit code.
fn render_builder(error: &BuilderError, ui: &mut Ui<'_>) -> u8 {
    ui.fail(
        &format!("[BUILD] Unexpected error: {}", chain(error)),
        Tone::Red,
    );
    error.exit_code()
}

fn run_compiler(
    args: &[String],
    env: &Env,
    cwd: io::Result<PathBuf>,
    ui: &mut Ui<'_>,
) -> Result<(), CompilerFailure> {
    let cwd = cwd.map_err(|source| {
        CompilerFailure::Compile(CompileError::Io {
            what: "cwd".to_owned(),
            source,
        })
    })?;
    let compiler_args = prepare_compile(args, &cwd, env, ui)?;
    let options =
        CompilerOptions::parse(&compiler_args, env.skip_zk).map_err(CompilerFailure::Args)?;
    Compiler::new(options, env.compact_bin.clone(), cwd)
        .compile(ui)
        .map_err(CompilerFailure::Compile)
}

fn render_compiler(failure: &CompilerFailure, ui: &mut Ui<'_>) {
    match failure {
        CompilerFailure::Args(error) => {
            ui.fail(&format!("[COMPILE] Error: {}", chain(error)), Tone::Red);
            ui.print(COMPILER_USAGE.trim_end_matches('\n'), Tone::Yellow);
        }
        CompilerFailure::Toml(error) => {
            ui.fail(&format!("[COMPILE] Error: {}", chain(error)), Tone::Red);
        }
        CompilerFailure::Mock(error) => {
            ui.fail(
                &format!("[COMPILE] Mock build failed ({})", chain(error)),
                Tone::Red,
            );
        }
        CompilerFailure::Compile(error) => match error {
            CompileError::CliNotFound => {
                ui.fail(&format!("[COMPILE] Error: {}", chain(error)), Tone::Red);
                ui.info(INSTALL_HINT, Tone::Blue);
            }
            CompileError::DirectoryNotFound { .. } => {
                ui.fail(&format!("[COMPILE] Error: {}", chain(error)), Tone::Red);
                ui.print(AVAILABLE_DIRECTORIES, Tone::Yellow);
            }
            CompileError::Compilation { file, .. } => {
                ui.fail(
                    &format!("[COMPILE] Compilation failed for file: {file}"),
                    Tone::Red,
                );
            }
            CompileError::VersionCall { .. } => {
                ui.fail(
                    &format!("[COMPILE] Environment validation failed: {}", chain(error)),
                    Tone::Red,
                );
                ui.print(TROUBLESHOOTING, Tone::Gray);
            }
            CompileError::CircuitInfo(_) | CompileError::Io { .. } => {
                ui.fail(
                    &format!("[COMPILE] Unexpected error: {}", chain(error)),
                    Tone::Red,
                );
                ui.print(PERSISTS, Tone::Gray);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::compact_compiler;
    use crate::env::Env;
    use crate::ui::Ui;
    use std::ffi::OsString;
    use std::io::{self, Write};

    /// A stream whose every write fails.
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }
    }

    fn run(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
        let args = args.iter().map(OsString::from).collect();
        let cwd = tempfile::tempdir().expect("a temporary directory");
        let mut ui = Ui::new(out, err, false, false);
        compact_compiler(args, &Env::default(), Ok(cwd.path().to_owned()), &mut ui)
    }

    fn captured(args: &[&str]) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).expect("UTF-8"),
            String::from_utf8(err).expect("UTF-8"),
        )
    }

    #[test]
    fn a_failing_output_stream_keeps_the_exit_code() {
        for (args, code) in [(&["--dir"][..], 2), (&["--help"][..], 0)] {
            assert_eq!(captured(args).0, code, "{args:?}");
            assert_eq!(run(args, &mut Closed, &mut Closed), code, "{args:?}");
        }
    }

    #[test]
    fn help_after_a_stripped_no_mocks_is_an_exclude_pattern() {
        let env = Env {
            compact_bin: OsString::from("/nonexistent/compact"),
            ..Env::default()
        };
        let args = ["--exclude", "--no-mocks", "-h"]
            .map(OsString::from)
            .to_vec();
        let cwd = tempfile::tempdir().expect("a temporary directory");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut ui = Ui::new(&mut out, &mut err, false, false);

        let code = compact_compiler(args, &env, Ok(cwd.path().to_owned()), &mut ui);

        assert_eq!(code, 2);
        assert!(
            String::from_utf8_lossy(&err).contains("'compact' CLI not found"),
            "{}",
            String::from_utf8_lossy(&err)
        );
    }

    #[test]
    fn help_prints_the_usage_without_its_leading_empty_line() {
        let (code, out, err) = captured(&["-h"]);

        assert_eq!(code, 0);
        assert!(
            out.starts_with("Usage: compact-compiler [options]\n"),
            "{out}"
        );
        assert!(out.ends_with("# Environment variables\n"), "{out}");
        assert_eq!(err, "");
    }

    #[test]
    fn a_usage_error_prints_the_whole_usage_after_the_banner() {
        let (code, out, err) = captured(&["--out"]);

        assert_eq!(code, 2);
        assert_eq!(
            err,
            "ℹ [COMPILE] Compact compiler started\n✖ [COMPILE] Error: --out flag requires a directory path\n"
        );
        assert_eq!(out, super::COMPILER_USAGE);
    }

    #[test]
    fn an_unreadable_cwd_is_an_unexpected_error() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut ui = Ui::new(&mut out, &mut err, false, false);

        let code = compact_compiler(
            Vec::new(),
            &Env::default(),
            Err(io::Error::other("gone")),
            &mut ui,
        );

        assert_eq!(code, 2);
        assert!(
            String::from_utf8_lossy(&err)
                .contains("✖ [COMPILE] Unexpected error: cannot read cwd: gone\n")
        );
    }
}
