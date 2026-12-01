//! The argv grammar of `compact-compiler` and `compact-builder`.
//!
//! Only exact spellings are flags: `--dir=x` and `-d` are forwarded like any unknown
//! argument. A value flag takes the next arg unless it starts with `--`; a single `-` is a
//! value.

use std::ffi::OsString;

use compact_toolchain::command::SKIP_ZK_FLAG;
use thiserror::Error;

use crate::node_path;

/// Skips the mock build in `compact-compiler`. `compact-builder` forwards it.
pub const NO_MOCKS_FLAG: &str = "--no-mocks";

pub const CLEAN_DIST_FLAG: &str = "--clean-dist";

pub const COPY_FLAG: &str = "--copy";

const HIERARCHICAL_FLAG: &str = "--hierarchical";

/// `compact-compiler` usage: printed after a usage error, and without its first empty line
/// for `--help`.
pub const COMPILER_USAGE: &str = include_str!("usage/compiler.txt");

/// `compact-builder --help`.
pub const BUILDER_USAGE: &str = include_str!("usage/builder.txt");

pub const DEFAULT_SRC: &str = "src";

pub const DEFAULT_OUT: &str = "artifacts";

/// A compiler flag that takes a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueFlag {
    Dir,
    Src,
    Out,
    Exclude,
    Only,
}

impl ValueFlag {
    fn from_arg(arg: &str) -> Option<Self> {
        match arg {
            "--dir" => Some(Self::Dir),
            "--src" => Some(Self::Src),
            "--out" => Some(Self::Out),
            "--exclude" => Some(Self::Exclude),
            "--only" => Some(Self::Only),
            _ => None,
        }
    }

    #[must_use]
    pub const fn missing_value_message(self) -> &'static str {
        match self {
            Self::Dir => "--dir flag requires a directory name",
            Self::Src => "--src flag requires a directory path",
            Self::Out => "--out flag requires a directory path",
            Self::Exclude => "--exclude flag requires a pattern",
            Self::Only => "--only flag requires a pattern",
        }
    }
}

/// A flag the binaries answer themselves, without running anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    Help,
    Version,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ArgsError {
    #[error("{}", .0.missing_value_message())]
    MissingValue(ValueFlag),
    #[error("--copy flag requires a path")]
    CopyMissingValue,
    #[error("argument is not valid UTF-8: {lossy}")]
    NotUtf8 { lossy: String },
}

/// What one compile run is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompilerOptions {
    /// `--src` as typed.
    pub src: String,
    /// `--out` as typed.
    pub out: String,
    /// `--dir` as typed. An empty value counts as none.
    pub dir: Option<String>,
    pub hierarchical: bool,
    /// `None` when no `--exclude` was given. Only the API can pass `Some(vec![])`, which
    /// turns off the default copy excludes of `compact-builder`.
    pub exclude: Option<Vec<String>>,
    pub only: Vec<String>,
    /// The last `+<version>`. A bare `+` counts as none.
    pub version: Option<String>,
    /// Forwarded verbatim and in order: never joined, split, re-quoted or deduplicated.
    pub flags: Vec<String>,
}

impl Default for CompilerOptions {
    fn default() -> Self {
        Self {
            src: DEFAULT_SRC.to_owned(),
            out: DEFAULT_OUT.to_owned(),
            dir: None,
            hierarchical: false,
            exclude: None,
            only: Vec::new(),
            version: None,
            flags: Vec::new(),
        }
    }
}

impl CompilerOptions {
    /// `skip_zk` puts one `--skip-zk` before every forwarded flag.
    /// # Errors
    /// [`ArgsError::MissingValue`] for a value flag that is last or followed by `--…`.
    pub fn parse(args: &[String], skip_zk: bool) -> Result<Self, ArgsError> {
        let mut options = Self::default();
        if skip_zk {
            options.flags.push(SKIP_ZK_FLAG.to_owned());
        }
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            if let Some(flag) = ValueFlag::from_arg(arg) {
                let value = value_after(args, index).ok_or(ArgsError::MissingValue(flag))?;
                match flag {
                    ValueFlag::Dir => options.dir = Some(value.to_owned()),
                    ValueFlag::Src => value.clone_into(&mut options.src),
                    ValueFlag::Out => value.clone_into(&mut options.out),
                    ValueFlag::Exclude => options
                        .exclude
                        .get_or_insert_with(Vec::new)
                        .push(value.to_owned()),
                    ValueFlag::Only => options.only.push(value.to_owned()),
                }
                index += 2;
                continue;
            }
            if arg == HIERARCHICAL_FLAG {
                options.hierarchical = true;
            } else if let Some(version) = arg.strip_prefix('+') {
                options.version = Some(version.to_owned());
            } else {
                options.flags.push(arg.clone());
            }
            index += 1;
        }
        options.version = options.version.filter(|version| !version.is_empty());
        options.dir = options.dir.filter(|dir| !dir.is_empty());
        Ok(options)
    }

    /// The directory discovery walks: `--src` joined with `--dir`, or `--src` as typed.
    #[must_use]
    pub fn search_dir(&self) -> String {
        match &self.dir {
            Some(dir) => node_path::join(&[&self.src, dir]),
            None => self.src.clone(),
        }
    }
}

/// What one `compact-builder` run is asked to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuilderOptions {
    pub compiler: CompilerOptions,
    pub clean_dist: bool,
    /// `--copy` paths, in order.
    pub copy: Vec<String>,
    /// The `[mock]` excludes of the nearest `compact.toml`, set by the caller.
    pub always_exclude: Vec<String>,
}

impl BuilderOptions {
    /// Takes out `--clean-dist` and `--copy`, then parses the rest as compiler arguments.
    /// `--no-mocks` is not a builder flag and reaches `compact compile`; kept on purpose.
    /// # Errors
    /// [`ArgsError::CopyMissingValue`], or the compiler parser's error.
    pub fn parse(args: &[String], skip_zk: bool) -> Result<Self, ArgsError> {
        let mut clean_dist = false;
        let mut copy = Vec::new();
        let mut compiler_args = Vec::with_capacity(args.len());
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            if arg == CLEAN_DIST_FLAG {
                clean_dist = true;
            } else if arg == COPY_FLAG {
                let value = value_after(args, index).ok_or(ArgsError::CopyMissingValue)?;
                copy.push(value.to_owned());
                index += 1;
            } else {
                compiler_args.push(arg.clone());
            }
            index += 1;
        }
        Ok(Self {
            compiler: CompilerOptions::parse(&compiler_args, skip_zk)?,
            clean_dist,
            copy,
            always_exclude: Vec::new(),
        })
    }
}

/// Rejects the first non-UTF-8 argument before anything has run.
/// # Errors
/// [`ArgsError::NotUtf8`] naming that argument, lossily.
pub fn to_strings(args: Vec<OsString>) -> Result<Vec<String>, ArgsError> {
    args.into_iter()
        .map(|arg| {
            arg.into_string().map_err(|arg| ArgsError::NotUtf8 {
                lossy: arg.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

/// The first free `--help`, `-h` or `--version`. Shares the parser's tokenizer:
/// `--exclude -h` is a pattern, `--dir --help` and `--copy --version` are local. The
/// builder scan first takes out `--clean-dist` and `--copy`, as its parser does.
#[must_use]
pub fn scan_local(args: &[String], builder: bool) -> Option<Local> {
    let args = if builder {
        without_builder_flags(args)
    } else {
        args.to_vec()
    };
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        if ValueFlag::from_arg(arg).is_some() {
            index += if value_after(&args, index).is_some() {
                2
            } else {
                1
            };
            continue;
        }
        match arg {
            "--help" | "-h" => return Some(Local::Help),
            "--version" => return Some(Local::Version),
            _ => index += 1,
        }
    }
    None
}

/// `args` without `--clean-dist` and without `--copy` and its value, if it has one.
fn without_builder_flags(args: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(args.len());
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == COPY_FLAG && value_after(args, index).is_some() {
            index += 1;
        } else if arg != CLEAN_DIST_FLAG && arg != COPY_FLAG {
            kept.push(arg.clone());
        }
        index += 1;
    }
    kept
}

/// Removes every occurrence, value positions included, so `--exclude --no-mocks` then
/// lacks its value.
#[must_use]
pub fn strip_no_mocks(args: &[String]) -> Vec<String> {
    args.iter()
        .filter(|arg| *arg != NO_MOCKS_FLAG)
        .cloned()
        .collect()
}

/// The value of the flag at `index`: the next arg, unless it is absent or starts with `--`.
fn value_after(args: &[String], index: usize) -> Option<&str> {
    args.get(index + 1)
        .map(String::as_str)
        .filter(|value| !value.starts_with("--"))
}

#[cfg(test)]
mod tests {
    use super::{
        ArgsError, BuilderOptions, CompilerOptions, Local, ValueFlag, scan_local, strip_no_mocks,
        to_strings,
    };
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|&arg| arg.to_owned()).collect()
    }

    fn parse(args: &[&str]) -> Result<CompilerOptions, ArgsError> {
        CompilerOptions::parse(&strings(args), false)
    }

    fn parsed(args: &[&str]) -> CompilerOptions {
        parse(args).expect("the arguments parse")
    }

    #[test]
    fn no_arguments_give_the_defaults() {
        assert_eq!(parsed(&[]), CompilerOptions::default());
        assert_eq!(parsed(&[]).src, "src");
        assert_eq!(parsed(&[]).out, "artifacts");
    }

    #[test]
    fn the_compiler_grammar_matches_the_typescript_parser() {
        assert_eq!(parsed(&["--dir", "+1"]).dir.as_deref(), Some("+1"));
        assert_eq!(parsed(&["--exclude", "-x"]).exclude, Some(strings(&["-x"])));
        assert_eq!(
            parsed(&["--dir", "a", "--dir", "b"]).dir.as_deref(),
            Some("b")
        );
        assert_eq!(parsed(&["--src", "a", "--src", "b"]).src, "b");
        assert_eq!(parsed(&["--out", "a", "--out", "b"]).out, "b");
        assert_eq!(parsed(&["+0.1", "+"]).version, None);
        assert_eq!(parsed(&["+0.1", "+0.2"]).version.as_deref(), Some("0.2"));

        let dashed = parsed(&["--", "--dir", "x"]);
        assert_eq!(dashed.dir.as_deref(), Some("x"));
        assert_eq!(dashed.flags, strings(&["--"]));

        assert_eq!(parsed(&["--dir=x"]).flags, strings(&["--dir=x"]));
        assert_eq!(parsed(&["--dir=x"]).dir, None);
    }

    #[test]
    fn excludes_and_onlys_accumulate_in_order() {
        let options = parsed(&[
            "--exclude",
            "a",
            "--only",
            "x",
            "--exclude",
            "b",
            "--only",
            "y",
        ]);

        assert_eq!(options.exclude, Some(strings(&["a", "b"])));
        assert_eq!(options.only, strings(&["x", "y"]));
    }

    #[test]
    fn an_empty_exclude_value_is_kept() {
        assert_eq!(parsed(&["--exclude", ""]).exclude, Some(strings(&[""])));
    }

    #[test]
    fn an_empty_dir_counts_as_none() {
        let options = parsed(&["--dir", ""]);

        assert_eq!(options.dir, None);
        assert_eq!(options.search_dir(), "src");
    }

    #[test]
    fn hierarchical_takes_no_value() {
        let options = parsed(&["--hierarchical", "x"]);

        assert!(options.hierarchical);
        assert_eq!(options.flags, strings(&["x"]));
    }

    #[test]
    fn each_value_flag_without_its_value_names_itself() {
        let cases = [
            (
                "--dir",
                ValueFlag::Dir,
                "--dir flag requires a directory name",
            ),
            (
                "--src",
                ValueFlag::Src,
                "--src flag requires a directory path",
            ),
            (
                "--out",
                ValueFlag::Out,
                "--out flag requires a directory path",
            ),
            (
                "--exclude",
                ValueFlag::Exclude,
                "--exclude flag requires a pattern",
            ),
            ("--only", ValueFlag::Only, "--only flag requires a pattern"),
        ];
        for (flag, value_flag, message) in cases {
            for args in [vec![flag], vec![flag, "--skip-zk"]] {
                let error = parse(&args).expect_err("the value is missing");
                assert_eq!(error, ArgsError::MissingValue(value_flag), "{args:?}");
                assert_eq!(error.to_string(), message);
            }
        }
    }

    #[test]
    fn copy_without_its_value_has_its_own_message() {
        for args in [vec!["--copy"], vec!["--copy", "--clean-dist"]] {
            let error = BuilderOptions::parse(&strings(&args), false).expect_err("no path");
            assert_eq!(error, ArgsError::CopyMissingValue);
            assert_eq!(error.to_string(), "--copy flag requires a path");
        }
    }

    #[test]
    fn unconsumed_arguments_are_forwarded_verbatim_and_in_order() {
        let args = [
            "--dir=x",
            "-d",
            "",
            "a b",
            "$HOME",
            "*.compact",
            ";",
            "#c",
            "--skip-zk",
            "--skip-zk",
            "--help",
            "--version",
            "--copy",
            "--clean-dist",
        ];

        assert_eq!(parsed(&args).flags, strings(&args));
    }

    #[test]
    fn skip_zk_from_the_environment_comes_first() {
        let options =
            CompilerOptions::parse(&strings(&["--vscode", "--skip-zk"]), true).expect("parses");

        assert_eq!(
            options.flags,
            strings(&["--skip-zk", "--vscode", "--skip-zk"])
        );
    }

    #[test]
    fn search_dir_joins_src_and_dir_as_node_does() {
        let mut options = parsed(&["--src", "./src", "--dir", "access"]);
        assert_eq!(options.search_dir(), "src/access");
        options.dir = None;
        assert_eq!(options.search_dir(), "./src");
    }

    #[test]
    fn the_builder_takes_out_its_own_flags_and_forwards_no_mocks() {
        let options = BuilderOptions::parse(
            &strings(&[
                "--clean-dist",
                "--copy",
                "package.json",
                "--no-mocks",
                "--copy",
                "-x",
                "--hierarchical",
            ]),
            false,
        )
        .expect("parses");

        assert!(options.clean_dist);
        assert_eq!(options.copy, strings(&["package.json", "-x"]));
        assert!(options.compiler.hierarchical);
        assert_eq!(options.compiler.flags, strings(&["--no-mocks"]));
        assert!(options.always_exclude.is_empty());
    }

    #[test]
    fn the_builder_reports_a_missing_copy_before_a_compiler_error() {
        let error = BuilderOptions::parse(&strings(&["--dir", "--copy"]), false)
            .expect_err("both values are missing");

        assert_eq!(error, ArgsError::CopyMissingValue);
    }

    #[test]
    fn the_builder_parses_compiler_errors_after_its_own_flags() {
        let error = BuilderOptions::parse(&strings(&["--copy", "a", "--only"]), false)
            .expect_err("--only lacks its value");

        assert_eq!(error, ArgsError::MissingValue(ValueFlag::Only));
    }

    #[test]
    fn scan_local_skips_value_positions() {
        let scan = |args: &[&str], builder| scan_local(&strings(args), builder);

        assert_eq!(scan(&["--exclude", "-h"], false), None);
        assert_eq!(scan(&["--only", "--help"], false), Some(Local::Help));
        assert_eq!(scan(&["--dir", "--help"], false), Some(Local::Help));
        assert_eq!(scan(&["-h"], false), Some(Local::Help));
        assert_eq!(scan(&["--version", "--help"], false), Some(Local::Version));
        assert_eq!(scan(&["--src", "--version"], true), Some(Local::Version));
        assert_eq!(scan(&["--copy", "--version"], true), Some(Local::Version));
        assert_eq!(scan(&["--copy", "-h"], true), None);
        assert_eq!(scan(&["--copy", "-h"], false), Some(Local::Help));
        assert_eq!(scan(&["x", "--dir"], false), None);
    }

    #[test]
    fn the_builder_scan_skips_the_builder_flags_as_its_parser_does() {
        let scan = |args: &[&str]| scan_local(&strings(args), true);

        assert_eq!(scan(&["--exclude", "--clean-dist", "-h"]), None);
        assert_eq!(scan(&["--exclude", "--copy", "x", "-h"]), None);
        assert_eq!(scan(&["--clean-dist", "--help"]), Some(Local::Help));
    }

    #[test]
    fn help_beats_a_later_usage_error() {
        let args = strings(&["--help", "--dir"]);

        assert_eq!(scan_local(&args, false), Some(Local::Help));
        assert!(CompilerOptions::parse(&args, false).is_err());
    }

    #[test]
    fn no_mocks_is_removed_everywhere_value_positions_included() {
        let args = strings(&["--no-mocks", "a", "--exclude", "--no-mocks", "--no-mocks"]);
        let stripped = strip_no_mocks(&args);

        assert_eq!(stripped, strings(&["a", "--exclude"]));
        assert_eq!(
            CompilerOptions::parse(&stripped, false),
            Err(ArgsError::MissingValue(ValueFlag::Exclude))
        );
    }

    #[test]
    fn compiler_usage_matches_the_typescript_text() {
        // One entry per `console.log` of `showUsageHelp` in packages/cli/src/runCompiler.ts.
        let logs = [
            "\nUsage: compact-compiler [options]",
            "\nOptions:",
            "  --dir <directory> Compile specific subdirectory within src",
            "  --src <directory> Source directory (default: src)",
            "  --out <directory> Output directory (default: artifacts)",
            "  --hierarchical    Preserve source directory structure in artifacts output",
            "  --exclude <glob>  Skip .compact files matching the glob (repeatable)",
            "  --only <glob>     Compile only .compact files matching the glob (repeatable)",
            "  --skip-zk         Skip zero-knowledge proof generation",
            "  +<version>        Pin the Compact toolchain version",
            "  --no-mocks        Skip the compact-mock build that runs when compact.toml has a [mock] table",
            "                    The mock build also gets --only and the other compiler flags",
            "\nArtifact Output Structure:",
            "  Default (flattened): <out>/<ContractName>/",
            "  With --hierarchical: <out>/<subdir>/<ContractName>/",
            "\nExamples:",
            "  compact-compiler                           # Compile all files (flattened)",
            "  compact-compiler --hierarchical            # Compile with nested structure",
            "  compact-compiler --dir security             # Compile security directory",
            "  compact-compiler --dir access --skip-zk     # Compile access with flags",
            "  compact-compiler --src contracts --out build  # Custom directories",
            "  compact-compiler --dir crypto --only 'MockEcdsa.compact'  # Single file",
            "  SKIP_ZK=true compact-compiler --dir token   # Use environment variable",
            "  compact-compiler --skip-zk +<version>       # Pin toolchain version",
            "\nTurbo integration:",
            "  turbo compact                               # Full build",
            "  turbo compact:security -- --skip-zk         # Directory with flags",
            "  SKIP_ZK=true turbo compact                  # Environment variables",
        ];
        let printed = logs.join("\n") + "\n";

        assert_eq!(super::COMPILER_USAGE, printed);
    }

    #[test]
    fn a_non_utf8_argument_is_rejected_by_name() {
        let args = vec![OsString::from("ok"), OsString::from_vec(b"a\xffb".to_vec())];

        assert_eq!(
            to_strings(args),
            Err(ArgsError::NotUtf8 {
                lossy: "a\u{fffd}b".to_owned()
            })
        );
        assert_eq!(
            ArgsError::NotUtf8 {
                lossy: "x".to_owned()
            }
            .to_string(),
            "argument is not valid UTF-8: x"
        );
    }
}
