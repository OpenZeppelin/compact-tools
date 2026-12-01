//! Per-document diagnostics, one independent layer per producer.
//!
//! Each producer replaces only its own layer, so a keystroke that recomputes
//! syntax keeps the last compiler and lint results until those producers run
//! again. A publish always sends the merge of every layer.

use std::sync::atomic::{AtomicU64, Ordering};

use dashmap::DashMap;
use lsp_types::Diagnostic;

/// A diagnostics producer. Declaration order is the merge order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticLayer {
    Syntax,
    Compiler,
    Lint,
}

impl DiagnosticLayer {
    const COUNT: usize = 3;

    fn index(self) -> usize {
        match self {
            Self::Syntax => 0,
            Self::Compiler => 1,
            Self::Lint => 2,
        }
    }
}

/// The merged diagnostics for one document, ready to publish.
#[derive(Debug, Clone, PartialEq)]
pub struct MergedDiagnostics {
    /// Syntax, then compiler, then lint.
    pub diagnostics: Vec<Diagnostic>,
    /// The newest document version any layer was computed for; `None` when no
    /// layer carries one (a file that is not open).
    pub version: Option<i32>,
    /// Store-wide counter value of the last accepted replace for this document.
    pub(super) generation: u64,
}

#[derive(Debug, Default)]
struct Layer {
    version: Option<i32>,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Default)]
struct DocumentDiagnostics {
    layers: [Layer; DiagnosticLayer::COUNT],
    generation: u64,
}

impl DocumentDiagnostics {
    fn merged(&self) -> MergedDiagnostics {
        MergedDiagnostics {
            diagnostics: self
                .layers
                .iter()
                .flat_map(|layer| layer.diagnostics.iter().cloned())
                .collect(),
            version: self.layers.iter().filter_map(|layer| layer.version).max(),
            generation: self.generation,
        }
    }
}

/// Diagnostics for every document the server has published to, keyed by the
/// URI string the publish uses.
#[derive(Debug, Default)]
pub struct DiagnosticStore {
    entries: DashMap<String, DocumentDiagnostics>,
    generation: AtomicU64,
}

impl DiagnosticStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace one layer for `uri` and return the merge to publish.
    ///
    /// Returns `None`, leaving the layer untouched, when `version` is older
    /// than the version that layer already holds, or is `None` (a closed
    /// file's result) while the layer holds a version.
    pub fn replace(
        &self,
        uri: &str,
        layer: DiagnosticLayer,
        version: Option<i32>,
        diagnostics: Vec<Diagnostic>,
    ) -> Option<MergedDiagnostics> {
        let mut entry = self.entries.entry(uri.to_string()).or_default();
        let slot = &mut entry.layers[layer.index()];
        let stale = match (version, slot.version) {
            (Some(incoming), Some(held)) => incoming < held,
            (None, Some(_)) => true,
            (_, None) => false,
        };
        if stale {
            return None;
        }
        *slot = Layer {
            version,
            diagnostics,
        };
        entry.generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        Some(entry.merged())
    }

    /// The current merge for `uri`, if any layer was ever set.
    pub fn merged(&self, uri: &str) -> Option<MergedDiagnostics> {
        self.entries.get(uri).map(|entry| entry.merged())
    }

    /// Forget every layer for `uri`.
    pub fn remove(&self, uri: &str) {
        self.entries.remove(uri);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "file:///tmp/main.compact";

    fn diagnostic(source: &str, message: &str) -> Diagnostic {
        Diagnostic {
            source: Some(source.to_string()),
            message: message.to_string(),
            ..Default::default()
        }
    }

    fn messages(merged: &MergedDiagnostics) -> Vec<&str> {
        merged
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect()
    }

    #[test]
    fn test_merge_orders_syntax_compiler_lint() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Lint,
            Some(1),
            vec![diagnostic("compact-lint", "lint")],
        );
        store.replace(
            URI,
            DiagnosticLayer::Compiler,
            Some(1),
            vec![diagnostic("compactc", "compiler")],
        );
        let merged = store
            .replace(
                URI,
                DiagnosticLayer::Syntax,
                Some(1),
                vec![diagnostic("compact-syntax", "syntax")],
            )
            .expect("same version applies");

        assert_eq!(messages(&merged), ["syntax", "compiler", "lint"]);
        assert_eq!(merged.version, Some(1));
    }

    #[test]
    fn test_syntax_replace_keeps_lint_layer() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Lint,
            Some(1),
            vec![diagnostic("compact-lint", "lint")],
        );
        store.replace(
            URI,
            DiagnosticLayer::Syntax,
            Some(1),
            vec![diagnostic("compact-syntax", "old syntax")],
        );

        let merged = store
            .replace(
                URI,
                DiagnosticLayer::Syntax,
                Some(2),
                vec![diagnostic("compact-syntax", "new syntax")],
            )
            .expect("newer version applies");

        assert_eq!(messages(&merged), ["new syntax", "lint"]);
    }

    #[test]
    fn test_syntax_replace_keeps_stale_compiler_layer() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Compiler,
            Some(1),
            vec![diagnostic("compactc", "compiler")],
        );

        let merged = store
            .replace(URI, DiagnosticLayer::Syntax, Some(2), Vec::new())
            .expect("newer version applies");

        assert_eq!(messages(&merged), ["compiler"]);
        assert_eq!(merged.version, Some(2));
    }

    #[test]
    fn test_compiler_replace_leaves_syntax_layer() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Syntax,
            Some(3),
            vec![diagnostic("compact-syntax", "syntax")],
        );

        let merged = store
            .replace(
                URI,
                DiagnosticLayer::Compiler,
                Some(2),
                vec![diagnostic("compactc", "compiler")],
            )
            .expect("compiler layer had no version yet");

        assert_eq!(messages(&merged), ["syntax", "compiler"]);
        assert_eq!(merged.version, Some(3));
    }

    #[test]
    fn test_older_version_is_discarded() {
        let store = DiagnosticStore::new();
        let current = store
            .replace(
                URI,
                DiagnosticLayer::Syntax,
                Some(5),
                vec![diagnostic("compact-syntax", "current")],
            )
            .expect("first replace applies");

        let stale = store.replace(
            URI,
            DiagnosticLayer::Syntax,
            Some(4),
            vec![diagnostic("compact-syntax", "stale")],
        );

        assert_eq!(stale, None);
        assert_eq!(store.merged(URI), Some(current));
    }

    #[test]
    fn test_unversioned_replace_applies_and_publishes_no_version() {
        let store = DiagnosticStore::new();
        let merged = store
            .replace(
                URI,
                DiagnosticLayer::Compiler,
                None,
                vec![diagnostic("compactc", "compiler")],
            )
            .expect("unversioned replace applies");

        assert_eq!(merged.version, None);
        assert_eq!(messages(&merged), ["compiler"]);
    }

    #[test]
    fn test_unversioned_replace_never_overwrites_a_versioned_layer() {
        let store = DiagnosticStore::new();
        let current = store
            .replace(
                URI,
                DiagnosticLayer::Compiler,
                Some(1),
                vec![diagnostic("compactc", "buffer")],
            )
            .expect("first replace applies");

        let disk = store.replace(
            URI,
            DiagnosticLayer::Compiler,
            None,
            vec![diagnostic("compactc", "disk")],
        );

        assert_eq!(disk, None);
        assert_eq!(store.merged(URI), Some(current));
    }

    #[test]
    fn test_generation_advances_only_on_applied_replace() {
        let store = DiagnosticStore::new();
        let first = store
            .replace(URI, DiagnosticLayer::Syntax, Some(2), Vec::new())
            .expect("first replace applies");
        assert!(
            store
                .replace(URI, DiagnosticLayer::Syntax, Some(1), Vec::new())
                .is_none()
        );
        assert_eq!(
            store.merged(URI).map(|m| m.generation),
            Some(first.generation)
        );

        let second = store
            .replace(URI, DiagnosticLayer::Compiler, Some(2), Vec::new())
            .expect("other layer applies");
        assert!(second.generation > first.generation);
    }

    #[test]
    fn test_a_stale_layer_update_leaves_every_layer_as_it_was() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Syntax,
            Some(3),
            vec![diagnostic("compact-syntax", "syntax")],
        );
        store.replace(
            URI,
            DiagnosticLayer::Compiler,
            Some(2),
            vec![diagnostic("compactc", "compiler")],
        );
        let current = store
            .replace(
                URI,
                DiagnosticLayer::Lint,
                Some(3),
                vec![diagnostic("compact-lint", "lint")],
            )
            .expect("first lint replace applies");

        let stale = store.replace(
            URI,
            DiagnosticLayer::Lint,
            Some(2),
            vec![diagnostic("compact-lint", "stale lint")],
        );

        assert_eq!(stale, None);
        assert_eq!(store.merged(URI), Some(current));
    }

    #[test]
    fn test_same_version_replace_applies() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Lint,
            Some(4),
            vec![diagnostic("compact-lint", "first")],
        );

        let merged = store
            .replace(
                URI,
                DiagnosticLayer::Lint,
                Some(4),
                vec![diagnostic("compact-lint", "second")],
            )
            .expect("an equal version applies");

        assert_eq!(messages(&merged), ["second"]);
    }

    #[test]
    fn test_remove_drops_every_layer() {
        let store = DiagnosticStore::new();
        store.replace(
            URI,
            DiagnosticLayer::Lint,
            Some(7),
            vec![diagnostic("compact-lint", "lint")],
        );
        store.remove(URI);

        assert_eq!(store.merged(URI), None);
        let merged = store
            .replace(URI, DiagnosticLayer::Syntax, Some(1), Vec::new())
            .expect("a dropped entry accepts any version");
        assert!(merged.diagnostics.is_empty());
        assert_eq!(merged.version, Some(1));
    }
}
