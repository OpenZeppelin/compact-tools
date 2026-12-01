//! One `compact compile` per discovered file, each under a pty.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use compact_toolchain::circuit_info::{self, Circuit, CircuitInfo};
use compact_toolchain::command::compile_argv;
use compact_toolchain::pty;
use compact_toolchain::transcript;

use crate::args::CompilerOptions;
use crate::discover::{Source, discover};
use crate::display::clean_for_display;
use crate::error::{CompileCause, CompileError, chain};
use crate::node_path;
use crate::ui::{Tone, Ui};
use crate::validate::{EnvInfo, validate};

/// The compile both binaries run. The mock build is not part of it.
pub struct Compiler {
    options: CompilerOptions,
    binary: OsString,
    cwd: PathBuf,
}

impl Compiler {
    /// Every relative path in `options` resolves against `cwd`. So does a relative `binary`
    /// holding `/`, once, so the version calls and every compile run the same file.
    #[must_use]
    pub fn new(options: CompilerOptions, binary: OsString, cwd: PathBuf) -> Self {
        let binary = if binary.as_bytes().contains(&b'/') && Path::new(&binary).is_relative() {
            cwd.join(binary).into_os_string()
        } else {
            binary
        };
        Self {
            options,
            binary,
            cwd,
        }
    }

    #[must_use]
    pub fn options(&self) -> &CompilerOptions {
        &self.options
    }

    /// Runs the version calls and prints what they report.
    /// # Errors
    /// See [`validate`].
    pub fn validate_environment(&self, ui: &mut Ui<'_>) -> Result<EnvInfo, CompileError> {
        let info = validate(&self.binary, self.options.version.as_deref())?;
        if let Some(dir) = &self.options.dir {
            ui.info(&format!("[COMPILE] TARGET_DIR: {dir}"), Tone::Blue);
        }
        ui.info(
            &format!("[COMPILE] Compact developer tools: {}", info.dev_tools),
            Tone::Blue,
        );
        ui.info(
            &format!("[COMPILE] Compact toolchain: {}", info.toolchain),
            Tone::Blue,
        );
        if let Some(version) = &self.options.version {
            ui.info(
                &format!("[COMPILE] Using toolchain version: {version}"),
                Tone::Blue,
            );
        }
        Ok(info)
    }

    /// Validates, discovers, then compiles each file in order. Ok only when every compile
    /// exited 0; the first failure ends the run.
    ///
    /// Writes only `<artifact dir>/circuit-info.json`; the compiler child owns the rest of
    /// `out`.
    /// # Errors
    /// Every [`CompileError`] variant.
    pub fn compile(&self, ui: &mut Ui<'_>) -> Result<(), CompileError> {
        self.validate_environment(ui)?;

        let search_dir = self.options.search_dir();
        if self.options.dir.is_some() && !self.cwd.join(&search_dir).exists() {
            return Err(CompileError::DirectoryNotFound { search_dir });
        }
        let files = discover(
            &search_dir,
            &self.options.src,
            self.options.exclude.as_deref().unwrap_or_default(),
            &self.options.only,
            &self.cwd,
            ui,
        );
        let location = self
            .options
            .dir
            .as_ref()
            .map(|dir| format!("{dir}/"))
            .unwrap_or_default();
        if files.is_empty() {
            ui.warn(
                &format!("[COMPILE] No .compact files found in {location}."),
                Tone::Yellow,
            );
            return Ok(());
        }
        let within = if location.is_empty() {
            String::new()
        } else {
            format!(" in {location}")
        };
        ui.info(
            &format!(
                "[COMPILE] Found {} .compact file(s) to compile{within}",
                files.len()
            ),
            Tone::Blue,
        );
        for (index, source) in files.iter().enumerate() {
            let step = format!("[{}/{}]", index + 1, files.len());
            match source {
                Source::File(file) => self.compile_file(file, &step, ui)?,
                Source::NotUtf8(file) => {
                    ui.start(&format!("[COMPILE] {step} Compiling {file}"), Tone::Blue);
                    ui.fail(&format!("[COMPILE] {step} Failed {file}"), Tone::Red);
                    let cause = CompileCause::NotUtf8;
                    ui.block(&cause.to_string(), Tone::Red);
                    return Err(CompileError::Compilation {
                        file: file.clone(),
                        cause,
                    });
                }
            }
        }
        Ok(())
    }

    fn compile_file(&self, file: &str, step: &str, ui: &mut Ui<'_>) -> Result<(), CompileError> {
        ui.start(&format!("[COMPILE] {step} Compiling {file}"), Tone::Blue);
        let input = not_an_option(node_path::join(&[&self.options.src, file]));
        let out = not_an_option(artifact_dir(
            &self.options.out,
            file,
            self.options.hierarchical,
        ));
        let argv = compile_argv(
            self.options.version.as_deref(),
            &self.options.flags,
            OsStr::new(&input),
            OsStr::new(&out),
        );
        let finished = match pty::run(&self.binary, &argv, &self.cwd) {
            Ok(finished) => finished,
            Err(error) => {
                ui.fail(&format!("[COMPILE] {step} Failed {file}"), Tone::Red);
                ui.block(&chain(&error), Tone::Red);
                return Err(CompileError::Compilation {
                    file: file.to_owned(),
                    cause: CompileCause::CannotRun(error),
                });
            }
        };
        let circuits = transcript::parse(&transcript::clean(&finished.transcript));

        // Success is code 0 and no signal; the transcript never decides it.
        if finished.code == 0 && finished.signal.is_none() {
            ui.succeed(&format!("[COMPILE] {step} Compiled {file}"), Tone::Green);
            if !circuits.is_empty() {
                ui.block(&summary(&circuits), Tone::Cyan);
                let info = CircuitInfo {
                    generated_at: circuit_info::timestamp(SystemTime::now()),
                    source: file.replace('\\', "/"),
                    circuits,
                };
                circuit_info::write(&self.cwd.join(&out), &info)?;
            }
            return Ok(());
        }

        ui.fail(&format!("[COMPILE] {step} Failed {file}"), Tone::Red);
        if !circuits.is_empty() {
            ui.block(&summary(&circuits), Tone::Cyan);
        }
        let details = clean_for_display(&finished.transcript);
        if !details.is_empty() {
            ui.block(&details, Tone::Red);
        }
        Err(CompileError::Compilation {
            file: file.to_owned(),
            cause: CompileCause::Exited {
                code: finished.signal.is_none().then_some(finished.code),
            },
        })
    }
}

/// The directory `compact compile` writes `file` into. Lexical Node `path.join` with no
/// canonicalisation, so a `..` in the file keeps the artifact outside `out`. A file at the
/// root of `--src` stays flat under `--hierarchical`.
#[must_use]
pub fn artifact_dir(out: &str, file: &str, hierarchical: bool) -> String {
    let dir = node_path::dirname(file);
    let stem = node_path::stem(file);
    if hierarchical && dir != "." {
        node_path::join(&[out, dir, stem])
    } else {
        node_path::join(&[out, stem])
    }
}

/// `path` with `./` in front when it starts with `-`, so `compact` reads it as a path.
fn not_an_option(path: String) -> String {
    if path.starts_with('-') {
        format!("./{path}")
    } else {
        path
    }
}

fn summary(circuits: &[Circuit]) -> String {
    circuits
        .iter()
        .map(|circuit| {
            format!(
                "  \"{}\" (k={}, rows={})",
                circuit.name, circuit.k, circuit.rows
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{Compiler, artifact_dir};
    use crate::args::CompilerOptions;
    use crate::ui::Ui;
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn artifact_dir_matches_node_for_absolute_and_dotdot_inputs() {
        let cases = [
            ("artifacts", "A.compact", false, "artifacts/A"),
            ("artifacts", "a/b/A.compact", false, "artifacts/A"),
            ("artifacts", "a/b/A.compact", true, "artifacts/a/b/A"),
            ("artifacts", "A.compact", true, "artifacts/A"),
            ("artifacts", "X.mock.compact", false, "artifacts/X.mock"),
            ("dist/artifacts", "t/T.compact", true, "dist/artifacts/t/T"),
            ("/abs/out", "a/A.compact", true, "/abs/out/a/A"),
            ("out", "../x/A.compact", true, "x/A"),
            ("./out/", "A.compact", false, "out/A"),
        ];
        for (out, file, hierarchical, expected) in cases {
            assert_eq!(
                artifact_dir(out, file, hierarchical),
                expected,
                "{out} {file} {hierarchical}"
            );
        }
    }

    #[test]
    fn compile_writes_under_the_given_cwd_not_the_process_cwd() {
        let root = tempfile::tempdir().expect("a temporary directory");
        std::fs::create_dir_all(root.path().join("src")).expect("dirs");
        std::fs::write(root.path().join("src/Alpha.compact"), "").expect("a source");
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bin/compact");
        let compiler = Compiler::new(
            CompilerOptions::default(),
            OsString::from(stub),
            root.path().to_owned(),
        );
        let (mut out, mut err) = (Vec::new(), Vec::new());

        let result = compiler.compile(&mut Ui::new(&mut out, &mut err, false, false));

        assert!(result.is_ok(), "{}", String::from_utf8_lossy(&err));
        assert!(
            root.path()
                .join("artifacts/Alpha/circuit-info.json")
                .is_file()
        );
        assert!(
            !Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("artifacts")
                .exists()
        );
    }
}
