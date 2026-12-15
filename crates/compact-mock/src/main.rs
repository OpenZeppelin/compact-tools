//! `compact-mock` command line entry point.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use compact_mock::build::{self, COMPACT_BIN_ENV};
use compact_mock::config::{self, Paths};
use compact_mock::error::{Error, OutputError};
use compact_mock::run::{self, EXIT_ERROR, Halt, Streams};

#[derive(Debug, Parser)]
#[command(
    name = "compact-mock",
    version,
    about = "Mock contract generator for Compact modules"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Write the mocks the [mock] table of compact.toml describes.
    Generate(Selection),
    /// Generate, then compile each mock with `compact compile`.
    Build(BuildArgs),
}

#[derive(Debug, clap::Args)]
struct Selection {
    /// Generated mock names to restrict the run to; all mocks when none is given.
    #[arg(value_name = "NAME")]
    names: Vec<String>,

    /// TOML file holding [mock], instead of the nearest compact.toml upward.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Only mocks of modules under this directory; stale removal stays inside it.
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,

    /// Only mocks whose module source or generated source matches this compact-compiler
    /// file glob (repeatable). Deletes nothing.
    #[arg(long, value_name = "GLOB")]
    only: Vec<String>,
}

#[derive(Debug, clap::Args)]
struct BuildArgs {
    /// `+<VERSION>` for the toolchain, then mock names.
    #[arg(value_name = "+VERSION | NAME")]
    positional: Vec<String>,

    /// TOML file holding [mock], instead of the nearest compact.toml upward.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Only mocks of modules under this directory; stale removal stays inside it.
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,

    /// Only mocks whose module source or generated source matches this compact-compiler
    /// file glob (repeatable). Deletes nothing.
    #[arg(long, value_name = "GLOB")]
    only: Vec<String>,

    /// Pass --skip-zk to compact compile. `SKIP_ZK=true` does the same.
    #[arg(long)]
    skip_zk: bool,

    /// The `compact` executable.
    #[arg(long, value_name = "PATH", env = COMPACT_BIN_ENV, default_value = "compact")]
    compact_bin: OsString,

    /// Arguments after `--`, passed to every `compact compile` before the paths.
    #[arg(last = true, value_name = "COMPILE_ARGS")]
    compile_args: Vec<String>,
}

impl From<Selection> for run::Selection {
    fn from(selection: Selection) -> Self {
        Self {
            names: selection.names,
            config: selection.config,
            dir: selection.dir,
            only: selection.only,
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = if error.use_stderr() { EXIT_ERROR } else { 0 };
            // A failed print leaves nothing better to do than exit.
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    let mut stdout = io::stdout();
    // Unbuffered, so these lines keep their order against the compiler's inherited stderr.
    let mut stderr = io::stderr();
    let cwd = match std::env::current_dir() {
        Ok(cwd) => config::normalize(&cwd),
        Err(source) => {
            let reported = run::report(
                &[&Error::from(OutputError::Read {
                    path: ".".to_owned(),
                    source,
                })],
                &mut stderr,
            );
            return exit(reported.and(Err(Halt::Exit(EXIT_ERROR))));
        }
    };
    let paths = Paths { cwd };
    let mut streams = Streams {
        out: &mut stdout,
        err: &mut stderr,
    };
    exit(match cli.command {
        Command::Generate(selection) => {
            run::generate(&selection.into(), &paths, &mut streams).map(|_| ())
        }
        Command::Build(args) => run_build(args, &paths, &mut streams),
    })
}

/// The exit code of a run. A failed stderr write panics, as `eprintln!` does.
fn exit(outcome: Result<(), Halt>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Halt::Exit(code)) => ExitCode::from(code),
        Err(Halt::Stderr(error)) => panic!("failed printing to stderr: {error}"),
    }
}

/// Splits `+<VERSION>` from the mock names, then builds.
fn run_build(args: BuildArgs, paths: &Paths, streams: &mut Streams<'_>) -> Result<(), Halt> {
    let mut version = None;
    let mut names = Vec::new();
    for value in args.positional {
        match value.strip_prefix('+') {
            Some(_) if version.is_some() => {
                eprintln!("compact-mock: build takes at most one +<VERSION>");
                return Err(Halt::Exit(EXIT_ERROR));
            }
            Some(text) => version = Some(text.to_owned()),
            None => names.push(value),
        }
    }
    let request = run::Build {
        selection: run::Selection {
            names,
            config: args.config,
            dir: args.dir,
            only: args.only,
        },
        version,
        skip_zk: args.skip_zk || build::skip_zk_from_env(),
        compact_bin: args.compact_bin,
        compile_args: args.compile_args,
    };
    run::build(&request, paths, streams)
}
