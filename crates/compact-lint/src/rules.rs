//! The doc-comment rules, run over one parsed file at a time.
//!
//! Detection yields [`Issue`]s. `check` renders them as [`Diagnostic`]s and `fix` renders
//! the fixable ones as edits, so both subcommands read the same detection pass.

use std::ops::Range;
use std::path::{Path, PathBuf};

use compact_tree_sitter::kinds;
use thiserror::Error;
use tree_sitter::{Node, Parser};

use crate::config::{Config, DocsPolicy, KindConfig};
use crate::diagnostic::{Diagnostic, Level, Span, sentence};
use crate::doc::{Tag, TagOccurrence, TagSpec};
use crate::model::{AttachedDoc, DeclKind, Declaration, declarations};
use crate::report::{Position, RuleId};

/// The tag whose value must name the module it documents.
const MODULE_TAG: &str = "@module";

#[derive(Debug, Error)]
pub enum LintError {
    #[error("the bundled Compact grammar does not match the linked tree-sitter ABI")]
    Language(#[source] tree_sitter::LanguageError),
    #[error("tree-sitter returned no parse tree for {0}")]
    NoTree(PathBuf),
}

/// Where a doc comment sits in the file, for the rules that rewrite one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocRef {
    /// Byte range of the `/** … */` node.
    pub range: Range<usize>,
    /// Column the `/**` starts on, reused as the rewritten comment's indentation.
    pub indent: usize,
}

/// A constraints annotation already present on an exported non-pure circuit.
///
/// `check` only reports the annotations it faults; `fill-constraints` rewrites every one
/// of them, so it reads the sites directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstraintSite {
    /// The circuit's name, which is the name its measurement carries.
    pub circuit: String,
    /// Position of the tag's `@`.
    pub position: Position,
    /// 0-based line index of the tag inside the doc comment.
    pub line_offset: usize,
    /// The annotation's value, first line only.
    pub value: String,
    pub doc: DocRef,
}

impl ConstraintSite {
    /// The value without a trailing note such as `(zkir-v3)`.
    #[must_use]
    pub fn measurement(&self) -> &str {
        let Some(rows) = self.value.find("rows=") else {
            return &self.value;
        };
        self.value[rows..]
            .find(char::is_whitespace)
            .map_or(&self.value, |end| &self.value[..rows + end])
    }
}

/// What in a doc comment holds a placeholder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// A tag's whole value.
    Value(Tag),
    /// The body under a section heading.
    Section { tag: Tag, heading: String },
    /// An untagged paragraph, such as the lone line `fix` writes for a kind with no tags.
    Prose,
}

/// One rule violation, carrying what `check` prints and what `fix` needs to repair it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    Parse {
        position: Position,
        end: Position,
        node_kind: String,
        missing: bool,
    },
    /// A block comment whose first `*/` the grammar skips, reported under `parse`.
    CommentOverrun {
        /// Position of the `*/` that ends the comment for compactc.
        position: Position,
        end: Position,
    },
    MissingDoc {
        position: Position,
        end: Position,
        subject: String,
        kind: DeclKind,
        name: Option<String>,
        /// Byte offset of the declaration's first token.
        offset: usize,
        /// The declaration's start column, reused as the skeleton's indentation.
        indent: usize,
        /// The declaration also carries the constraints annotation.
        constraints: bool,
    },
    MissingTag {
        position: Position,
        end: Position,
        subject: String,
        kind: DeclKind,
        entry: TagSpec,
        /// The declaration's name, which `@module` takes as its value.
        name: Option<String>,
        doc: DocRef,
    },
    UnknownSection {
        position: Position,
        kind: DeclKind,
        tag: Tag,
        heading: String,
    },
    TagOrder {
        position: Position,
        kind: DeclKind,
        /// The entry at the occurrence that breaks the order.
        entry: TagSpec,
        /// The entry the template orders after it, seen earlier in the comment.
        previous: TagSpec,
        doc: DocRef,
    },
    ForbiddenTag {
        position: Position,
        tag: Tag,
        /// 0-based line index of the tag inside the doc comment.
        line_offset: usize,
        doc: DocRef,
    },
    ModuleName {
        position: Position,
        documented: String,
        name: String,
        /// 0-based line index of `@module` inside the doc comment.
        line_offset: usize,
        doc: DocRef,
    },
    DocPlaceholder {
        position: Position,
        holder: Holder,
        placeholder: String,
    },
    MissingConstraints {
        position: Position,
        end: Position,
        subject: String,
        tag: Tag,
        doc: DocRef,
    },
    /// `missing-constraints` on a circuit with no doc comment.
    UndocumentedConstraints {
        position: Position,
        end: Position,
        subject: String,
        tag: Tag,
        /// Byte offset of the declaration's first token.
        offset: usize,
        /// The declaration's start column, reused as the comment's indentation.
        indent: usize,
    },
    ConstraintsFormat {
        position: Position,
        tag: Tag,
        value: String,
    },
    ConstraintsPlaceholder {
        position: Position,
        tag: Tag,
        value: String,
    },
}

impl Issue {
    #[must_use]
    pub const fn position(&self) -> Position {
        match self {
            Self::Parse { position, .. }
            | Self::CommentOverrun { position, .. }
            | Self::MissingDoc { position, .. }
            | Self::MissingTag { position, .. }
            | Self::UnknownSection { position, .. }
            | Self::TagOrder { position, .. }
            | Self::ForbiddenTag { position, .. }
            | Self::ModuleName { position, .. }
            | Self::DocPlaceholder { position, .. }
            | Self::MissingConstraints { position, .. }
            | Self::UndocumentedConstraints { position, .. }
            | Self::ConstraintsFormat { position, .. }
            | Self::ConstraintsPlaceholder { position, .. } => *position,
        }
    }

    #[must_use]
    pub const fn rule(&self) -> RuleId {
        match self {
            Self::Parse { .. } | Self::CommentOverrun { .. } => RuleId::PARSE,
            Self::MissingDoc { .. } => RuleId::MISSING_DOC,
            Self::MissingTag { .. } => RuleId::MISSING_TAG,
            Self::UnknownSection { .. } => RuleId::UNKNOWN_SECTION,
            Self::TagOrder { .. } => RuleId::TAG_ORDER,
            Self::ForbiddenTag { .. } => RuleId::FORBIDDEN_TAG,
            Self::ModuleName { .. } => RuleId::MODULE_NAME,
            Self::DocPlaceholder { .. } => RuleId::DOC_PLACEHOLDER,
            Self::MissingConstraints { .. } | Self::UndocumentedConstraints { .. } => {
                RuleId::MISSING_CONSTRAINTS
            }
            Self::ConstraintsFormat { .. } => RuleId::CONSTRAINTS_FORMAT,
            Self::ConstraintsPlaceholder { .. } => RuleId::CONSTRAINTS_PLACEHOLDER,
        }
    }

    /// The sentence a reporter prints, capitalised and closed like Biome's.
    #[must_use]
    pub fn message(&self) -> String {
        let body = match self {
            Self::Parse {
                node_kind, missing, ..
            } => {
                if *missing {
                    format!("parse error: missing {node_kind}")
                } else {
                    format!("parse error: unexpected {node_kind}")
                }
            }
            Self::CommentOverrun { .. } => {
                "parse error: the parser does not end a block comment at a `*/` after an even \
                 run of `*`"
                    .to_owned()
            }
            Self::MissingDoc { subject, .. } => format!("{subject} has no doc comment"),
            Self::MissingTag { subject, entry, .. } => match entry.heading {
                Some(_) => format!("{subject} doc comment has no `{entry}` section"),
                None => format!("{subject} doc comment has no {entry}"),
            },
            Self::MissingConstraints { subject, tag, .. } => {
                format!("{subject} doc comment has no {tag}")
            }
            Self::UnknownSection { tag, heading, .. } => {
                format!("`{tag} {heading}` is not a section the template lists")
            }
            Self::TagOrder {
                entry, previous, ..
            } => format!(
                "`{previous}` comes before `{entry}`; the template orders {} first",
                entry.label()
            ),
            Self::UndocumentedConstraints { subject, tag, .. } => {
                format!("{subject} has no doc comment, so no {tag}")
            }
            Self::ForbiddenTag { tag, .. } => format!("forbidden tag {tag}"),
            Self::ModuleName {
                documented, name, ..
            } => format!("{MODULE_TAG} names `{documented}`, but the module is `{name}`"),
            Self::DocPlaceholder {
                holder,
                placeholder,
                ..
            } => match holder {
                Holder::Value(tag) => {
                    format!("{tag} value still holds the placeholder `{placeholder}`")
                }
                Holder::Section { tag, heading } => {
                    format!("`{tag} {heading}` section still holds the placeholder `{placeholder}`")
                }
                Holder::Prose => {
                    format!("doc comment text still holds the placeholder `{placeholder}`")
                }
            },
            Self::ConstraintsFormat { tag, value, .. } => {
                format!("{tag} value `{value}` is not `k=<n>, rows=<n> [note]`")
            }
            Self::ConstraintsPlaceholder { tag, value, .. } => {
                format!("{tag} value `{value}` still holds a placeholder")
            }
        };
        sentence(&body)
    }

    /// The one-sentence `i` line telling the reader what to do about it.
    #[must_use]
    pub fn advice(&self, config: &Config) -> String {
        match self {
            Self::Parse { .. } => {
                "Fix the syntax error; the doc rules are skipped for this file.".to_owned()
            }
            Self::CommentOverrun { .. } => {
                "Put a space before the `*/`; the doc rules are skipped for this file.".to_owned()
            }
            Self::MissingDoc { .. } => {
                "Add a doc comment above it, or run compact-lint fix.".to_owned()
            }
            Self::MissingTag { entry, .. } => match &entry.heading {
                Some(heading) => format!(
                    "Add a {} {heading}: section, or run compact-lint fix.",
                    entry.tag
                ),
                None => format!("Add {entry} to the doc comment, or run compact-lint fix."),
            },
            Self::UnknownSection { kind, .. } => {
                format!("Add it to kinds.{kind}.sections, or fold it into a listed section.")
            }
            Self::TagOrder { .. } => "Run compact-lint fix to reorder the blocks.".to_owned(),
            Self::ForbiddenTag { tag, .. } => match config.rename_of(tag) {
                Some(replacement) => format!("Rename it to {replacement}."),
                None => "Remove it from the doc comment.".to_owned(),
            },
            Self::ModuleName { name, .. } => {
                format!("Set the tag to {name}, or run compact-lint fix.")
            }
            Self::DocPlaceholder { .. } => {
                "Replace the placeholder with the text it stands for.".to_owned()
            }
            Self::MissingConstraints { tag, .. } => format!(
                "Run compact-lint fill-constraints after adding the tag, or add it as {tag} k=?, rows=? to fill later."
            ),
            Self::UndocumentedConstraints { tag, .. } => {
                format!("Add a doc comment holding {tag} k=?, rows=?, or run compact-lint fix.")
            }
            Self::ConstraintsFormat { .. } => {
                "Write the value as k=<n>, rows=<n>, optionally followed by a note.".to_owned()
            }
            Self::ConstraintsPlaceholder { .. } => {
                "Run compact-lint fill-constraints to measure it.".to_owned()
            }
        }
    }

    /// What a reporter underlines: the declaration head, or the tag token itself.
    #[must_use]
    pub fn span(&self) -> Span {
        match self {
            Self::Parse { position, end, .. }
            | Self::CommentOverrun { position, end }
            | Self::MissingDoc { position, end, .. }
            | Self::MissingTag { position, end, .. }
            | Self::MissingConstraints { position, end, .. }
            | Self::UndocumentedConstraints { position, end, .. } => Span::new(*position, *end),
            Self::ForbiddenTag { position, tag, .. }
            | Self::ConstraintsFormat { position, tag, .. }
            | Self::ConstraintsPlaceholder { position, tag, .. } => {
                Span::columns(*position, tag.as_str().len())
            }
            Self::UnknownSection {
                position,
                tag,
                heading,
                ..
            } => Span::columns(*position, heading_width(tag, Some(heading))),
            Self::DocPlaceholder {
                position,
                holder,
                placeholder,
            } => Span::columns(
                *position,
                match holder {
                    Holder::Value(tag) => tag.as_str().len(),
                    Holder::Section { tag, heading } => heading_width(tag, Some(heading)),
                    Holder::Prose => placeholder.len(),
                },
            ),
            Self::TagOrder {
                position, entry, ..
            } => Span::columns(
                *position,
                heading_width(&entry.tag, entry.heading.as_deref()),
            ),
            Self::ModuleName { position, .. } => Span::columns(*position, MODULE_TAG.len()),
        }
    }

    /// The diagnostic for this issue, without the fix preview the caller attaches.
    #[must_use]
    pub fn diagnostic(&self, display: &Path, level: Level, config: &Config) -> Diagnostic {
        Diagnostic::new(display, self.rule(), level, self.message())
            .at(self.span())
            .advise(self.advice(config))
    }
}

/// The tag token, and for a section the heading and the colon closing it.
fn heading_width(tag: &Tag, heading: Option<&str>) -> usize {
    match heading {
        Some(heading) => tag.as_str().len() + " ".len() + heading.len() + ":".len(),
        None => tag.as_str().len(),
    }
}

/// Each declaration's kind and name, in source order.
pub type Outline = Vec<(DeclKind, Option<String>)>;

/// A reusable parser plus the rules that run over its trees.
pub struct Linter {
    parser: Parser,
}

impl Linter {
    /// # Errors
    /// Returns an error when the bundled grammar does not match the linked ABI.
    pub fn new() -> Result<Self, LintError> {
        let mut parser = Parser::new();
        parser
            .set_language(&compact_tree_sitter::LANGUAGE.into())
            .map_err(LintError::Language)?;
        Ok(Self { parser })
    }

    /// Runs every rule over one file, in source order.
    ///
    /// An `ERROR` or `MISSING` node outside a body, or a comment that overran its closer,
    /// yields a single `parse` issue and no doc issues, because declarations around the
    /// defect are not trustworthy.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn issues(
        &mut self,
        display: &Path,
        source: &str,
        config: &Config,
    ) -> Result<Vec<Issue>, LintError> {
        let tree = self
            .parser
            .parse(source, None)
            .ok_or_else(|| LintError::NoTree(display.to_owned()))?;
        let root = tree.root_node();

        if let Some(defect) = first_defect(root, source) {
            return Ok(if config.rules.get(RuleId::PARSE) == Level::Off {
                Vec::new()
            } else {
                vec![defect]
            });
        }

        let mut issues = Vec::new();
        for declaration in declarations(root, source) {
            check_declaration(&declaration, config, &mut issues);
        }
        issues.retain(|issue| config.rules.get(issue.rule()) != Level::Off);
        issues.sort_by_key(|issue| (issue.position(), issue.rule()));
        Ok(issues)
    }

    /// Every constraints annotation in one file, in source order.
    ///
    /// A file holding a parse defect yields none, because its declarations are not
    /// trustworthy enough to rewrite.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn constraint_sites(
        &mut self,
        display: &Path,
        source: &str,
        config: &Config,
    ) -> Result<Vec<ConstraintSite>, LintError> {
        let tree = self
            .parser
            .parse(source, None)
            .ok_or_else(|| LintError::NoTree(display.to_owned()))?;
        let root = tree.root_node();

        if first_defect(root, source).is_some() {
            return Ok(Vec::new());
        }

        Ok(declarations(root, source)
            .iter()
            .filter_map(|declaration| constraint_site(declaration, &config.constraints.tag))
            .collect())
    }

    /// The declarations `source` parses into, or `None` when it holds a parse defect.
    /// # Errors
    /// Returns an error when tree-sitter produces no tree for `source`.
    pub fn outline(&mut self, display: &Path, source: &str) -> Result<Option<Outline>, LintError> {
        let tree = self
            .parser
            .parse(source, None)
            .ok_or_else(|| LintError::NoTree(display.to_owned()))?;
        let root = tree.root_node();

        if first_defect(root, source).is_some() {
            return Ok(None);
        }
        Ok(Some(
            declarations(root, source)
                .into_iter()
                .map(|declaration| (declaration.kind, declaration.name))
                .collect(),
        ))
    }
}

/// The first syntax defect that ends before the first comment whose closer the grammar
/// skips, else that comment. Recovery from such a comment can wrap the whole enclosing
/// declaration in an `ERROR`, so a defect reaching the comment is taken as its effect.
fn first_defect(root: Node<'_>, source: &str) -> Option<Issue> {
    let syntax = first_syntax_defect(root);
    match (syntax, kinds::first_unsupported_closer(source)) {
        (Some(node), Some(closer)) if node.end_byte() <= closer.opener => Some(parse_issue(node)),
        (_, Some(closer)) => Some(Issue::CommentOverrun {
            position: position_of(source, closer.closer),
            end: position_of(source, closer.closer + "*/".len()),
        }),
        (syntax, None) => syntax.map(parse_issue),
    }
}

/// The 1-based line and byte column of a byte offset.
fn position_of(source: &str, offset: usize) -> Position {
    let before = &source[..offset];
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    Position::from_zero_based(before.matches('\n').count(), offset - line_start)
}

/// The first `ERROR` or `MISSING` node in document order outside circuit and
/// constructor bodies. A body defect leaves every declaration intact and is the
/// compiler's to report. A cursor walk, so nesting depth costs no stack.
fn first_syntax_defect(root: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.is_error() || node.is_missing() {
            return Some(node);
        }
        if node.has_error() && node.kind() != kinds::BLOCK && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return None;
            }
        }
    }
}

fn parse_issue(node: Node<'_>) -> Issue {
    let start = node.start_position();
    let end = node.end_position();
    Issue::Parse {
        position: Position::from_zero_based(start.row, start.column),
        end: Position::from_zero_based(end.row, end.column),
        node_kind: node.kind().to_owned(),
        missing: node.is_missing(),
    }
}

fn check_declaration(declaration: &Declaration, config: &Config, issues: &mut Vec<Issue>) {
    let kind_config = config.kinds.get(declaration.kind);
    let requires_docs = match kind_config.docs {
        DocsPolicy::All => true,
        DocsPolicy::Exported => declaration.exported,
        DocsPolicy::None => false,
    };

    let Some(attached) = declaration.doc.as_ref() else {
        if requires_docs {
            issues.push(Issue::MissingDoc {
                position: declaration.position,
                end: declaration.end,
                subject: subject(declaration),
                kind: declaration.kind,
                name: declaration.name.clone(),
                offset: declaration.offset,
                indent: declaration.position.column - 1,
                constraints: takes_constraints(declaration),
            });
        }
        // Reported beside `missing-doc`, so each rule keeps its own level.
        if takes_constraints(declaration) {
            issues.push(Issue::UndocumentedConstraints {
                position: declaration.position,
                end: declaration.end,
                subject: subject(declaration),
                tag: config.constraints.tag.clone(),
                offset: declaration.offset,
                indent: declaration.position.column - 1,
            });
        }
        return;
    };

    let doc = DocRef {
        range: attached.range.clone(),
        indent: attached.start_column,
    };

    // A forbidden tag is an issue wherever it appears, documented or not.
    for forbidden in &config.tags.forbid {
        for occurrence in attached.comment.tags() {
            if &occurrence.tag == forbidden {
                issues.push(Issue::ForbiddenTag {
                    position: attached.tag_position(occurrence),
                    tag: forbidden.clone(),
                    line_offset: occurrence.line_offset,
                    doc: doc.clone(),
                });
            }
        }
    }

    check_placeholders(declaration, attached, config, issues);

    if declaration.kind == DeclKind::Module {
        check_module_name(declaration, &doc, issues);
    }

    // The constraints rule is fixed, so it stays outside the per-kind docs policy.
    check_constraints(declaration, &doc, config, issues);

    if !requires_docs {
        return;
    }

    for required in &kind_config.tags {
        if !attached
            .comment
            .tags()
            .iter()
            .any(|occurrence| required.matches(occurrence))
        {
            issues.push(Issue::MissingTag {
                position: declaration.position,
                end: declaration.end,
                subject: subject(declaration),
                kind: declaration.kind,
                entry: required.clone(),
                name: declaration.name.clone(),
                doc: doc.clone(),
            });
        }
    }

    check_sections(declaration, &doc, config, issues);
}

/// Headings the template does not list, and the order the listed entries appear in.
fn check_sections(
    declaration: &Declaration,
    doc: &DocRef,
    config: &Config,
    issues: &mut Vec<Issue>,
) {
    let Some(attached) = declaration.doc.as_ref() else {
        return;
    };
    let kind_config = config.kinds.get(declaration.kind);
    let template: Vec<&TagSpec> = kind_config.entries().collect();

    for occurrence in attached.comment.tags() {
        let Some(heading) = occurrence.heading() else {
            continue;
        };
        // The rule is gated per tag: a tag the config heads nowhere is left alone.
        let mut headed = kind_config
            .tags
            .iter()
            .chain(kind_config.sections.iter())
            .filter(|entry| entry.tag == occurrence.tag && entry.heading.is_some())
            .peekable();
        if headed.peek().is_none() || headed.any(|entry| entry.label() == heading) {
            continue;
        }

        issues.push(Issue::UnknownSection {
            position: attached.tag_position(occurrence),
            kind: declaration.kind,
            tag: occurrence.tag.clone(),
            heading: heading.to_owned(),
        });
    }

    let mut highest: Option<(usize, &TagSpec)> = None;
    for occurrence in attached.comment.tags() {
        let Some((index, entry)) = template
            .iter()
            .copied()
            .enumerate()
            .find(|(_, entry)| entry.matches(occurrence))
        else {
            continue;
        };

        match highest {
            Some((top, previous)) if index < top => {
                issues.push(Issue::TagOrder {
                    position: attached.tag_position(occurrence),
                    kind: declaration.kind,
                    entry: entry.clone(),
                    previous: previous.clone(),
                    doc: doc.clone(),
                });
                return;
            }
            Some((top, _)) if index == top => {}
            _ => highest = Some((index, entry)),
        }
    }
}

/// Tag values, section bodies and untagged paragraphs that still hold `fix.placeholder`,
/// on any attached comment whatever its docs policy.
fn check_placeholders(
    declaration: &Declaration,
    attached: &AttachedDoc,
    config: &Config,
    issues: &mut Vec<Issue>,
) {
    let placeholder = config.fix.placeholder.trim();
    let kind_config = config.kinds.get(declaration.kind);
    // The constraints rules own the one constraints line they read.
    let measured = takes_constraints(declaration)
        .then(|| attached.comment.first(&config.constraints.tag))
        .flatten()
        .map(|occurrence| (occurrence.line_offset, occurrence.column_offset));
    let mut found = |position, holder| {
        issues.push(Issue::DocPlaceholder {
            position,
            holder,
            placeholder: placeholder.to_owned(),
        });
    };

    for occurrence in attached.comment.tags() {
        if measured == Some((occurrence.line_offset, occurrence.column_offset)) {
            continue;
        }
        let position = attached.tag_position(occurrence);
        if occurrence.value.trim() == placeholder {
            found(position, Holder::Value(occurrence.tag.clone()));
            continue;
        }
        // The value opens with the heading, so the `:` closing it sits at `heading.len()`.
        if let Some(heading) = section_heading(occurrence, kind_config)
            && occurrence.value[heading.len() + 1..].trim() == placeholder
        {
            found(
                position,
                Holder::Section {
                    tag: occurrence.tag.clone(),
                    heading: heading.to_owned(),
                },
            );
        }
    }

    for prose in attached.comment.prose() {
        if prose.text.trim() == placeholder {
            found(attached.prose_position(prose), Holder::Prose);
        }
    }
}

/// The heading a value opens with: a configured one for its tag, which may hold any
/// character but `:`, else the one [`TagOccurrence::heading`] reads.
fn section_heading<'a>(occurrence: &'a TagOccurrence, kind: &'a KindConfig) -> Option<&'a str> {
    kind.tags
        .iter()
        .chain(&kind.sections)
        .filter(|entry| entry.tag == occurrence.tag)
        .filter_map(|entry| entry.heading.as_deref())
        .find(|heading| {
            occurrence
                .value
                .strip_prefix(heading)
                .is_some_and(|rest| rest.starts_with(':'))
        })
        .or_else(|| occurrence.heading())
}

/// `@module <Name>` must name the module it documents.
fn check_module_name(declaration: &Declaration, doc: &DocRef, issues: &mut Vec<Issue>) {
    let tag = Tag::new(MODULE_TAG);
    let (Some(attached), Some(name)) = (declaration.doc.as_ref(), declaration.name.as_deref())
    else {
        return;
    };
    let Some(occurrence) = attached.comment.first(&tag) else {
        return;
    };

    let documented = module_name(&occurrence.value);
    if documented != name {
        issues.push(Issue::ModuleName {
            position: attached.tag_position(occurrence),
            documented: documented.to_owned(),
            name: name.to_owned(),
            line_offset: occurrence.line_offset,
            doc: doc.clone(),
        });
    }
}

/// The documented name is the first word, without generic arguments or trailing punctuation.
fn module_name(value: &str) -> &str {
    let first = value.split_whitespace().next().unwrap_or_default();
    let without_generics = first.split('<').next().unwrap_or(first);
    without_generics.trim_end_matches(['.', ',', ':', ';'])
}

/// Exported non-pure circuits carry the constraints annotation.
const fn takes_constraints(declaration: &Declaration) -> bool {
    matches!(declaration.kind, DeclKind::Circuit) && declaration.exported && !declaration.pure
}

/// The annotation on one declaration, where it is a named circuit that takes one.
fn constraint_site(declaration: &Declaration, tag: &Tag) -> Option<ConstraintSite> {
    if !takes_constraints(declaration) {
        return None;
    }
    let attached = declaration.doc.as_ref()?;
    let occurrence = attached.comment.first(tag)?;

    Some(ConstraintSite {
        circuit: declaration.name.clone()?,
        position: attached.tag_position(occurrence),
        line_offset: occurrence.line_offset,
        value: value_of(occurrence).to_owned(),
        doc: DocRef {
            range: attached.range.clone(),
            indent: attached.start_column,
        },
    })
}

fn check_constraints(
    declaration: &Declaration,
    doc: &DocRef,
    config: &Config,
    issues: &mut Vec<Issue>,
) {
    if !takes_constraints(declaration) {
        return;
    }
    let Some(attached) = declaration.doc.as_ref() else {
        return;
    };
    let tag = &config.constraints.tag;

    let Some(occurrence) = attached.comment.first(tag) else {
        issues.push(Issue::MissingConstraints {
            position: declaration.position,
            end: declaration.end,
            subject: subject(declaration),
            tag: tag.clone(),
            doc: doc.clone(),
        });
        return;
    };

    let value = value_of(occurrence);
    let position = attached.tag_position(occurrence);

    let Some(placeholders) = parse_constraints(value) else {
        issues.push(Issue::ConstraintsFormat {
            position,
            tag: tag.clone(),
            value: value.to_owned(),
        });
        return;
    };

    if placeholders {
        issues.push(Issue::ConstraintsPlaceholder {
            position,
            tag: tag.clone(),
            value: value.to_owned(),
        });
    }
}

/// The annotation is one line; anything below it is prose, not part of the value.
fn value_of(occurrence: &crate::doc::TagOccurrence) -> &str {
    occurrence.value.lines().next().unwrap_or_default().trim()
}

/// Matches `k=<n|?>,<space>*rows=<n|?>`, optionally followed by whitespace and a note
/// such as `(zkir-v3)`; returns whether either field is a `?` placeholder.
fn parse_constraints(value: &str) -> Option<bool> {
    let rest = value.strip_prefix("k=")?;
    let (k, rest) = rest.split_once(',')?;
    let rows = rest.trim_start().strip_prefix("rows=")?;
    let rows = rows
        .split_once(char::is_whitespace)
        .map_or(rows, |(rows, _note)| rows);

    let k_placeholder = is_placeholder(k)?;
    let rows_placeholder = is_placeholder(rows)?;
    Some(k_placeholder || rows_placeholder)
}

/// A constraints field is either a decimal count or a `?` placeholder.
fn is_placeholder(field: &str) -> Option<bool> {
    match field {
        "?" => Some(true),
        digits if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(false)
        }
        _ => None,
    }
}

/// The kind plus the backquoted name, or a bare kind when the declaration has no name.
fn subject(declaration: &Declaration) -> String {
    match declaration.name.as_deref() {
        Some(name) => format!("{} `{name}`", declaration.kind),
        None => declaration.kind.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Linter, module_name, parse_constraints};
    use crate::config::{Config, DocsPolicy};
    use crate::diagnostic::Level;
    use crate::diagnostic::sentence;
    use crate::doc::{Tag, TagSpec};
    use crate::report::RuleId;
    use std::path::Path;

    /// One `line:col rule message` line per issue, the fields every reporter starts from.
    fn reported(source: &str, config: &Config) -> Vec<String> {
        Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, config)
            .expect("the source produced a tree")
            .iter()
            .map(|issue| {
                let span = issue.span();
                format!(
                    "{}:{} {} {}",
                    span.start.line,
                    span.start.column,
                    issue.rule(),
                    issue.message()
                )
            })
            .collect()
    }

    fn circuit_config() -> Config {
        let mut config = Config::default();
        config.kinds.circuit.tags = vec![TagSpec::parse("@description")];
        config
    }

    /// A module template of two required sections, with an optional one between them.
    fn template_config() -> Config {
        let mut config = Config::default();
        config.kinds.module.docs = DocsPolicy::All;
        config.kinds.module.tags = vec![
            TagSpec::parse("@module"),
            TagSpec::parse("@notice Privacy"),
            TagSpec::parse("@notice Security"),
        ];
        config.kinds.module.sections = vec![
            TagSpec::parse("@module"),
            TagSpec::parse("@notice Privacy"),
            TagSpec::parse("@dev Notation"),
            TagSpec::parse("@notice Security"),
        ];
        config
    }

    #[test]
    fn a_non_exported_circuit_inside_an_exported_module_needs_no_docs() {
        let source = "/** @description M. */\nexport module M {\n  circuit helper(): [] { }\n}\n";

        assert!(reported(source, &Config::default()).is_empty());
    }

    #[test]
    fn an_exported_module_without_a_doc_comment_is_reported() {
        let source = "export module M {\n}\n";

        assert_eq!(
            reported(source, &Config::default()),
            ["1:1 missing-doc Module `M` has no doc comment."]
        );
    }

    #[test]
    fn a_line_comment_between_the_doc_and_the_declaration_breaks_attachment() {
        let source = "/** @description M. */\n// a note\nexport module M {\n}\n";

        assert_eq!(
            reported(source, &Config::default()),
            ["3:1 missing-doc Module `M` has no doc comment."]
        );
    }

    #[test]
    fn a_pure_exported_circuit_needs_no_constraints() {
        let source = "/** @description Adds. */\nexport pure circuit add(a: Uint<8>): Uint<8> { return a; }\n";

        assert!(reported(source, &circuit_config()).is_empty());
    }

    #[test]
    fn an_exported_circuit_without_constraints_is_reported() {
        let source =
            "/** @description Bumps. */\nexport circuit bump(): [] { count.increment(1); }\n";

        assert_eq!(
            reported(source, &circuit_config()),
            ["2:1 missing-constraints Circuit `bump` doc comment has no @constraints."]
        );
    }

    #[test]
    fn the_constraints_rule_survives_docs_none() {
        let documented =
            "/** @description Bumps. */\nexport circuit bump(): [] { count.increment(1); }\n";
        let undocumented = "export circuit bump(): [] { count.increment(1); }\n";
        let mut config = circuit_config();
        config.kinds.circuit.docs = DocsPolicy::None;

        assert_eq!(
            reported(documented, &config),
            ["2:1 missing-constraints Circuit `bump` doc comment has no @constraints."]
        );
        assert_eq!(
            reported(undocumented, &config),
            ["1:1 missing-constraints Circuit `bump` has no doc comment, so no @constraints."]
        );
    }

    #[test]
    fn an_undocumented_circuit_reports_missing_constraints_beside_missing_doc() {
        let source = "export circuit bump(): [] { count.increment(1); }\n";

        assert_eq!(
            reported(source, &circuit_config()),
            [
                "1:1 missing-constraints Circuit `bump` has no doc comment, so no @constraints.",
                "1:1 missing-doc Circuit `bump` has no doc comment."
            ]
        );
    }

    #[test]
    fn missing_doc_turned_off_leaves_missing_constraints_on_an_undocumented_circuit() {
        let source = "export circuit bump(): [] { count.increment(1); }\n";
        let mut config = circuit_config();
        config.rules.missing_doc = Level::Off;

        assert_eq!(
            reported(source, &config),
            ["1:1 missing-constraints Circuit `bump` has no doc comment, so no @constraints."]
        );
    }

    #[test]
    fn a_headed_entry_absent_from_the_comment_reports_the_section() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * - Amounts.\n */\nmodule M {\n}\n";

        assert_eq!(
            reported(source, &template_config()),
            ["6:1 missing-tag Module `M` doc comment has no `@notice Security` section."]
        );
    }

    #[test]
    fn a_heading_the_template_does_not_list_reports_unknown_section() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * - Amounts.\n * @notice Security:\n * - Nonces.\n * @notice Gotchas:\n * - None.\n */\nmodule M {\n}\n";

        assert_eq!(
            reported(source, &template_config()),
            ["7:4 unknown-section `@notice Gotchas` is not a section the template lists."]
        );
    }

    #[test]
    fn a_heading_on_a_tag_the_template_heads_nowhere_is_left_alone() {
        let mut config = template_config();
        config.kinds.module.tags = vec![TagSpec::parse("@description")];
        config.kinds.module.sections = Vec::new();
        let source =
            "/**\n * @description A note-based token: amounts stay private.\n */\nmodule M {\n}\n";

        assert!(reported(source, &config).is_empty());
    }

    #[test]
    fn listed_entries_out_of_config_order_report_tag_order_once() {
        let source = "/**\n * @module M\n * @notice Security:\n * - Nonces.\n * @notice Privacy:\n * - Amounts.\n * @dev Notation:\n * - `H`.\n */\nmodule M {\n}\n";

        assert_eq!(
            reported(source, &template_config()),
            [
                "5:4 tag-order `@notice Security` comes before `@notice Privacy`; the template orders Privacy first."
            ]
        );
    }

    #[test]
    fn a_tag_no_entry_lists_is_ignored_by_the_order_check() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * - Amounts.\n * @param {T} a - A.\n * @notice Security:\n * - Nonces.\n */\nmodule M {\n}\n";

        assert!(reported(source, &template_config()).is_empty());
    }

    #[test]
    fn a_declaration_span_ends_at_its_name() {
        let source = "export module M {\n}\n";
        let issues = Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, &Config::default())
            .expect("the source produced a tree");

        assert_eq!(issues[0].span().end.column, "export module M".len() + 1);
    }

    #[test]
    fn a_tag_span_covers_the_tag_token() {
        let source = "/**\n * @return nothing\n */\ncircuit hidden(): [] { }\n";
        let mut config = Config::default();
        config.tags.forbid = vec![Tag::new("@return")];

        let issues = Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, &config)
            .expect("the source produced a tree");
        let span = issues[0].span();

        assert_eq!(span.start.column, 4);
        assert_eq!(span.end.column, 11);
    }

    #[test]
    fn a_placeholder_is_reported_without_strict_too() {
        let source = "/**\n * @description Bumps.\n * @constraints k=?, rows=?\n */\nexport circuit bump(): [] { }\n";

        assert_eq!(
            reported(source, &circuit_config()),
            [
                "3:4 constraints-placeholder @constraints value `k=?, rows=?` still holds a placeholder."
            ]
        );
    }

    #[test]
    fn a_rule_set_to_off_produces_no_issue() {
        let source = "export module M {\n}\n";
        let mut config = Config::default();
        config.rules.missing_doc = Level::Off;

        assert!(reported(source, &config).is_empty());
    }

    #[test]
    fn a_forbidden_tag_is_reported_even_where_docs_are_optional() {
        let source = "/**\n * @return nothing\n */\ncircuit hidden(): [] { }\n";
        let mut config = Config::default();
        config.tags.forbid = vec![Tag::new("@return")];

        assert_eq!(
            reported(source, &config),
            ["2:4 forbidden-tag Forbidden tag @return."]
        );
    }

    #[test]
    fn a_rename_becomes_the_advice_for_a_forbidden_tag() {
        let source = "/**\n * @return nothing\n */\ncircuit hidden(): [] { }\n";
        let mut config = Config::default();
        config.tags.forbid = vec![Tag::new("@return")];
        config
            .tags
            .rename
            .insert(Tag::new("@return"), Tag::new("@returns"));

        let issues = Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, &config)
            .expect("the source produced a tree");

        assert_eq!(issues[0].advice(&config), "Rename it to @returns.");
    }

    #[test]
    fn a_witness_under_docs_all_is_checked_without_export() {
        let source = "witness wit_secret(): Bytes<32>;\n";
        let mut config = Config::default();
        config.kinds.witness.docs = DocsPolicy::All;

        assert_eq!(
            reported(source, &config),
            ["1:1 missing-doc Witness `wit_secret` has no doc comment."]
        );
    }

    #[test]
    fn a_parse_defect_suppresses_the_doc_rules() {
        let source = "export module M {\nexport circuit\n";

        let issues = reported(source, &Config::default());
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("Parse error"), "{issues:?}");
    }

    #[test]
    fn parse_set_to_off_leaves_a_broken_file_silent() {
        let source = "export module M {\nexport circuit\n";
        let mut config = Config::default();
        config.rules.parse = Level::Off;

        assert!(reported(source, &config).is_empty());
    }

    #[test]
    fn a_comment_overrunning_its_closer_is_a_parse_issue_at_the_closer() {
        let source = "/** a **/\nledger first: Field;\n/* b */\nledger second: Field;\n";
        let exported =
            "/** a **/\nexport ledger first: Field;\n/* b */\nexport ledger second: Field;\n";
        let expected = [
            "1:8 parse Parse error: the parser does not end a block comment at a `*/` after an even run of `*`.",
        ];

        assert_eq!(reported(source, &Config::default()), expected);
        assert_eq!(reported(exported, &Config::default()), expected);
    }

    #[test]
    fn a_comment_overrunning_out_of_a_body_is_reported() {
        let source =
            "export circuit f(): [] {\n  /** a **/\n}\nexport circuit g(): [] {\n  /* b */\n}\n";

        assert_eq!(
            reported(source, &Config::default()),
            [
                "2:10 parse Parse error: the parser does not end a block comment at a `*/` after an even run of `*`."
            ]
        );
    }

    #[test]
    fn a_syntax_defect_before_an_overrun_is_reported_first() {
        let source = "module M {\nexport circuit\n}\n/** a **/\nledger x: Field;\n/* b */\n";

        let issues = reported(source, &Config::default());
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].starts_with("2:"), "{issues:?}");
    }

    #[test]
    fn a_skipped_closer_with_no_later_closer_is_reported_at_the_closer() {
        let top = "/* section **/\nexport ledger a: Field;\n";
        let body = "export circuit f(): [] {\n  /* note **/\n  return;\n}\n";

        for (source, at) in [(top, "1:13"), (body, "2:12")] {
            let issues = reported(source, &Config::default());
            assert_eq!(issues.len(), 1, "{issues:?}");
            assert!(
                issues[0].starts_with(&format!("{at} parse Parse error: the parser does not")),
                "{issues:?}"
            );
        }
    }

    #[test]
    fn a_closer_in_a_string_or_a_line_comment_is_not_an_overrun() {
        let source = "// **/\ncircuit f(): [] {\n  assert(true, \"**/\");\n}\n";

        assert_eq!(reported(source, &Config::default()), Vec::<String>::new());
    }

    #[test]
    fn an_unterminated_quote_in_a_body_is_a_parse_issue() {
        // The grammar lexes nothing after the quote: the rest of the file is one `ERROR`.
        let source = "circuit f(): [] {\n  \"\n}\n/** a **/\nexport ledger x: Field;\n/* b */\nexport ledger y: Field;\n";

        assert_eq!(
            reported(source, &Config::default()),
            ["1:1 parse Parse error: unexpected ERROR."]
        );
    }

    #[test]
    fn a_declaration_after_an_unclosed_body_is_a_parse_issue() {
        let config = Config::default();
        let after_if =
            "export circuit f(): [] {\n  if (true) {\n    return;\n}\nexport ledger g: Field;\n}\n";
        let in_module = "module M {\n  export circuit f(): [] {\n    const x = (1\n  }\n  export ledger g: Field;\n}\n";

        assert_eq!(
            reported(after_if, &config),
            ["1:8 parse Parse error: unexpected ERROR."]
        );
        assert_eq!(
            reported(in_module, &config),
            ["2:3 parse Parse error: unexpected ERROR."]
        );
    }

    #[test]
    fn deep_nesting_is_walked_without_recursion() {
        let depth = 2_000;
        let parens = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
        let clean = format!("/** a ***/\ncircuit f(x: Field): Field {{ return {parens}; }}\n");
        let vectors = format!("{}Field ;{}", "Vector<1, ".repeat(depth), ">".repeat(depth));
        let broken = format!("ledger a: {vectors};\n");

        let reports = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let mut config = Config::default();
                config.rules.missing_doc = Level::Off;
                (reported(&clean, &config), reported(&broken, &config))
            })
            .expect("the thread starts")
            .join()
            .expect("the walk fits a small stack");

        assert!(reports.0.is_empty(), "{:?}", reports.0);
        assert_eq!(reports.1.len(), 1, "{:?}", reports.1);
        assert!(reports.1[0].starts_with("1:"), "{:?}", reports.1);
    }

    #[test]
    fn parse_set_to_off_leaves_an_overrun_silent() {
        let source = "/** a **/\nledger first: Field;\n/* b */\n";
        let mut config = Config::default();
        config.rules.parse = Level::Off;

        assert!(reported(source, &config).is_empty());
    }

    #[test]
    fn the_constraints_tag_is_configurable() {
        let source = "/**\n * @description Bumps.\n * @circuitInfo k=6, rows=28\n */\nexport circuit bump(): [] { }\n";
        let mut config = circuit_config();
        config.constraints.tag = Tag::new("@circuitInfo");

        assert!(reported(source, &config).is_empty());
    }

    #[test]
    fn constraints_accept_flexible_spacing_after_the_comma() {
        assert_eq!(parse_constraints("k=10, rows=626"), Some(false));
        assert_eq!(parse_constraints("k=10,rows=626"), Some(false));
        assert_eq!(parse_constraints("k=?, rows=626"), Some(true));
        assert_eq!(parse_constraints("rows=626, k=10"), None);
    }

    #[test]
    fn constraints_accept_a_note_after_whitespace() {
        assert_eq!(parse_constraints("k=6, rows=34 (zkir-v3)"), Some(false));
        assert_eq!(parse_constraints("k=?, rows=? (zkir-v3)"), Some(true));
        assert_eq!(parse_constraints("k=6, rows=34(zkir-v3)"), None);
        assert_eq!(parse_constraints("k=6 (zkir-v3), rows=34"), None);
    }

    #[test]
    fn a_documented_module_name_drops_generics_and_trailing_punctuation() {
        assert_eq!(module_name("Signer<T>"), "Signer");
        assert_eq!(module_name("Utils."), "Utils");
        assert_eq!(module_name("ShieldedToken (archived)"), "ShieldedToken");
    }

    #[test]
    fn a_message_opens_with_a_capital_and_closes_with_one_period() {
        assert_eq!(sentence("forbidden tag @return"), "Forbidden tag @return.");
        assert_eq!(sentence("@module names `A`."), "@module names `A`.");
    }

    #[test]
    fn a_section_body_holding_the_placeholder_is_reported() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * TODO\n * @notice Security:\n * - Nonces.\n */\nmodule M {\n}\n";

        assert_eq!(
            reported(source, &template_config()),
            ["3:4 doc-placeholder `@notice Privacy` section still holds the placeholder `TODO`."]
        );
    }

    #[test]
    fn a_value_holding_the_placeholder_is_reported_even_where_docs_are_optional() {
        let source = "/**\n * @description TODO\n */\ncircuit hidden(): [] { }\n";

        assert_eq!(
            reported(source, &Config::default()),
            ["2:4 doc-placeholder @description value still holds the placeholder `TODO`."]
        );
    }

    #[test]
    fn a_placeholder_inside_longer_text_is_not_reported() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * TODO once the spec lands.\n * @notice Security:\n * - Nonces. TODO\n */\nmodule M {\n}\n";
        let one_liner =
            "/**\n * @description TODO: describe the flow.\n */\ncircuit hidden(): [] { }\n";

        assert!(reported(source, &template_config()).is_empty());
        assert!(reported(one_liner, &Config::default()).is_empty());
    }

    #[test]
    fn an_untagged_placeholder_line_is_reported() {
        let source = "/**\n * TODO\n */\ncircuit hidden(): [] { }\n";
        let one_liner = "/** TODO */\ncircuit hidden(): [] { }\n";
        let longer = "/**\n * TODO: describe it.\n */\ncircuit hidden(): [] { }\n";

        assert_eq!(
            reported(source, &Config::default()),
            ["2:4 doc-placeholder Doc comment text still holds the placeholder `TODO`."]
        );
        assert_eq!(
            reported(one_liner, &Config::default()),
            ["1:5 doc-placeholder Doc comment text still holds the placeholder `TODO`."]
        );
        assert!(reported(longer, &Config::default()).is_empty());
    }

    #[test]
    fn a_placeholder_after_a_lone_carriage_return_on_the_constraints_row_is_reported() {
        let source = "/**\n * @description Bumps.\n * @constraints k=10, rows=500\r * @dev TODO\n */\nexport circuit bump(): [] { }\n";

        let placeholders: Vec<String> = reported(source, &Config::default())
            .into_iter()
            .filter(|issue| issue.contains("doc-placeholder"))
            .collect();

        assert_eq!(
            placeholders,
            ["3:35 doc-placeholder @dev value still holds the placeholder `TODO`."]
        );
    }

    #[test]
    fn the_placeholder_follows_the_fix_config() {
        let source = "/**\n * @description FIXME\n * @dev TODO\n */\ncircuit hidden(): [] { }\n";
        let mut config = Config::default();
        config.fix.placeholder = "FIXME".to_owned();

        assert_eq!(
            reported(source, &config),
            ["2:4 doc-placeholder @description value still holds the placeholder `FIXME`."]
        );
    }

    #[test]
    fn a_placeholder_holding_a_colon_matches_the_whole_value() {
        let source = "/**\n * @description TODO: write\n */\ncircuit hidden(): [] { }\n";
        let mut config = Config::default();
        config.fix.placeholder = "TODO: write".to_owned();

        assert_eq!(
            reported(source, &config),
            ["2:4 doc-placeholder @description value still holds the placeholder `TODO: write`."]
        );
    }

    #[test]
    fn a_configured_heading_outside_the_heading_grammar_is_read() {
        let mut config = template_config();
        config.kinds.module.tags = vec![
            TagSpec::parse("@module"),
            TagSpec::parse("@notice Privacy & Security"),
        ];
        config.kinds.module.sections = Vec::new();
        let source =
            "/**\n * @module M\n * @notice Privacy & Security:\n * TODO\n */\nmodule M {\n}\n";

        assert_eq!(
            reported(source, &config),
            [
                "3:4 doc-placeholder `@notice Privacy & Security` section still holds the placeholder `TODO`."
            ]
        );
    }

    #[test]
    fn a_constraints_line_no_constraints_rule_reads_is_checked() {
        let unexported =
            "/**\n * @description Bumps.\n * @constraints TODO\n */\ncircuit bump(): [] { }\n";
        let repeated = "/**\n * @description Bumps.\n * @constraints k=6, rows=28\n * @constraints TODO\n */\nexport circuit bump(): [] { }\n";

        assert_eq!(
            reported(unexported, &circuit_config()),
            ["3:4 doc-placeholder @constraints value still holds the placeholder `TODO`."]
        );
        assert_eq!(
            reported(repeated, &circuit_config()),
            ["4:4 doc-placeholder @constraints value still holds the placeholder `TODO`."]
        );
    }

    #[test]
    fn the_constraints_value_is_left_to_its_own_rules() {
        let source = "/**\n * @description Bumps.\n * @constraints TODO\n */\nexport circuit bump(): [] { }\n";

        assert_eq!(
            reported(source, &circuit_config()),
            ["3:4 constraints-format @constraints value `TODO` is not `k=<n>, rows=<n> [note]`."]
        );
    }

    #[test]
    fn a_section_placeholder_span_covers_the_heading() {
        let source = "/**\n * @module M\n * @notice Privacy:\n * TODO\n * @notice Security:\n * - Nonces.\n */\nmodule M {\n}\n";
        let issues = Linter::new()
            .expect("the bundled grammar loads")
            .issues(Path::new("a.compact"), source, &template_config())
            .expect("the source produced a tree");
        let span = issues[0].span();

        assert_eq!(span.start.column, 4);
        assert_eq!(span.end.column, 4 + "@notice Privacy:".len());
    }

    #[test]
    fn every_configurable_rule_has_a_level() {
        let rules = Config::default().rules;

        assert!(
            RuleId::ALL
                .iter()
                .all(|rule| rules.get(*rule) != Level::Info)
        );
    }
}
