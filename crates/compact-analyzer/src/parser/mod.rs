//! Tree-sitter parser wrapper for Compact language.
//!
//! Provides parsing capabilities for:
//! - Document symbols (outline view)
//! - Folding ranges
//! - Hover information
//! - Go to definition
//! - Signature help
//! - Completion symbols
//! - Imports extraction
//! - Syntax errors
//! - Semantic tokens
//! - Find references

mod completion;
mod definition;
mod hover;
mod imports;
mod member;
mod references;
mod resolution;
mod signature;
mod symbols;
mod syntax;
mod tokens;
mod types;

pub use syntax::is_builtin_type;
pub use types::*;

use lsp_types::{DocumentSymbol, FoldingRange, FoldingRangeKind, Position, Range, SymbolKind};
use tree_sitter::{Node, Parser, Tree};

/// Parser engine wrapping compact-tree-sitter.
pub struct ParserEngine {
    parser: Parser,
    /// Source of the most recent [`ParserEngine::parse`].
    ///
    /// tree-sitter reports byte columns while LSP positions are UTF-16 code
    /// units, so every emitted range is translated through this text (with the
    /// line index below) to convert byte offsets back to UTF-16 columns.
    source: String,
    /// Byte offset of the start of each line in `source` (the last entry is
    /// the character after the final newline).
    line_starts: Vec<usize>,
}

impl ParserEngine {
    /// Create a new parser engine.
    pub fn new() -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&compact_tree_sitter::LANGUAGE.into())
            .expect("Failed to load Compact grammar");
        Self {
            parser,
            source: String::new(),
            line_starts: vec![0],
        }
    }

    /// Parse source code and return the syntax tree, or `None` when the tree is deeper
    /// than [`MAX_TREE_DEPTH`].
    pub fn parse(&mut self, source: &str) -> Option<Tree> {
        let tree = self.parse_tree(source)?;
        (tree_depth(&tree) <= MAX_TREE_DEPTH).then_some(tree)
    }

    fn parse_tree(&mut self, source: &str) -> Option<Tree> {
        self.source.clear();
        self.source.push_str(source);
        self.line_starts.clear();
        self.line_starts.push(0);
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                self.line_starts.push(index + 1);
            }
        }
        self.parser.parse(source, None)
    }
}

/// Deepest tree the analyses accept. They walk the tree recursively, and this depth
/// keeps a debug build inside a 2 MB stack; real sources stay under depth 40. Every
/// analysis returns an empty result for a deeper tree.
pub const MAX_TREE_DEPTH: usize = 200;

/// Node depth of the deepest leaf, measured with a cursor so it costs no stack.
fn tree_depth(tree: &Tree) -> usize {
    let mut cursor = tree.walk();
    let mut depth = 0;
    let mut deepest = 0;
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            deepest = deepest.max(depth);
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return deepest;
            }
            depth -= 1;
        }
    }
}

impl Default for ParserEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod fuzz_tests;

#[cfg(test)]
mod tests;
