//! compact-lint quick fixes and fix-all source actions.

use std::collections::HashMap;

use compact_lint::buffer::{Finding, Replacement};
use compact_lint::fix::FixError;
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOptions, CodeActionOrCommand, CodeActionParams,
    CodeActionProviderCapability, CodeActionResponse, Diagnostic, NumberOrString, TextEdit, Uri,
    WorkspaceEdit,
};
use tower_lsp::jsonrpc::Result;

use super::CompactLanguageServer;
use super::lint::{self, PositionMap, SOURCE};

/// Every safe fix in the file; never inserts a placeholder.
const FIX_ALL: CodeActionKind = CodeActionKind::new("source.fixAll.compact-lint");

/// What `compact-lint fix` writes, placeholders included.
const FIX_ALL_WITH_PLACEHOLDERS: CodeActionKind =
    CodeActionKind::new("source.compact-lint.fixAllWithPlaceholders");

pub(super) fn capability() -> CodeActionProviderCapability {
    CodeActionProviderCapability::Options(CodeActionOptions {
        code_action_kinds: Some(vec![
            CodeActionKind::QUICKFIX,
            FIX_ALL,
            FIX_ALL_WITH_PLACEHOLDERS,
        ]),
        resolve_provider: Some(false),
        work_done_progress_options: Default::default(),
    })
}

/// The broadest `only` kind that selects [`FIX_ALL_WITH_PLACEHOLDERS`].
const PLACEHOLDERS_PARENT: &str = "source.compact-lint";

/// Whether `kind` falls under `only`. The placeholder fix-all needs its own kind or
/// `source.compact-lint`, so a client applying every `source` action on save never writes
/// placeholders.
fn requested(only: Option<&[CodeActionKind]>, kind: &CodeActionKind) -> bool {
    only.is_none_or(|only| {
        only.iter().any(|wanted| {
            let under = kind
                .as_str()
                .strip_prefix(wanted.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
            under
                && (*kind != FIX_ALL_WITH_PLACEHOLDERS
                    || wanted.as_str().starts_with(PLACEHOLDERS_PARENT))
        })
    })
}

/// Whether `diagnostic` is the one published for `finding`. Findings of one rule can share
/// a range, such as two missing tags on one declaration, so the message tells them apart.
fn reports(diagnostic: &Diagnostic, finding: &Finding, positions: &PositionMap<'_>) -> bool {
    diagnostic.code == Some(NumberOrString::String(finding.rule.as_str().to_owned()))
        && diagnostic.range == positions.span(finding.span)
        && diagnostic.message == lint::message(finding)
}

fn workspace_edit(
    uri: &Uri,
    positions: &PositionMap<'_>,
    replacements: &[Replacement],
) -> WorkspaceEdit {
    let edits = replacements
        .iter()
        .map(|replacement| TextEdit {
            range: positions.byte_range(&replacement.range),
            new_text: replacement.text.clone(),
        })
        .collect();
    WorkspaceEdit {
        changes: Some(HashMap::from([(uri.clone(), edits)])),
        ..Default::default()
    }
}

impl CompactLanguageServer {
    pub(super) async fn handle_code_action(
        &self,
        params: CodeActionParams,
    ) -> Result<Option<CodeActionResponse>> {
        let uri = params.text_document.uri;
        let Some((content, rope)) = self
            .documents
            .get(&uri.to_string())
            .map(|doc| (doc.content.to_string(), doc.content.clone()))
        else {
            return Ok(None);
        };
        let Some(target) = self.lint_target(&uri).await else {
            return Ok(None);
        };
        let only = params.context.only.as_deref();
        let positions = PositionMap::new(&content, &rope);
        let mut actions = Vec::new();

        let lint_diagnostics: Vec<&Diagnostic> = params
            .context
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.source.as_deref() == Some(SOURCE))
            .collect();
        if requested(only, &CodeActionKind::QUICKFIX) && !lint_diagnostics.is_empty() {
            let findings = self.lint.findings(&target, &content, |finding| {
                lint_diagnostics
                    .iter()
                    .any(|diagnostic| reports(diagnostic, finding, &positions))
            });
            for diagnostic in lint_diagnostics {
                let matched = findings
                    .iter()
                    .find(|finding| reports(diagnostic, finding, &positions));
                let Some(fix) = matched.and_then(|finding| finding.fix.as_ref()) else {
                    continue;
                };
                actions.push(CodeAction {
                    title: fix.title.clone(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![diagnostic.clone()]),
                    edit: Some(workspace_edit(&uri, &positions, &fix.replacements)),
                    is_preferred: Some(fix.safe),
                    ..Default::default()
                });
            }
        }

        for (kind, safe_only, title) in [
            (FIX_ALL, true, "Fix all safe compact-lint problems"),
            (
                FIX_ALL_WITH_PLACEHOLDERS,
                false,
                "Fix all compact-lint problems, inserting placeholders",
            ),
        ] {
            if !requested(only, &kind) {
                continue;
            }
            match self.lint.fix_all(&target, &content, safe_only) {
                Ok(replacements) if replacements.is_empty() => {}
                Ok(replacements) => actions.push(CodeAction {
                    title: title.to_owned(),
                    kind: Some(kind),
                    edit: Some(workspace_edit(&uri, &positions, &replacements)),
                    ..Default::default()
                }),
                Err(FixError::Unsafe { .. }) => tracing::info!(
                    "no {} action for {}: the edits would change its declarations",
                    kind.as_str(),
                    target.display().display()
                ),
                Err(error) => tracing::warn!(
                    "no {} action for {}: {error}",
                    kind.as_str(),
                    target.display().display()
                ),
            }
        }

        Ok(Some(
            actions
                .into_iter()
                .map(CodeActionOrCommand::CodeAction)
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parent_kinds_select_fix_all() {
        for only in ["source", "source.fixAll", "source.fixAll.compact-lint"] {
            assert!(
                requested(Some(&[CodeActionKind::from(only.to_owned())]), &FIX_ALL),
                "{only}"
            );
        }
    }

    #[test]
    fn test_only_its_own_parent_selects_the_placeholder_fix_all() {
        let selects = |only: &str| {
            requested(
                Some(&[CodeActionKind::from(only.to_owned())]),
                &FIX_ALL_WITH_PLACEHOLDERS,
            )
        };

        assert!(selects("source.compact-lint"));
        assert!(selects(FIX_ALL_WITH_PLACEHOLDERS.as_str()));
        assert!(!selects("source"));
        assert!(!selects("source.compact"));
    }

    #[test]
    fn test_fix_all_does_not_select_placeholders_or_quickfix() {
        let only = [CodeActionKind::SOURCE_FIX_ALL];

        assert!(!requested(Some(&only), &FIX_ALL_WITH_PLACEHOLDERS));
        assert!(!requested(Some(&only), &CodeActionKind::QUICKFIX));
    }

    #[test]
    fn test_a_shared_prefix_is_not_a_parent_kind() {
        let only = [CodeActionKind::from("source.fix".to_owned())];

        assert!(!requested(Some(&only), &FIX_ALL));
    }

    #[test]
    fn test_no_only_selects_every_kind() {
        assert!(requested(None, &FIX_ALL));
        assert!(requested(None, &CodeActionKind::QUICKFIX));
    }
}
