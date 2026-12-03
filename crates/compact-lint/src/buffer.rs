//! Linting and fixing one in-memory buffer, for an editor that holds unsaved text.
//!
//! The rules, the fixes and the file selection are the ones `check` and `fix` run, so a
//! buffer reports what the CLI would report for the same text on disk.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::check::level_of;
use crate::config::{Config, ConfigError};
use crate::diagnostic::{Badge, Level, Span};
use crate::edit::{self, Edit, apply, newline_of};
use crate::fix::{self, FixError};
use crate::report::RuleId;
use crate::rules::{Issue, LintError, Linter};
use crate::target::Selection;

/// A `compact.toml` whose `[lint]` table loaded, with the file selection it implies.
#[derive(Clone, Debug)]
pub struct LoadedConfig {
    pub path: PathBuf,
    pub config: Config,
    selection: Selection,
}

/// Loads the `[lint]` table of the `compact.toml` at `path`; `Ok(None)` when it has none.
/// # Errors
/// Returns an error when the file is unreadable or malformed, or a glob does not compile.
pub fn load(path: &Path) -> Result<Option<LoadedConfig>, ConfigError> {
    let config = match Config::load(path) {
        Ok(config) => config,
        Err(ConfigError::MissingLintTable { .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let selection = Selection::new(&config, path)?;
    Ok(Some(LoadedConfig {
        path: path.to_owned(),
        config,
        selection,
    }))
}

impl LoadedConfig {
    /// Whether `compact-lint check` run beside this config, with no path arguments, lints
    /// `file`.
    #[must_use]
    pub fn selects(&self, file: &Path) -> bool {
        self.selection.selects(file)
    }
}

/// One byte range of the buffer and the text that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    pub range: Range<usize>,
    pub text: String,
}

/// The repair for one finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// The fix preview's title, such as `Safe fix: Rename @return to @returns`.
    pub title: String,
    /// The fix writes no placeholder for a human to replace.
    pub safe: bool,
    pub replacements: Vec<Replacement>,
}

/// One rule violation in a buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: RuleId,
    pub level: Level,
    pub span: Span,
    pub message: String,
    pub advice: String,
    /// A tree-sitter `ERROR` or `MISSING` node, which any syntax check over the grammar
    /// also reports. `false` for a skipped comment closer, which no such check names.
    pub syntax_error: bool,
    pub fix: Option<Fix>,
}

/// A reusable parser for linting buffers one at a time.
pub struct Session {
    linter: Linter,
}

impl Session {
    /// A session over the bundled grammar.
    /// # Errors
    /// Returns an error when the bundled grammar does not match the linked ABI.
    pub fn new() -> Result<Self, LintError> {
        Ok(Self {
            linter: Linter::new()?,
        })
    }

    /// The findings `check` reports for `source`, without `--strict` and without
    /// `format` and `mock-coverage`, which need the files on disk. Findings at
    /// `Level::Off` are dropped; `parse` findings are kept, for the caller to decide.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn findings(
        &mut self,
        display: &Path,
        source: &str,
        config: &LoadedConfig,
    ) -> Result<Vec<Finding>, LintError> {
        self.findings_fixing(display, source, config, |_| true)
    }

    /// [`Self::findings`] with every `fix` left `None`, for one parse instead of one per
    /// fixable finding.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn findings_without_fixes(
        &mut self,
        display: &Path,
        source: &str,
        config: &LoadedConfig,
    ) -> Result<Vec<Finding>, LintError> {
        self.findings_fixing(display, source, config, |_| false)
    }

    /// [`Self::findings`] with a fix computed only for the findings `wants_fix` picks, each
    /// of which costs a parse.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn findings_fixing(
        &mut self,
        display: &Path,
        source: &str,
        config: &LoadedConfig,
        wants_fix: impl Fn(&Finding) -> bool,
    ) -> Result<Vec<Finding>, LintError> {
        let lint = &config.config;
        let issues = self.linter.issues(display, source, lint)?;
        let newline = newline_of(source);
        let mut outline = None;
        let mut findings = Vec::with_capacity(issues.len());

        for issue in &issues {
            let level = level_of(issue.rule(), lint, false);
            if level == Level::Off {
                continue;
            }
            let mut finding = Finding {
                rule: issue.rule(),
                level,
                span: issue.span(),
                message: issue.message(),
                advice: issue.advice(lint),
                syntax_error: matches!(issue, Issue::Parse { .. }),
                fix: None,
            };
            // An issue whose tag another edit writes takes that edit, which is what `fix`
            // writes for both.
            let edit = if wants_fix(&finding) {
                let repaired = fix::supplier(issue, &issues, lint).unwrap_or(issue);
                fix::edit_for(repaired, lint, newline)
            } else {
                None
            };
            if let Some(edit) = edit {
                if outline.is_none() {
                    outline = Some(self.linter.outline(display, source)?);
                }
                let before = outline.as_ref().and_then(Option::as_ref);
                finding.fix = self.fix(display, source, before, &edit, newline)?;
            }
            findings.push(finding);
        }
        Ok(findings)
    }

    /// The `compact-lint fix` edit set for one buffer; `safe_only` drops placeholder edits.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree, or the edits would change the
    /// buffer's declarations.
    pub fn fix_all(
        &mut self,
        display: &Path,
        source: &str,
        config: &LoadedConfig,
        safe_only: bool,
    ) -> Result<Vec<Replacement>, FixError> {
        let lint = &config.config;
        let issues = self.linter.issues(display, source, lint)?;
        let newline = newline_of(source);
        let edits: Vec<Edit> = fix::repairs(&issues, source, lint, newline)
            .into_iter()
            .map(|repair| repair.edit)
            .filter(|edit| !safe_only || edit.kind.is_safe())
            .collect();
        if edits.is_empty() {
            return Ok(Vec::new());
        }

        fix::rewrite(&mut self.linter, display, source, &edits, newline)?;
        Ok(replacements(source, &edits, newline))
    }

    /// The fix one edit offers, or `None` when it changes nothing or would change the
    /// declarations `before` lists.
    fn fix(
        &mut self,
        display: &Path,
        source: &str,
        before: Option<&crate::rules::Outline>,
        edit: &Edit,
        newline: &str,
    ) -> Result<Option<Fix>, LintError> {
        let edits = std::slice::from_ref(edit);
        let after = apply(source, edits, newline);
        if after == source || self.linter.outline(display, &after)?.as_ref() != before {
            return Ok(None);
        }
        Ok(Some(Fix {
            title: fix::title(edit, Badge::Fixable),
            safe: edit.kind.is_safe(),
            replacements: replacements(source, edits, newline),
        }))
    }
}

fn replacements(source: &str, edits: &[Edit], newline: &str) -> Vec<Replacement> {
    edit::replacements(source, edits, newline)
        .into_iter()
        .map(|(range, text)| Replacement { range, text })
        .collect()
}
