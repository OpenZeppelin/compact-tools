//! The `fix` subcommand: turn the fixable issues into edits and rewrite the files.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::config::Config;
use crate::diagnostic::{Badge, Diagnostic, FixPreview, Level, Span, capitalise};
use crate::doc::TagSpec;
use crate::edit::{DocOp, Edit, EditKind, WriteError, apply, newline_of, write_atomically};
use crate::model::DeclKind;
use crate::report::RuleId;
use crate::rules::{DocRef, Issue, LintError, Linter};
use crate::target::{self, TargetError};
use crate::timing::{Phase, Timings};

/// The value written into an inserted constraints annotation.
const UNMEASURED: &str = "k=?, rows=?";

/// The tag whose value is the declaration's own name.
const MODULE_TAG: &str = "@module";

/// The tag that adopts untagged prose opening a doc comment.
const DESCRIPTION_TAG: &str = "@description";

#[derive(Debug, Error)]
pub enum FixError {
    #[error(transparent)]
    Target(#[from] TargetError),
    #[error(transparent)]
    Lint(#[from] LintError),
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error("refusing to write {path}: the edits would change its declarations")]
    Unsafe { path: PathBuf },
}

/// Everything the `fix` subcommand needs, already resolved from flags.
pub struct Options {
    pub paths: Vec<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub dry_run: bool,
}

/// What the run changed, and the diagnostic for every edit.
pub struct Outcome {
    pub diagnostics: Vec<Diagnostic>,
    /// Files the run visited, changed or not.
    pub checked: usize,
    /// Files that took at least one edit.
    pub changed: usize,
}

impl Outcome {
    #[must_use]
    pub fn edits(&self) -> usize {
        self.diagnostics.len()
    }
}

/// Runs the subcommand with `cwd` as the working directory.
/// # Errors
/// Returns an error when the config, the file walk, the parser or a write fails.
pub fn run(options: &Options, cwd: &Path, timings: &mut Timings) -> Result<Outcome, FixError> {
    let walk = Phase::start("config and walk");
    let target = target::resolve(&options.paths, options.config_path.as_deref(), cwd)?;
    walk.stop(timings, format!("{} files matched", target.files.len()));

    let badge = if options.dry_run {
        Badge::Fixable
    } else {
        Badge::Fixed
    };

    let mut linter = Linter::new()?;
    let mut diagnostics = Vec::new();
    let mut changed = 0;
    let mut parsing = Duration::ZERO;
    let mut editing = Duration::ZERO;
    let mut writing = Duration::ZERO;
    let mut issue_count = 0;

    for path in &target.files {
        let started = Instant::now();
        let source = std::fs::read_to_string(path).map_err(|source| FixError::Read {
            path: path.clone(),
            source,
        })?;

        let newline = newline_of(&source);
        let issues = linter.issues(path, &source, &target.config)?;
        parsing += started.elapsed();
        issue_count += issues.len();

        let started = Instant::now();
        let repairs = repairs(&issues, &source, &target.config, newline);

        if repairs.is_empty() {
            editing += started.elapsed();
            continue;
        }

        for repair in &repairs {
            diagnostics.push(diagnostic(
                path,
                repair.issue,
                &repair.edit,
                &source,
                &repair.after,
                badge,
            ));
        }

        let edits: Vec<Edit> = repairs.into_iter().map(|repair| repair.edit).collect();
        let fixed = rewrite(&mut linter, path, &source, &edits, newline)?;
        editing += started.elapsed();

        let started = Instant::now();
        if !options.dry_run {
            write_atomically(path, &fixed)?;
        }
        writing += started.elapsed();
        changed += 1;
    }

    timings.record(
        "parse and rules",
        parsing,
        format!("{} files, {issue_count} issues", target.files.len()),
    );
    timings.record("edits", editing, format!("{} edits", diagnostics.len()));
    if options.dry_run {
        timings.record("dry run", writing, format!("{changed} files would change"));
    } else {
        timings.record("write", writing, format!("{changed} files"));
    }

    Ok(Outcome {
        diagnostics,
        checked: target.files.len(),
        changed,
    })
}

/// One edit `fix` writes, beside the issue it repairs and the text it yields alone.
pub(crate) struct Repair<'a> {
    pub issue: &'a Issue,
    pub edit: Edit,
    pub after: String,
}

/// The edits `fix` writes for one file's issues, in issue order.
///
/// An edit another one already supplies is dropped, and so is one that leaves the text as
/// it was, because it repairs nothing.
pub(crate) fn repairs<'a>(
    issues: &'a [Issue],
    source: &str,
    config: &Config,
    newline: &str,
) -> Vec<Repair<'a>> {
    issues
        .iter()
        .filter(|issue| supplier(issue, issues, config).is_none())
        .filter_map(|issue| edit_for(issue, config, newline).map(|edit| (issue, edit)))
        .filter_map(|(issue, edit)| {
            let after = apply(source, std::slice::from_ref(&edit), newline);
            (after != source).then_some(Repair { issue, edit, after })
        })
        .collect()
}

/// `source` with every edit applied, refused when the result parses into other
/// declarations.
pub(crate) fn rewrite(
    linter: &mut Linter,
    path: &Path,
    source: &str,
    edits: &[Edit],
    newline: &str,
) -> Result<String, FixError> {
    let fixed = apply(source, edits, newline);
    if changes_declarations(linter, path, source, &fixed)? {
        return Err(FixError::Unsafe {
            path: path.to_owned(),
        });
    }
    Ok(fixed)
}

/// The `i` line above a fix diff: what it does, and whether it is already done.
///
/// An offered fix that writes a placeholder is `Unsafe`, the way Biome marks a fix the
/// reader still has to finish.
#[must_use]
pub fn title(edit: &Edit, badge: Badge) -> String {
    let what = capitalise(&edit.message);
    match badge {
        Badge::Fixed => format!("Applied fix: {what}"),
        Badge::Fixable if edit.kind.is_safe() => format!("Safe fix: {what}"),
        Badge::Fixable => format!("Unsafe fix: {what}"),
    }
}

/// One repair as a diagnostic: the issue states the problem, the title states the fix.
fn diagnostic(
    path: &Path,
    issue: &Issue,
    edit: &Edit,
    source: &str,
    after: &str,
    badge: Badge,
) -> Diagnostic {
    Diagnostic::new(path, edit.rule, Level::Info, issue.message())
        .at(edit.span)
        .fixed_by(
            FixPreview::between(title(edit, badge), source, after),
            badge,
        )
}

/// Whether `after` parses into other declarations than `before`. Doc edits never should,
/// so a difference means an edit broke a comment delimiter.
fn changes_declarations(
    linter: &mut Linter,
    path: &Path,
    before: &str,
    after: &str,
) -> Result<bool, LintError> {
    Ok(linter.outline(path, before)? != linter.outline(path, after)?)
}

/// The issue whose edit already writes the tag this `missing-tag` or
/// `missing-constraints` issue would insert: a rename to it, the constraints line, or,
/// for a circuit with no doc comment, the skeleton carrying that line.
///
/// Inserting it as well would leave the comment carrying the tag twice, so `fix` drops
/// the issue and a per-finding fix offers the supplier's edit. A headed entry is exempt:
/// a rename writes a bare tag, which is not the section that is missing.
#[must_use]
pub fn supplier<'a>(issue: &Issue, issues: &'a [Issue], config: &Config) -> Option<&'a Issue> {
    if let Issue::UndocumentedConstraints { offset, .. } = issue {
        return issues.iter().find(|other| {
            matches!(
                other,
                Issue::MissingDoc { offset: skeleton, constraints: true, .. } if skeleton == offset
            )
        });
    }

    let (tag, doc, inserts_tag) = match issue {
        Issue::MissingTag { entry, doc, .. } if entry.heading.is_none() => (&entry.tag, doc, true),
        Issue::MissingConstraints { tag, doc, .. } => (tag, doc, false),
        _ => return None,
    };

    issues.iter().find(|other| match other {
        Issue::ForbiddenTag {
            tag: forbidden,
            doc: other_doc,
            ..
        } => other_doc == doc && config.rename_of(forbidden) == Some(tag),
        Issue::MissingConstraints { doc: other_doc, .. } => {
            inserts_tag && other_doc == doc && *tag == config.constraints.tag
        }
        _ => false,
    })
}

/// The repair for one issue, or `None` where the rule has no safe fix.
///
/// `constraints-format` and `constraints-placeholder` need a measurement a rewrite
/// cannot invent, `doc-placeholder` needs prose only a human can write, and `parse` and
/// `format` are not doc-comment issues at all.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "a flat dispatch with one arm per rule"
)]
pub fn edit_for(issue: &Issue, config: &Config, newline: &str) -> Option<Edit> {
    let span = issue.span();
    match issue {
        Issue::MissingDoc {
            subject,
            kind,
            name,
            offset,
            indent,
            constraints,
            ..
        } => Some(Edit {
            span,
            rule: RuleId::MISSING_DOC,
            message: format!("insert a doc skeleton for {subject}"),
            kind: EditKind::Insert {
                offset: *offset,
                text: skeleton(
                    *kind,
                    name.as_deref(),
                    *constraints,
                    config,
                    *indent,
                    newline,
                ),
            },
        }),

        Issue::MissingTag {
            kind,
            entry,
            name,
            doc,
            ..
        } => Some(doc_edit(
            span,
            RuleId::MISSING_TAG,
            format!("insert {entry}"),
            doc,
            missing_tag_op(*kind, entry, name.as_deref(), config),
        )),

        Issue::TagOrder { kind, doc, .. } => Some(doc_edit(
            span,
            RuleId::TAG_ORDER,
            "reorder the doc comment blocks".to_owned(),
            doc,
            DocOp::ReorderBlocks {
                entries: config.kinds.get(*kind).entries().cloned().collect(),
            },
        )),

        Issue::MissingConstraints { tag, doc, .. } => Some(doc_edit(
            span,
            RuleId::MISSING_CONSTRAINTS,
            format!("insert {tag} {UNMEASURED}"),
            doc,
            DocOp::InsertConstraints(format!("{tag} {UNMEASURED}")),
        )),

        Issue::UndocumentedConstraints {
            tag,
            offset,
            indent,
            ..
        } => Some(Edit {
            span,
            rule: RuleId::MISSING_CONSTRAINTS,
            message: format!("insert {tag} {UNMEASURED}"),
            kind: EditKind::Insert {
                offset: *offset,
                text: doc_comment(&[format!("{tag} {UNMEASURED}")], *indent, newline),
            },
        }),

        Issue::ForbiddenTag {
            tag,
            line_offset,
            doc,
            ..
        } => {
            let replacement = config.rename_of(tag)?;
            Some(doc_edit(
                span,
                RuleId::FORBIDDEN_TAG,
                format!("rename {tag} to {replacement}"),
                doc,
                DocOp::RenameTag {
                    line: *line_offset,
                    from: tag.to_string(),
                    to: replacement.to_string(),
                },
            ))
        }

        Issue::ModuleName {
            name,
            line_offset,
            doc,
            ..
        } => Some(doc_edit(
            span,
            RuleId::MODULE_NAME,
            format!("set {MODULE_TAG} to `{name}`"),
            doc,
            DocOp::SetModuleName {
                line: *line_offset,
                name: name.clone(),
            },
        )),

        Issue::Parse { .. }
        | Issue::CommentOverrun { .. }
        | Issue::UnknownSection { .. }
        | Issue::DocPlaceholder { .. }
        | Issue::ConstraintsFormat { .. }
        | Issue::ConstraintsPlaceholder { .. } => None,
    }
}

/// One rewrite of the doc comment the issue points at.
fn doc_edit(span: Span, rule: RuleId, message: String, doc: &DocRef, op: DocOp) -> Edit {
    Edit {
        span,
        rule,
        message,
        kind: EditKind::Doc {
            range: doc.range.clone(),
            indent: doc.indent,
            op,
        },
    }
}

/// The block lands after the entries that precede it in template order, optional ones
/// included, so it follows whichever neighbour the comment carries; a bare `@description`
/// adopts prose that opens the body.
fn missing_tag_op(kind: DeclKind, entry: &TagSpec, name: Option<&str>, config: &Config) -> DocOp {
    DocOp::InsertTag {
        lines: entry_lines(entry, name, config),
        after: config
            .kinds
            .get(kind)
            .entries()
            .take_while(|listed| *listed != entry)
            .cloned()
            .collect(),
        adopts_prose: entry.heading.is_none() && entry.tag.as_str() == DESCRIPTION_TAG,
    }
}

/// A section opens its own block, with the placeholder on the line under its heading.
/// `@module` takes the declaration's own name; every other tag takes the placeholder.
fn entry_lines(entry: &TagSpec, name: Option<&str>, config: &Config) -> Vec<String> {
    match (&entry.heading, name) {
        (Some(heading), _) => vec![
            format!("{} {heading}:", entry.tag),
            config.fix.placeholder.clone(),
        ],
        (None, Some(name)) if entry.tag.as_str() == MODULE_TAG => {
            vec![format!("{} {name}", entry.tag)]
        }
        (None, _) => vec![format!("{} {}", entry.tag, config.fix.placeholder)],
    }
}

/// The doc comment `fix` writes above an undocumented declaration.
///
/// Body lines come from `kinds.<kind>.tags` in config order, then the constraints
/// annotation where the declaration takes one. That annotation is the only line the
/// constraints tag gets, even when `kinds.<kind>.tags` lists it.
fn skeleton(
    kind: DeclKind,
    name: Option<&str>,
    constraints: bool,
    config: &Config,
    indent: usize,
    newline: &str,
) -> String {
    let mut body: Vec<String> = config
        .kinds
        .get(kind)
        .tags
        .iter()
        .filter(|entry| {
            !(constraints && entry.heading.is_none() && entry.tag == config.constraints.tag)
        })
        .flat_map(|entry| entry_lines(entry, name, config))
        .collect();

    if constraints {
        if !body.is_empty() {
            body.push(String::new());
        }
        body.push(format!("{} {UNMEASURED}", config.constraints.tag));
    }
    if body.is_empty() {
        body.push(config.fix.placeholder.clone());
    }

    doc_comment(&body, indent, newline)
}

/// Renders body lines as a `/** … */` block inserted before a declaration.
fn doc_comment(body: &[String], indent: usize, newline: &str) -> String {
    let margin = " ".repeat(indent);
    let mut lines = vec!["/**".to_owned()];
    for line in body {
        if line.is_empty() {
            lines.push(format!("{margin} *"));
        } else {
            lines.push(format!("{margin} * {line}"));
        }
    }
    lines.push(format!("{margin} */"));

    // The declaration follows on its own line, back at its original indentation.
    format!("{}{newline}{margin}", lines.join(newline))
}

#[cfg(test)]
mod tests {
    use super::{changes_declarations, skeleton, supplier};
    use crate::config::Config;
    use crate::doc::{Tag, TagSpec};
    use crate::model::DeclKind;
    use crate::rules::{Issue, Linter};
    use std::path::Path;

    /// The messages of the issues that still become edits after the duplicate filter.
    fn kept(source: &str, config: &Config) -> Vec<String> {
        let issues = Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, config)
            .expect("the source produced a tree");

        issues
            .iter()
            .filter(|issue| supplier(issue, &issues, config).is_none())
            .map(Issue::message)
            .collect()
    }

    fn config() -> Config {
        let mut config = Config::default();
        config.kinds.module.tags = vec![TagSpec::parse("@module"), TagSpec::parse("@description")];
        config.kinds.circuit.tags = vec![TagSpec::parse("@description")];
        config
    }

    #[test]
    fn a_rename_supplies_the_bare_tag_but_not_the_section_of_the_same_name() {
        let source = "/**\n * @note Something.\n */\nexport circuit run(): [] { }\n";
        let mut config = Config::default();
        config.tags.forbid = vec![Tag::new("@note")];
        config
            .tags
            .rename
            .insert(Tag::new("@note"), Tag::new("@notice"));
        config.kinds.circuit.tags = vec![
            TagSpec::parse("@notice"),
            TagSpec::parse("@notice Security"),
        ];

        // The bare `@notice` is gone: the rename writes it. The section is not.
        assert_eq!(
            kept(source, &config),
            [
                "Forbidden tag @note.",
                "Circuit `run` doc comment has no @constraints.",
                "Circuit `run` doc comment has no `@notice Security` section.",
            ]
        );
    }

    #[test]
    fn a_module_skeleton_names_the_module() {
        assert_eq!(
            skeleton(DeclKind::Module, Some("Ownable"), false, &config(), 0, "\n"),
            "/**\n * @module Ownable\n * @description TODO\n */\n"
        );
    }

    #[test]
    fn a_skeleton_gives_every_section_a_heading_line_and_a_placeholder_under_it() {
        let mut config = config();
        config
            .kinds
            .module
            .tags
            .push(TagSpec::parse("@notice Privacy"));

        assert_eq!(
            skeleton(DeclKind::Module, Some("Token"), false, &config, 0, "\n"),
            "/**\n * @module Token\n * @description TODO\n * @notice Privacy:\n * TODO\n */\n"
        );
    }

    #[test]
    fn an_exported_circuit_skeleton_carries_the_constraints_line() {
        assert_eq!(
            skeleton(DeclKind::Circuit, Some("run"), true, &config(), 2, "\n"),
            "/**\n   * @description TODO\n   *\n   * @constraints k=?, rows=?\n   */\n  "
        );
    }

    #[test]
    fn a_required_constraints_tag_is_written_once() {
        let mut config = config();
        config.kinds.circuit.tags = vec![
            TagSpec::parse("@description"),
            TagSpec::parse("@constraints"),
        ];

        assert_eq!(
            skeleton(DeclKind::Circuit, Some("run"), true, &config, 0, "\n"),
            "/**\n * @description TODO\n *\n * @constraints k=?, rows=?\n */\n"
        );
    }

    #[test]
    fn a_pure_circuit_skeleton_stops_at_the_tag_lines() {
        assert_eq!(
            skeleton(DeclKind::Circuit, Some("double"), false, &config(), 2, "\n"),
            "/**\n   * @description TODO\n   */\n  "
        );
    }

    #[test]
    fn a_kind_with_no_required_tags_still_gets_a_placeholder_body() {
        assert_eq!(
            skeleton(DeclKind::Type, Some("RoleId"), false, &config(), 2, "\n"),
            "/**\n   * TODO\n   */\n  "
        );
    }

    #[test]
    fn an_unterminated_comment_counts_as_a_declaration_change() {
        let mut linter = Linter::new().expect("the bundled grammar loads");
        let path = Path::new("a.compact");
        let before = "/** @module Old */\nmodule Access {\n}\n";

        let closed = "/** @module Access */\nmodule Access {\n}\n";
        let unclosed = "/** @module Access\nmodule Access {\n}\n";
        assert!(!changes_declarations(&mut linter, path, before, closed).expect("parses"));
        assert!(changes_declarations(&mut linter, path, before, unclosed).expect("parses"));
    }

    #[test]
    fn a_crlf_skeleton_uses_the_file_line_ending() {
        assert_eq!(
            skeleton(DeclKind::Type, None, false, &config(), 0, "\r\n"),
            "/**\r\n * TODO\r\n */\r\n"
        );
    }
}
