//! compact-lint findings for open documents.
//!
//! A document is linted only when a `compact.toml` above it has a `[lint]` table whose
//! selection includes it, so a project without one sees no lint diagnostics.

use std::ops::Range as ByteRange;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use compact_lint::buffer::{self, Finding, LoadedConfig, Replacement, Session};
use compact_lint::config;
use compact_lint::diagnostic::{Level, Span};
use compact_lint::fix::FixError;
use compact_lint::report;
use dashmap::DashMap;
use dashmap::mapref::entry::Entry;
use lsp_types::{
    Diagnostic, DiagnosticSeverity, MessageType, NumberOrString, Position, Range, Uri,
};
use ropey::Rope;
use serde_json::json;

use super::CompactLanguageServer;

/// The `source` of every lint diagnostic.
pub(super) const SOURCE: &str = "compact-lint";

/// The config that lints one document, and the document's path relative to it.
pub(super) struct LintTarget {
    config: Arc<LoadedConfig>,
    display: PathBuf,
}

/// What [`LintBridge::resolve`] found for one document.
struct Resolved {
    target: Option<LintTarget>,
    /// A malformed config's error, set only by the run that first read it at this stamp.
    warning: Option<String>,
}

/// A config file's modification time and length; a change in either reloads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Self {
        let metadata = std::fs::metadata(path).ok();
        Self {
            modified: metadata.as_ref().and_then(|m| m.modified().ok()),
            len: metadata.map_or(0, |m| m.len()),
        }
    }
}

struct CachedConfig {
    stamp: Stamp,
    /// `Ok(None)`: the file has no `[lint]` table.
    loaded: Result<Option<Arc<LoadedConfig>>, String>,
}

/// The lint session and the configs it has loaded.
pub(super) struct LintBridge {
    /// `None` when the bundled grammar failed to load; lint is then off.
    session: Option<Mutex<Session>>,
    configs: DashMap<PathBuf, CachedConfig>,
    enabled: AtomicBool,
}

impl LintBridge {
    pub(super) fn new() -> Self {
        let session = match Session::new() {
            Ok(session) => Some(Mutex::new(session)),
            Err(error) => {
                tracing::error!("compact-lint disabled: {error}");
                None
            }
        };
        Self {
            session,
            configs: DashMap::new(),
            enabled: AtomicBool::new(true),
        }
    }

    /// Applies `initializationOptions.lint.enable`.
    pub(super) fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn resolve(&self, uri: &Uri) -> Resolved {
        let off = Resolved {
            target: None,
            warning: None,
        };
        if !self.enabled.load(Ordering::Relaxed)
            || self.session.is_none()
            || !uri.scheme().as_str().eq_ignore_ascii_case("file")
        {
            return off;
        }
        let Some(path) = uri.to_file_path() else {
            return off;
        };
        let Some(config_path) = path.parent().and_then(config::discover) else {
            return off;
        };
        let (config, warning) = self.config(&config_path);
        let target = config
            .filter(|config| config.selects(&path))
            .and_then(|config| {
                let base = config_path.parent()?;
                let display = path.strip_prefix(base).ok()?.to_path_buf();
                Some(LintTarget { config, display })
            });
        Resolved { target, warning }
    }

    /// The `[lint]` config at `path`, reloaded when its stamp changed, plus the warning
    /// to show when this call is the first to find it malformed.
    fn config(&self, path: &Path) -> (Option<Arc<LoadedConfig>>, Option<String>) {
        let stamp = Stamp::of(path);
        // The entry lock spans the stamp check and the reload, so two concurrent runs
        // cannot both report one malformed file.
        let entry = self.configs.entry(path.to_path_buf());
        if let Entry::Occupied(cached) = &entry
            && cached.get().stamp == stamp
        {
            return (cached.get().loaded.clone().ok().flatten(), None);
        }

        let loaded = match buffer::load(path) {
            Ok(Some(config)) => Ok(Some(Arc::new(config))),
            Ok(None) => {
                tracing::info!("{} has no [lint] table; lint is off", path.display());
                Ok(None)
            }
            Err(error) => Err(error.to_string()),
        };
        let warning = loaded
            .as_ref()
            .err()
            .map(|error| format!("compact-lint is off for this project: {error}"));
        let config = loaded.clone().ok().flatten();
        entry.insert(CachedConfig { stamp, loaded });
        (config, warning)
    }

    fn session(&self) -> Option<std::sync::MutexGuard<'_, Session>> {
        self.session
            .as_ref()
            .map(|session| session.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The published findings for `source`, without fixes. `parse` findings the syntax
    /// layer already reports are left out.
    fn diagnostics(
        &self,
        target: &LintTarget,
        source: &str,
        rope: &Rope,
        version: i32,
    ) -> Vec<Diagnostic> {
        let Some(mut session) = self.session() else {
            return Vec::new();
        };
        let findings = match session.findings_without_fixes(&target.display, source, &target.config)
        {
            Ok(findings) => findings,
            Err(error) => {
                tracing::warn!(
                    "compact-lint failed on {}: {error}",
                    target.display.display()
                );
                return Vec::new();
            }
        };
        drop(session);

        let positions = PositionMap::new(source, rope);
        findings
            .iter()
            .filter(|finding| !finding.syntax_error)
            .filter_map(|finding| diagnostic(finding, &positions, version))
            .collect()
    }

    /// Every finding for `source`, each with its fix when it has one.
    pub(super) fn findings(&self, target: &LintTarget, source: &str) -> Vec<Finding> {
        let Some(mut session) = self.session() else {
            return Vec::new();
        };
        session
            .findings(&target.display, source, &target.config)
            .unwrap_or_else(|error| {
                tracing::warn!(
                    "compact-lint failed on {}: {error}",
                    target.display.display()
                );
                Vec::new()
            })
    }

    /// The `compact-lint fix` edit set for `source`; `safe_only` drops placeholder edits.
    pub(super) fn fix_all(
        &self,
        target: &LintTarget,
        source: &str,
        safe_only: bool,
    ) -> Result<Vec<Replacement>, FixError> {
        let Some(mut session) = self.session() else {
            return Ok(Vec::new());
        };
        session.fix_all(&target.display, source, &target.config, safe_only)
    }
}

impl LintTarget {
    pub(super) fn display(&self) -> &Path {
        &self.display
    }
}

impl CompactLanguageServer {
    /// The config that lints `uri`, if any. Shows a malformed config's error once per
    /// stamp.
    pub(super) async fn lint_target(&self, uri: &Uri) -> Option<LintTarget> {
        let resolved = self.lint.resolve(uri);
        if let Some(warning) = resolved.warning {
            self.client
                .show_message(MessageType::WARNING, warning)
                .await;
        }
        resolved.target
    }

    /// The lint layer for an open document at `version`.
    pub(super) async fn lint_diagnostics(
        &self,
        uri: &Uri,
        source: &str,
        rope: &Rope,
        version: i32,
    ) -> Vec<Diagnostic> {
        match self.lint_target(uri).await {
            Some(target) => self.lint.diagnostics(&target, source, rope, version),
            None => Vec::new(),
        }
    }
}

fn diagnostic(finding: &Finding, positions: &PositionMap<'_>, version: i32) -> Option<Diagnostic> {
    let severity = match finding.level {
        Level::Error => DiagnosticSeverity::ERROR,
        Level::Warn => DiagnosticSeverity::WARNING,
        Level::Info => DiagnosticSeverity::INFORMATION,
        Level::Off => return None,
    };
    let rule = finding.rule.as_str();
    let message = if finding.advice.is_empty() {
        finding.message.clone()
    } else {
        format!("{}\n{}", finding.message, finding.advice)
    };
    Some(Diagnostic {
        range: positions.span(finding.span),
        severity: Some(severity),
        code: Some(NumberOrString::String(rule.to_owned())),
        source: Some(SOURCE.to_owned()),
        message,
        data: Some(json!({ "rule": rule, "version": version })),
        ..Default::default()
    })
}

/// Maps compact-lint positions and byte offsets in one buffer to LSP positions.
///
/// compact-lint counts lines by `\n` alone, so a line and byte column become a byte
/// offset here first; the rope then gives the line and UTF-16 column the server's own
/// document model uses.
pub(super) struct PositionMap<'a> {
    rope: &'a Rope,
    /// Byte offset of each `\n`-delimited line.
    line_starts: Vec<usize>,
}

impl<'a> PositionMap<'a> {
    /// `rope` must hold `source`.
    pub(super) fn new(source: &str, rope: &'a Rope) -> Self {
        let line_starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(newline, _)| newline + 1))
            .collect();
        Self { rope, line_starts }
    }

    pub(super) fn span(&self, span: Span) -> Range {
        Range::new(
            self.position(self.offset(span.start)),
            self.position(self.offset(span.end)),
        )
    }

    pub(super) fn byte_range(&self, range: &ByteRange<usize>) -> Range {
        Range::new(self.position(range.start), self.position(range.end))
    }

    /// The byte offset of a 1-based line and byte column, clamped to that line's `\n`.
    fn offset(&self, position: report::Position) -> usize {
        let len = self.rope.len_bytes();
        let line = position.line.saturating_sub(1);
        let Some(&start) = self.line_starts.get(line) else {
            return len;
        };
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(len, |next| next - "\n".len());
        (start + position.column.saturating_sub(1)).min(end)
    }

    fn position(&self, offset: usize) -> Position {
        let rope = self.rope;
        let char_index = rope.byte_to_char(offset.min(rope.len_bytes()));
        let line = rope.char_to_line(char_index);
        let character =
            rope.char_to_utf16_cu(char_index) - rope.char_to_utf16_cu(rope.line_to_char(line));
        Position::new(to_u32(line), to_u32(character))
    }
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> report::Position {
        report::Position { line, column }
    }

    #[test]
    fn test_byte_column_becomes_utf16_column() {
        let source = "a\n/* Größe → 日本 */ x;\n";
        let rope = Rope::from_str(source);
        let map = PositionMap::new(source, &rope);
        let x = source.find('x').expect("x is in the source");
        let column = x - "a\n".len() + 1;

        let range = map.span(Span::new(at(2, column), at(2, column + 1)));

        assert_eq!(range.start, Position::new(1, 17));
        assert_eq!(range.end, Position::new(1, 18));
        assert_eq!(map.byte_range(&(x..x + 1)), range);
    }

    #[test]
    fn test_astral_character_counts_two_utf16_units() {
        let source = "/* 𝄞 */ y";
        let rope = Rope::from_str(source);
        let map = PositionMap::new(source, &rope);
        let y = source.find('y').expect("y is in the source");

        assert_eq!(map.byte_range(&(y..y)).start, Position::new(0, 9));
    }

    #[test]
    fn test_offsets_past_a_line_or_the_buffer_are_clamped() {
        let source = "ab\ncd";
        let rope = Rope::from_str(source);
        let map = PositionMap::new(source, &rope);

        let range = map.span(Span::new(at(1, 9), at(9, 1)));

        assert_eq!(range.start, Position::new(0, 2));
        assert_eq!(range.end, Position::new(1, 2));
        assert_eq!(map.byte_range(&(40..50)).end, Position::new(1, 2));
    }
}
