// This file is part of compact-lsp.
// Copyright (C) 2025 Midnight Foundation
// SPDX-License-Identifier: Apache-2.0
// Modified by OpenZeppelin, 2026.

//! Diagnostic engine that wraps the compactc compiler.
//!
//! # How it works
//!
//! 1. We receive a file path from the LSP server
//! 2. We invoke `compactc.bin --vscode <file> <temp_dir>`
//! 3. We parse stderr for error messages in the format:
//!    `Exception: <filename> line <line> char <col>: <message>`
//! 4. We convert these to LSP Diagnostic objects

// LSP types for diagnostics
// We use ls-types (aliased as lsp-types in Cargo.toml), which is compatible with tower-lsp-server
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::version::LanguageVersion;

/// The Compact devtools artifact directory: `$COMPACT_DIRECTORY` or `~/.compact`.
pub(crate) fn compact_directory() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("COMPACT_DIRECTORY")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    std::env::var("HOME")
        .ok()
        .map(|home| Path::new(&home).join(".compact"))
}

/// Resolve a Compact devtools `bin/<name>` entry to a runnable binary.
///
/// `<dir>/bin/<name>` is typically a symlink into a versioned toolchain
/// directory. For `compactc`, that target is a *wrapper script* that execs
/// `compactc.bin` relative to its own real directory; invoking the wrapper
/// through the `bin/` symlink makes `$0` point at `bin/`, so it looks for a
/// nonexistent `bin/compactc.bin`. Resolve the symlink and prefer `<real_name>`
/// next to the target. When `<real_name>` is absent, use the resolved target
/// itself (e.g. `format-compact` is symlinked straight to the real binary).
pub(crate) fn resolve_devtools_binary(dir: &Path, name: &str, real_name: &str) -> Option<String> {
    let link = dir.join("bin").join(name);
    if !link.exists() {
        return None;
    }

    let resolved = std::fs::canonicalize(&link).ok()?;
    let real = resolved.with_file_name(real_name);
    let chosen = if real.exists() { real } else { resolved };
    Some(chosen.to_string_lossy().into_owned())
}

/// The active compiler from the Compact devtools toolchain.
fn devtools_compiler() -> Option<String> {
    resolve_devtools_binary(&compact_directory()?, "compactc", "compactc.bin")
}

/// The diagnostic engine that wraps the compactc compiler.
///
/// This is the main interface between the LSP and the compiler.
pub struct DiagnosticEngine {
    /// Path to the compactc.bin compiler
    compiler_path: Option<String>,
    /// Extra flags required to enable newer language features on this toolchain.
    feature_flags: Vec<String>,
    /// How long one diagnostics compile may run before it is killed.
    compile_timeout: Duration,
}

/// Well above the tens of seconds a large contract takes with `--skip-zk`.
const COMPILE_TIMEOUT: Duration = Duration::from_secs(120);

impl DiagnosticEngine {
    /// Create a new diagnostic engine, auto-detecting the compiler location.
    pub fn new() -> Self {
        let compiler_path = Self::find_compiler();
        let feature_flags = Self::detect_feature_flags(&compiler_path);
        Self {
            compiler_path,
            feature_flags,
            compile_timeout: COMPILE_TIMEOUT,
        }
    }

    /// Run `compiler --vscode --skip-zk <source> <out_dir>`. The child is
    /// killed when this future is dropped or the compile timeout passes;
    /// either failure is logged and returns `None`.
    async fn run_compiler(
        &self,
        compiler_path: &str,
        source: &Path,
        out_dir: &Path,
    ) -> Option<std::process::Output> {
        let output = tokio::process::Command::new(compiler_path)
            .arg("--vscode")
            .arg("--skip-zk")
            .args(&self.feature_flags)
            .arg(source)
            .arg(out_dir)
            .kill_on_drop(true)
            .output();
        match tokio::time::timeout(self.compile_timeout, output).await {
            Ok(Ok(output)) => Some(output),
            Ok(Err(e)) => {
                tracing::error!("Failed to run compiler: {}", e);
                None
            }
            Err(_) => {
                tracing::warn!(
                    "Compiler killed after {}s on {}; no compiler diagnostics",
                    self.compile_timeout.as_secs(),
                    source.display()
                );
                None
            }
        }
    }

    /// Extra compiler flags to pass for the detected toolchain (e.g.
    /// `--feature-zkir-v3` on toolchains that make the ZKIR-v3 backend opt-in).
    pub fn feature_flags(&self) -> &[String] {
        &self.feature_flags
    }

    /// Detect feature flags the compiler advertises.
    ///
    /// Passes `--feature-zkir-v3` iff the compiler's `--help` lists it.
    fn detect_feature_flags(compiler_path: &Option<String>) -> Vec<String> {
        let Some(path) = compiler_path else {
            return Vec::new();
        };
        let Ok(output) = std::process::Command::new(path).arg("--help").output() else {
            return Vec::new();
        };
        let help = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if help.contains("--feature-zkir-v3") {
            tracing::info!("Compiler advertises --feature-zkir-v3; enabling it");
            vec!["--feature-zkir-v3".to_string()]
        } else {
            Vec::new()
        }
    }

    /// Try to find the compactc compiler in common locations.
    ///
    /// Search order:
    /// 1. `COMPACT_COMPILER` environment variable
    /// 2. Compact devtools active toolchain: `$COMPACT_DIRECTORY/bin/compactc`
    ///    (default `~/.compact/bin/compactc`) — `compact update <ver>` repoints this
    ///    symlink, so this tracks whichever toolchain the user activated.
    /// 3. `~/compactc/compactc.bin`
    /// 4. `compactc.bin` on `PATH`
    fn find_compiler() -> Option<String> {
        // 1. Check environment variable
        if let Ok(path) = std::env::var("COMPACT_COMPILER")
            && !path.is_empty()
            && std::path::Path::new(&path).exists()
        {
            tracing::info!("Found compiler via COMPACT_COMPILER env: {}", path);
            return Some(path);
        }

        // 2. Compact devtools active toolchain.
        if let Some(path) = devtools_compiler() {
            tracing::info!("Found compiler via Compact devtools: {}", path);
            return Some(path);
        }

        // 3. Check ~/compactc/compactc.bin
        if let Ok(home) = std::env::var("HOME") {
            let path = std::path::Path::new(&home)
                .join("compactc")
                .join("compactc.bin");
            if path.exists() {
                let path_str = path.to_string_lossy().to_string();
                tracing::info!("Found compiler at: {}", path_str);
                return Some(path_str);
            }
        }

        // 4. Check PATH
        for name in ["compactc.bin", "compactc"] {
            if let Ok(output) = std::process::Command::new("which").arg(name).output()
                && output.status.success()
            {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    tracing::info!("Found compiler in PATH: {}", path);
                    return Some(path);
                }
            }
        }

        tracing::warn!("Could not find compactc compiler");
        None
    }

    /// Check if the compiler was found.
    pub fn is_available(&self) -> bool {
        self.compiler_path.is_some()
    }

    /// The detected compiler binary.
    pub fn compiler_path(&self) -> Option<&str> {
        self.compiler_path.as_deref()
    }

    /// Run a single compiler flag and return its trimmed stdout, when it succeeds.
    fn run_flag(&self, flag: &str) -> Option<String> {
        let path = self.compiler_path.as_ref()?;
        std::process::Command::new(path)
            .arg(flag)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Detect the compiler and language versions by invoking the compiler.
    /// Returns `(compiler_version, language_version)` when available.
    pub fn version_info(&self) -> Option<(String, String)> {
        let compiler = self.run_flag("--version")?;
        let language = self.run_flag("--language-version").unwrap_or_default();
        Some((compiler, language))
    }

    /// The parsed language version the detected compiler targets (`0.23.0` for
    /// toolchain 0.31.1). `None` when no compiler is available or it cannot be parsed.
    pub fn language_version(&self) -> Option<LanguageVersion> {
        LanguageVersion::parse(&self.run_flag("--language-version")?)
    }

    /// The raw `--ledger-version` output: `ledger-8.0.2` on toolchain 0.31.1,
    /// but a ZKIR version such as `zkir-3.2.1` on 0.36.x.
    pub fn ledger_version(&self) -> Option<String> {
        self.run_flag("--ledger-version")
    }

    /// The Compact runtime version the detected compiler targets.
    pub fn runtime_version(&self) -> Option<String> {
        self.run_flag("--runtime-version")
    }

    /// One-line description of the detected toolchain, such as
    /// `Compact compiler 0.36.1 (language 0.28.0, zkir 3.2.1, runtime 0.21.0)`.
    pub fn version_summary(&self) -> String {
        let Some((compiler, language)) = self.version_info() else {
            return "Compact compiler version unavailable".to_string();
        };
        if language.is_empty() {
            return format!("Compact compiler {compiler}");
        }
        match (self.ledger_version(), self.runtime_version()) {
            (Some(target), Some(runtime)) => format!(
                "Compact compiler {compiler} (language {language}, {}, runtime {runtime})",
                target_label(&target)
            ),
            _ => format!("Compact compiler {compiler} (language {language})"),
        }
    }

    /// Run diagnostics on the file at `file_path` and return LSP Diagnostic objects.
    ///
    /// # How it works
    ///
    /// 1. Create temp directory for compiler output
    /// 2. Run: `compactc.bin --vscode <file> <temp_dir>`
    /// 3. Parse stderr for error messages
    /// 4. Return LSP Diagnostic objects
    ///
    /// `content` is the file's text; it places errors from included files.
    pub async fn diagnose(&self, file_path: &Path, content: &str) -> Vec<Diagnostic> {
        // Check if compiler is available
        let compiler_path = match &self.compiler_path {
            Some(path) => path,
            None => {
                tracing::warn!("Compiler not available, skipping diagnostics");
                return Vec::new();
            }
        };

        // Check if file exists
        if !file_path.exists() {
            tracing::warn!("File does not exist: {}", file_path.display());
            return Vec::new();
        }

        // Create temp directory for compiler output
        let temp_dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => {
                tracing::error!("Failed to create temp directory: {}", e);
                return Vec::new();
            }
        };

        tracing::debug!(
            "Running compiler: {} --vscode {} {}",
            compiler_path,
            file_path.display(),
            temp_dir.path().display()
        );

        let Some(output) = self
            .run_compiler(compiler_path, file_path, temp_dir.path())
            .await
        else {
            return Vec::new();
        };

        // Parse stderr for errors
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);

        tracing::debug!("Compiler exit code: {:?}", output.status.code());
        if !stderr.is_empty() {
            tracing::debug!("Compiler stderr: {}", stderr);
        }
        if !stdout.is_empty() {
            tracing::trace!("Compiler stdout: {}", stdout);
        }

        let diagnostics = compiler_diagnostics(
            stderr.lines().chain(stdout.lines()),
            &compiled_name(file_path),
            content,
        );

        tracing::info!(
            "Diagnostics for {}: {} error(s)",
            file_path.display(),
            diagnostics.len()
        );

        diagnostics
    }

    /// Run diagnostics on in-memory content (without requiring file save).
    ///
    /// This writes the content to a temporary file and runs the compiler on it.
    /// Useful for live diagnostics while typing.
    ///
    /// # Arguments
    ///
    /// * `original_path` - The document's path, whose directory resolves imports
    /// * `content` - The current in-memory content to diagnose
    pub async fn diagnose_content(&self, original_path: &Path, content: &str) -> Vec<Diagnostic> {
        // Check if compiler is available
        let compiler_path = match &self.compiler_path {
            Some(path) => path,
            None => {
                tracing::trace!("Compiler not available, skipping live diagnostics");
                return Vec::new();
            }
        };

        // Get the directory of the original file for proper import resolution
        let original_dir = match original_path.parent() {
            Some(dir) => dir,
            None => {
                tracing::warn!(
                    "Could not get parent directory: {}",
                    original_path.display()
                );
                return Vec::new();
            }
        };

        // Write the content to a uniquely named temp file in the same
        // directory as the original file, so imports resolve correctly.
        // `tempfile` guarantees a fresh name per call, which keeps concurrent
        // diagnostics for two documents in one directory from colliding.
        let temp_file = match tempfile::Builder::new()
            .prefix(".compact-lsp-temp-")
            .suffix(".compact")
            .tempfile_in(original_dir)
        {
            Ok(file) => file,
            Err(e) => {
                tracing::error!("Failed to create temp file: {}", e);
                return Vec::new();
            }
        };
        let temp_file_path = temp_file.path().to_path_buf();

        if let Err(e) = std::fs::write(&temp_file_path, content) {
            tracing::error!("Failed to write temp file: {}", e);
            return Vec::new();
        }

        // Create temp directory for compiler output
        let temp_output_dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => {
                tracing::error!("Failed to create temp directory: {}", e);
                return Vec::new();
            }
        };

        tracing::trace!(
            "Running live diagnostics: {} --vscode {} {}",
            compiler_path,
            temp_file_path.display(),
            temp_output_dir.path().display()
        );

        let Some(output) = self
            .run_compiler(compiler_path, &temp_file_path, temp_output_dir.path())
            .await
        else {
            return Vec::new();
        };
        // `temp_file` is dropped here, removing the temp input.
        drop(temp_file);

        // Parse stderr and stdout for errors
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);

        let diagnostics = compiler_diagnostics(
            stderr.lines().chain(stdout.lines()),
            &compiled_name(&temp_file_path),
            content,
        );

        tracing::trace!(
            "Live diagnostics for {}: {} error(s)",
            original_path.display(),
            diagnostics.len()
        );

        diagnostics
    }
}

impl Default for DiagnosticEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Label a `--ledger-version` value by what it names: `ledger-8.0.2` becomes
/// `ledger 8.0.2` and `zkir-3.2.1` becomes `zkir 3.2.1`. Other values pass
/// through unchanged.
fn target_label(raw: &str) -> String {
    for kind in ["ledger", "zkir"] {
        if let Some(version) = raw
            .strip_prefix(kind)
            .and_then(|rest| rest.strip_prefix('-'))
        {
            return format!("{kind} {version}");
        }
    }
    raw.to_string()
}

/// Diagnostics from compiler output lines for the source file named `compiled`.
///
/// The compiler names only the basename of the file an error is in. An error
/// in another file goes on the line of `content` that includes or imports it
/// (the first line when none does), with its own location in the message.
fn compiler_diagnostics<'a>(
    lines: impl Iterator<Item = &'a str>,
    compiled: &str,
    content: &str,
) -> Vec<Diagnostic> {
    lines
        .filter_map(parse_error_line)
        .map(|(file, mut diagnostic)| {
            if file != compiled {
                let at = diagnostic.range.start;
                diagnostic.message = format!(
                    "{file} line {} char {}: {}",
                    at.line + 1,
                    at.character + 1,
                    diagnostic.message
                );
                let line = importing_line(content, &file).unwrap_or(0);
                let width = content
                    .lines()
                    .nth(line as usize)
                    .map_or(0, |text| text.encode_utf16().count());
                diagnostic.range = Range {
                    start: Position { line, character: 0 },
                    end: Position {
                        line,
                        character: u32::try_from(width).unwrap_or(u32::MAX),
                    },
                };
            }
            diagnostic
        })
        .collect()
}

/// The 0-based line of the first `include` or `import` in `content` whose
/// path names `file` (a basename such as `Lib.compact`).
fn importing_line(content: &str, file: &str) -> Option<u32> {
    let stem = file.strip_suffix(".compact").unwrap_or(file);
    let index = content.lines().position(|text| {
        let text = text.trim_start();
        (text.starts_with("include") || text.starts_with("import"))
            && text.split('"').nth(1).is_some_and(|path| {
                let name = path.rsplit('/').next().unwrap_or(path);
                name.strip_suffix(".compact").unwrap_or(name) == stem
            })
    })?;
    u32::try_from(index).ok()
}

/// The basename a compiler error line names for `path`.
fn compiled_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Parse a single error line from compactc output into the reported file name
/// and its diagnostic.
///
/// Format: `Exception: <filename> line <line> char <col>: <message>`
///
/// Returns None if the line doesn't match the expected format.
fn parse_error_line(line: &str) -> Option<(String, Diagnostic)> {
    // Regex pattern for compiler errors
    let re =
        regex::Regex::new(r"^Exception:\s*(.+?)\s+line\s+(\d+)\s+char\s+(\d+):\s*(.+)$").ok()?;

    let Some(caps) = re.captures(line) else {
        if line.starts_with("Exception:") {
            tracing::warn!("Unrecognized compiler error line: {}", line);
        }
        return None;
    };

    let filename = caps.get(1)?.as_str().to_string();
    let line_num: u32 = caps.get(2)?.as_str().parse().ok()?;
    let col: u32 = caps.get(3)?.as_str().parse().ok()?;
    let message = caps.get(4)?.as_str().to_string();

    // LSP uses 0-indexed lines and columns, compiler uses 1-indexed
    let line_0 = line_num.saturating_sub(1);
    let col_0 = col.saturating_sub(1);

    let diagnostic = Diagnostic {
        range: Range {
            start: Position {
                line: line_0,
                character: col_0,
            },
            end: Position {
                line: line_0,
                character: col_0 + 1, // Highlight at least one character
            },
        },
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("compactc".to_string()),
        message,
        ..Default::default()
    };
    Some((filename, diagnostic))
}

#[cfg(test)]
mod probe_backfill;
#[cfg(test)]
mod tests;
