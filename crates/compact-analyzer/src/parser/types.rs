//! Type definitions for the parser module.

use lsp_types::Range;

/// Hover information result.
#[derive(Debug, Clone)]
pub struct HoverInfo {
    /// The content to display (markdown).
    pub content: String,
    /// The range of the hovered element.
    pub range: Option<Range>,
}

/// Definition location result.
#[derive(Debug, Clone)]
pub struct DefinitionLocation {
    /// The range where the definition is located.
    pub range: Range,
    /// The range of just the symbol name (for selection).
    pub selection_range: Range,
}

/// Parameter information for signature help.
#[derive(Debug, Clone)]
pub struct ParameterInfo {
    /// Parameter label (e.g., "a: Field").
    pub label: String,
}

/// Signature information result.
#[derive(Debug, Clone)]
pub struct SignatureInfo {
    /// The full signature label (e.g., "circuit add(a: Field, b: Field): Field").
    pub label: String,
    /// Documentation for the signature.
    pub documentation: Option<String>,
    /// Parameters with their labels.
    pub parameters: Vec<ParameterInfo>,
    /// The index of the active parameter (0-based).
    pub active_parameter: u32,
}

/// Symbol kind for completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionSymbolKind {
    Function,
    Struct,
    Enum,
    Variable,
    Module,
    Contract,
}

/// Location of a symbol in the source code.
#[derive(Debug, Clone)]
pub struct SymbolLocation {
    /// Start line (0-based).
    pub start_line: u32,
    /// Start character (0-based).
    pub start_char: u32,
    /// End line (0-based).
    pub end_line: u32,
    /// End character (0-based).
    pub end_char: u32,
}

/// A symbol for completion.
#[derive(Debug, Clone)]
pub struct CompletionSymbol {
    /// The symbol name.
    pub name: String,
    /// The kind of symbol.
    pub kind: CompletionSymbolKind,
    /// Detail text (e.g., "(a: Field, b: Field): Field").
    pub detail: Option<String>,
    /// Location of the symbol definition.
    pub location: Option<SymbolLocation>,
    /// Documentation for the symbol.
    pub documentation: Option<String>,
}

/// Information about an import statement.
#[derive(Debug, Clone)]
pub struct ImportInfo {
    /// The import path (e.g., "../utils/Utils" or "CompactStandardLibrary").
    pub path: String,
    /// True if this is a file import (quoted path), false if it's an identifier import.
    pub is_file: bool,
    /// The prefix for imported symbols (e.g., "Utils_").
    pub prefix: Option<String>,
    /// Selective import elements `import { A as B, C } from "./mod"` →
    /// `[("A", Some("B")), ("C", None)]`. Empty for non-selective imports.
    pub elements: Vec<(String, Option<String>)>,
}

/// A file import or include, with the token ranges a rename edits.
#[derive(Debug, Clone, PartialEq)]
pub struct FileEdge {
    /// The quoted path, without its quotes.
    pub path: String,
    /// `include "path";`: every declaration of the file is visible, unprefixed.
    pub include: bool,
    /// The import prefix, or `""`.
    pub prefix: String,
    /// The selected elements; empty for a plain or prefixed import and for an include.
    pub elements: Vec<ImportedElement>,
}

/// One element of a selective import: `name` or `name as alias`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedElement {
    /// The exported name.
    pub name: String,
    /// The range of the exported name token.
    pub name_range: Range,
    /// The local alias and the range of its token.
    pub alias: Option<(String, Range)>,
}

/// A syntax error detected by tree-sitter parsing.
#[derive(Debug, Clone)]
pub struct SyntaxError {
    /// The error message.
    pub message: String,
    /// The range where the error occurred.
    pub range: Range,
}

/// A semantic token for syntax highlighting.
#[derive(Debug, Clone)]
pub struct SemanticToken {
    /// The range of the token.
    pub range: Range,
    /// The type of the token.
    pub token_type: SemanticTokenType,
    /// Modifiers for the token.
    pub modifiers: Vec<SemanticTokenModifier>,
}

/// Semantic token types for syntax highlighting.
/// Order matters - these are indices into the LSP legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SemanticTokenType {
    Function = 0,
    Type = 1,
    Struct = 2,
    Enum = 3,
    EnumMember = 4,
    Parameter = 5,
    Property = 6,
    Variable = 7,
    Namespace = 8,
    TypeParameter = 9,
    Keyword = 10,
}

/// Semantic token modifiers for syntax highlighting.
/// These are bit flags (1 << modifier_index).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SemanticTokenModifier {
    Declaration = 0,
    Readonly = 1,
    DefaultLibrary = 2,
}

/// The base expression of a member access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberBase {
    /// A dotted identifier path, root first (`w.token` → ["w", "token"]).
    Path(Vec<String>),
    /// A call to a circuit/function (`make()`, `id<Uint<64>>(token)`),
    /// carrying the argument expressions and any explicit type arguments
    /// written between `<` and `>` (`id<Uint<64>>` → `["Uint<64>"]`).
    Call {
        callee: String,
        args: Vec<MemberBase>,
        type_args: Vec<String>,
    },
    /// A method call on a receiver (`factory.create()`, `map.lookup(k)`).
    MethodCall(Box<MemberBase>, String),
    /// Field access on a non-path receiver (`list.head().value`, `arr[i].field`).
    Access(Box<MemberBase>, String),
    /// An index access (`arr[i]` → container `arr`).
    Index(Box<MemberBase>),
    /// A base we don't model.
    Other,
}

/// Context from a member access expression (e.g., `round.increment`).
#[derive(Debug, Clone)]
pub struct MemberAccessContext {
    /// The base expression as written (e.g., "round", "w.token", "make()").
    pub base_name: String,
    /// The structured base expression.
    pub base: MemberBase,
    /// The member identifier name (e.g., "increment").
    pub member_name: String,
    /// The range of the member identifier.
    pub member_range: Range,
}

/// A reference location for Find References.
#[derive(Debug, Clone)]
pub struct ReferenceLocation {
    /// The range of the reference.
    pub range: Range,
    /// True if this is the definition site, false if it's a usage.
    pub is_definition: bool,
}

/// Whether a type member is a struct field or an enum variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeMemberKind {
    /// A field declared in a `struct`.
    Field,
    /// A variant declared in an `enum`.
    Variant,
}

/// A callable's declared signature (circuit or witness), used to instantiate
/// generic parameters at a call site.
#[derive(Debug, Clone)]
pub struct CallableSignature {
    /// Parameter type texts, in order (`circuit id<T>(x: T)` → `["T"]`).
    pub param_types: Vec<String>,
    /// Generic parameter declaration text (`"<T>"`), empty when not generic.
    pub generic_params: String,
    /// Declared return type text, if any.
    pub return_type: Option<String>,
}

/// A circuit declared by a contract type (`ecdecl`).
#[derive(Debug, Clone)]
pub struct ContractCircuit {
    /// Circuit name.
    pub name: String,
    /// Parameter + return detail, e.g. `(to: Address): Boolean`.
    pub detail: String,
    /// Full signature, e.g. `circuit transfer(to: Address): Boolean`.
    pub signature: String,
    /// Documentation from a preceding doc comment, if any.
    pub documentation: Option<String>,
    /// Range of the whole `ecdecl_circuit`.
    pub location: SymbolLocation,
    /// Range of just the circuit name (`id`), for references/rename.
    pub name_location: SymbolLocation,
}

/// A contract type: `contract Name { circuit …; }`.
#[derive(Debug, Clone)]
pub struct ContractTypeInfo {
    /// Contract type name.
    pub name: String,
    /// Circuits the contract type declares.
    pub circuits: Vec<ContractCircuit>,
    /// Range of the whole `ecdecl`.
    pub location: SymbolLocation,
}
