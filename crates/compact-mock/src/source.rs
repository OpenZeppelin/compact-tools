//! One Compact file, parsed with `compact-tree-sitter` into the declarations the
//! generator reads.

use std::ops::Range;
use std::path::{Path, PathBuf};

use compact_tree_sitter::kinds::{self, field};
use tree_sitter::{Node, Parser};

use crate::params::{self, RawParam};

/// A parsed file.
#[derive(Clone, Debug)]
pub struct SourceFile {
    /// Absolute and lexically normalized.
    pub path: PathBuf,
    /// The first top-level `pragma` declaration, verbatim.
    pub pragma: Option<String>,
    /// Top-level module declarations found.
    pub module_count: usize,
    /// The first top-level module.
    pub module: Option<Module>,
    /// Whether a top-level `constructor` is declared.
    pub has_constructor: bool,
    /// Top-level `export circuit` names, in source order (a fragment's exports).
    pub exported_circuits: Vec<String>,
    /// Top-level `witness` names (a fragment's witnesses).
    pub witnesses: Vec<String>,
    /// Top-level imports (a fragment's imports).
    pub imports: Vec<Import>,
}

/// A 1-based line and column (in characters).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// A name with the position it is written at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub at: Position,
}

#[derive(Clone, Debug)]
pub struct Module {
    pub name: String,
    /// Where the module's name is written.
    pub at: Position,
    pub generics: Vec<GenericParam>,
    /// Imports inside the module body, in source order.
    pub imports: Vec<Import>,
    /// Declarations inside the module body, in source order.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericParam {
    pub name: String,
    /// `#n`: a size parameter.
    pub numeric: bool,
}

#[derive(Clone, Debug)]
pub struct Import {
    /// Empty for a whole-module import.
    pub selection: Vec<ImportElement>,
    pub target: ImportTarget,
    /// The `<...>` text, whitespace-collapsed.
    pub generic_args: Option<String>,
    pub prefix: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportTarget {
    /// `import CompactStandardLibrary;`
    Library(String),
    /// A path string, unquoted.
    Path(String),
}

#[derive(Clone, Debug)]
pub struct ImportElement {
    pub name: String,
    pub alias: Option<String>,
}

impl ImportElement {
    /// The name the importing module uses.
    #[must_use]
    pub fn local(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }

    /// The element as written: `name` or `name as alias`.
    #[must_use]
    pub fn spelled(&self) -> String {
        match &self.alias {
            Some(alias) => format!("{} as {alias}", self.name),
            None => self.name.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    Circuit(Circuit),
    Witness(Witness),
    Ledger(Ledger),
    Type(TypeDecl),
    Contract(Contract),
    /// `export { a, b }` inside the module.
    ExportList(Vec<Named>),
}

impl Item {
    /// The declared name; an export list declares none.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Circuit(circuit) => Some(&circuit.name),
            Self::Witness(witness) => Some(&witness.name),
            Self::Ledger(ledger) => Some(&ledger.name),
            Self::Type(decl) => Some(&decl.name),
            Self::Contract(contract) => Some(&contract.name),
            Self::ExportList(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Circuit {
    pub name: String,
    /// Where the circuit's name is written.
    pub at: Position,
    pub exported: bool,
    pub pure: bool,
    pub generics: Vec<GenericParam>,
    pub params: Vec<RawParam>,
    /// Return type, whitespace-collapsed.
    pub ret: String,
}

/// `contract Name { circuit ...; }`: an interface.
#[derive(Clone, Debug)]
pub struct Contract {
    pub name: String,
    pub exported: bool,
    /// The circuits its body declares, in order.
    pub circuits: Vec<ContractCircuit>,
}

/// One circuit of a contract body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractCircuit {
    pub name: String,
    /// The parameter types as written, whitespace-collapsed; `None` for a generic circuit
    /// or a list that does not split.
    pub params: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct Witness {
    pub name: String,
    pub exported: bool,
}

#[derive(Clone, Debug)]
pub struct Ledger {
    pub name: String,
    pub exported: bool,
    pub sealed: bool,
    pub ty: String,
}

#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: String,
    pub exported: bool,
    pub kind: TypeKind,
    pub generics: Vec<GenericParam>,
    /// A struct's field types, whitespace-collapsed; empty for an enum or alias.
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeKind {
    Struct,
    Enum,
    /// `type X = rhs;`, or `new type X = rhs;` when `nominal`.
    Alias {
        rhs: String,
        nominal: bool,
    },
}

/// Why a file did not parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseFailure {
    /// The bundled grammar does not load, or tree-sitter returned no tree.
    NoTree,
    /// 1-based line and column of the first defect.
    At { line: usize, column: usize },
}

/// Parses `text` read from `path`.
/// # Errors
/// Returns the first `ERROR` or `MISSING` node outside a circuit or constructor body, or
/// the first malformed parameter list.
pub fn parse(path: &Path, text: &str) -> Result<SourceFile, ParseFailure> {
    let mut parser = Parser::new();
    parser
        .set_language(&compact_tree_sitter::LANGUAGE.into())
        .map_err(|_| ParseFailure::NoTree)?;
    let tree = parser.parse(text, None).ok_or(ParseFailure::NoTree)?;
    let root = tree.root_node();
    // A defect reaching a comment whose closer the grammar skips is taken as its effect.
    let defect = first_defect(root);
    let failure = match (defect, kinds::first_unsupported_closer(text)) {
        (Some(node), Some(closer)) if node.end_byte() <= closer.opener => Some(node.start_byte()),
        (_, Some(closer)) => Some(closer.closer),
        (defect, None) => defect.map(|node| node.start_byte()),
    };
    if let Some(offset) = failure {
        return Err(position(text, offset));
    }

    let mut file = SourceFile {
        path: path.to_owned(),
        pragma: None,
        module_count: 0,
        module: None,
        has_constructor: false,
        exported_circuits: Vec::new(),
        witnesses: Vec::new(),
        imports: Vec::new(),
    };
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        match node.kind() {
            kinds::PRAGMA if file.pragma.is_none() => {
                file.pragma = Some(slice(node, text).to_owned());
            }
            kinds::CONSTRUCTOR => file.has_constructor = true,
            kinds::WITNESS => file.witnesses.push(name_text(node, text)),
            kinds::IMPORT => file.imports.push(import(node, text)),
            kinds::CIRCUIT if has_child(node, kinds::EXPORT) => {
                file.exported_circuits.push(name_text(node, text));
            }
            kinds::MODULE => {
                file.module_count += 1;
                if file.module.is_none() {
                    file.module = Some(module(node, text)?);
                }
            }
            _ => {}
        }
    }
    Ok(file)
}

/// The first `ERROR` or `MISSING` node outside circuit and constructor bodies. A body
/// defect leaves every signature intact and is the compiler's to report. A cursor walk, so
/// nesting depth costs no stack.
fn first_defect(root: Node<'_>) -> Option<Node<'_>> {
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

/// 1-based line and column (in characters) of a byte offset.
fn position(text: &str, offset: usize) -> ParseFailure {
    let at = position_of(text, offset);
    ParseFailure::At {
        line: at.line,
        column: at.column,
    }
}

/// 1-based line and column (in characters) of a byte offset.
fn position_of(text: &str, offset: usize) -> Position {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let column = before[line_start..].chars().count() + 1;
    Position { line, column }
}

/// The node holding a declaration's name.
fn name_node(node: Node<'_>) -> Option<Node<'_>> {
    kinds::name_field(node.kind()).and_then(|field| node.child_by_field_name(field))
}

/// A declaration's name, or empty for a kind without one.
fn name_text(node: Node<'_>, text: &str) -> String {
    name_node(node)
        .map(|name| slice(name, text).to_owned())
        .unwrap_or_default()
}

/// Where a declaration's name starts.
fn name_position(node: Node<'_>, text: &str) -> Position {
    name_node(node).map_or_else(Position::default, |name| {
        position_of(text, name.start_byte())
    })
}

fn module(node: Node<'_>, text: &str) -> Result<Module, ParseFailure> {
    let mut module = Module {
        name: name_text(node, text),
        at: name_position(node, text),
        generics: generic_parameters(node, text),
        imports: Vec::new(),
        items: Vec::new(),
    };
    let mut cursor = node.walk();
    for child in node.children_by_field_name(field::MODULE_ELEMENT, &mut cursor) {
        match child.kind() {
            kinds::IMPORT => module.imports.push(import(child, text)),
            kinds::EXPORT_LIST => {
                let mut inner = child.walk();
                let names = child
                    .children_by_field_name(field::ID, &mut inner)
                    .map(|name| Named {
                        name: slice(name, text).to_owned(),
                        at: position_of(text, name.start_byte()),
                    })
                    .collect();
                module.items.push(Item::ExportList(names));
            }
            kinds::CIRCUIT => module.items.push(Item::Circuit(circuit(child, text)?)),
            kinds::WITNESS => module.items.push(Item::Witness(Witness {
                name: name_text(child, text),
                exported: has_child(child, kinds::EXPORT),
            })),
            kinds::LEDGER => module.items.push(Item::Ledger(Ledger {
                name: name_text(child, text),
                exported: has_child(child, kinds::EXPORT),
                sealed: has_child(child, kinds::SEALED),
                ty: type_text(child.child_by_field_name(field::TYPE), text),
            })),
            kinds::STRUCT | kinds::ENUM | kinds::TYPE_ALIAS => {
                module.items.push(Item::Type(type_decl(child, text)));
            }
            kinds::CONTRACT => module.items.push(Item::Contract(Contract {
                name: name_text(child, text),
                exported: has_child(child, kinds::EXPORT),
                circuits: delimited(child, "{", "}")
                    .map(|body| contract_circuits(&blanked(child, body, text)))
                    .unwrap_or_default(),
            })),
            _ => {}
        }
    }
    Ok(module)
}

fn import(node: Node<'_>, text: &str) -> Import {
    let mut selection = Vec::new();
    if let Some(list) = node.child_by_field_name(field::SELECTION) {
        let mut cursor = list.walk();
        for element in list.children_by_field_name(field::ELEMENT, &mut cursor) {
            selection.push(ImportElement {
                name: element
                    .child_by_field_name(field::ID)
                    .map(|name| slice(name, text).to_owned())
                    .unwrap_or_default(),
                alias: element
                    .child_by_field_name(field::ALIAS)
                    .map(|alias| slice(alias, text).to_owned()),
            });
        }
    }
    let generic_args = node
        .child_by_field_name(field::GENERIC_ARGS)
        .map(|args| type_text(Some(args), text));
    let prefix = node
        .child_by_field_name(field::PREFIX)
        .and_then(|prefix| prefix.child_by_field_name(field::ID))
        .map(|name| slice(name, text).to_owned());

    let quoted_path = |name: Node<'_>| {
        name.named_child(0)
            .is_some_and(|path| path.kind() == kinds::FILE)
    };
    let target = match node.child_by_field_name(field::ID) {
        Some(name) if quoted_path(name) => {
            let quoted = slice(name, text);
            let unquoted = quoted.get(1..quoted.len() - 1).unwrap_or_default();
            ImportTarget::Path(unquoted.to_owned())
        }
        Some(name) => ImportTarget::Library(slice(name, text).to_owned()),
        None => ImportTarget::Library(String::new()),
    };
    Import {
        selection,
        target,
        generic_args,
        prefix,
    }
}

fn circuit(node: Node<'_>, text: &str) -> Result<Circuit, ParseFailure> {
    let params = match delimited(node, "(", ")") {
        Some(list) => params::split(&blanked(node, list.clone(), text))
            .map_err(|at| position(text, list.start + at))?,
        None => Vec::new(),
    };
    Ok(Circuit {
        name: name_text(node, text),
        at: name_position(node, text),
        exported: has_child(node, kinds::EXPORT),
        pure: has_child(node, kinds::PURE),
        generics: generic_parameters(node, text),
        params,
        ret: type_text(node.child_by_field_name(field::TYPE), text),
    })
}

/// The circuits a contract body declares: each identifier after a `circuit` word, with
/// the parameter list that follows it.
fn contract_circuits(body: &str) -> Vec<ContractCircuit> {
    let ident = params::is_identifier_continue;
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = body[at..].find("circuit") {
        let start = at + offset;
        at = start + "circuit".len();
        let bounded = !body[..start].ends_with(ident) && !body[at..].starts_with(ident);
        let rest = body[at..].trim_start();
        let name: String = rest.chars().take_while(|ch| ident(*ch)).collect();
        if !bounded || name.is_empty() {
            continue;
        }
        let after = rest[name.len()..].trim_start();
        let params = after.starts_with('(').then_some(()).and_then(|()| {
            let close = closing_paren(after)?;
            params::split(&after[..=close])
                .ok()
                .map(|list| list.into_iter().map(|param| param.ty).collect())
        });
        found.push(ContractCircuit { name, params });
    }
    found
}

/// The byte offset of the `)` that closes the `(` at the start of `text`.
fn closing_paren(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

fn type_decl(node: Node<'_>, text: &str) -> TypeDecl {
    let kind = match node.kind() {
        kinds::STRUCT => TypeKind::Struct,
        kinds::ENUM => TypeKind::Enum,
        _ => TypeKind::Alias {
            rhs: type_text(node.child_by_field_name(field::TYPE), text),
            nominal: has_child(node, "new"),
        },
    };
    let fields = match (&kind, delimited(node, "{", "}")) {
        (TypeKind::Struct, Some(body)) => params::field_types(&blanked(node, body, text)),
        _ => Vec::new(),
    };
    TypeDecl {
        name: name_text(node, text),
        exported: has_child(node, kinds::EXPORT),
        kind,
        generics: generic_parameters(node, text),
        fields,
    }
}

fn generic_parameters(node: Node<'_>, text: &str) -> Vec<GenericParam> {
    let Some(list) = node.child_by_field_name(field::GENERIC_PARAMS) else {
        return Vec::new();
    };
    let mut cursor = list.walk();
    list.children_by_field_name(field::GENERIC_PARAM, &mut cursor)
        .map(|param| {
            let mut inner = param.walk();
            let name = param
                .named_children(&mut inner)
                .find(|child| child.kind() == kinds::TYPE_VARIABLE)
                .map(|name| slice(name, text).to_owned())
                .unwrap_or_default();
            GenericParam {
                name,
                numeric: has_child(param, "#"),
            }
        })
        .collect()
}

/// Whether `node` has a direct child of `kind`, named (`export`) or anonymous (`new`).
fn has_child(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|child| child.kind() == kind)
}

/// The byte range from the first direct `open` token of `node` through the first
/// `close` after it, both included.
fn delimited(node: Node<'_>, open: &str, close: &str) -> Option<Range<usize>> {
    let mut cursor = node.walk();
    let mut children = node.children(&mut cursor).filter(|child| !child.is_named());
    let start = children.find(|child| child.kind() == open)?.start_byte();
    let end = children.find(|child| child.kind() == close)?.end_byte();
    Some(start..end)
}

fn slice<'a>(node: Node<'_>, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

/// The node's text with comments blanked and whitespace collapsed.
fn type_text(node: Option<Node<'_>>, text: &str) -> String {
    node.map(|node| params::collapse(&blanked(node, node.byte_range(), text)))
        .unwrap_or_default()
}

/// The text of `range`, a span inside `node`, with every comment in it replaced by
/// spaces of the same length.
fn blanked(node: Node<'_>, range: Range<usize>, text: &str) -> String {
    let mut out = text[range.clone()].to_owned();
    let mut comments = Vec::new();
    collect_comments(node, &mut comments);
    for (from, to) in comments {
        if from < range.start || to > range.end {
            continue;
        }
        let local = (from - range.start)..(to - range.start);
        let spaces = " ".repeat(local.len());
        out.replace_range(local, &spaces);
    }
    out
}

/// Every comment below `node`, by a cursor walk so nesting depth costs no stack.
fn collect_comments(node: Node<'_>, out: &mut Vec<(usize, usize)>) {
    let mut cursor = node.walk();
    if !cursor.goto_first_child() {
        return;
    }
    loop {
        let child = cursor.node();
        if child.kind() == kinds::COMMENT {
            out.push((child.start_byte(), child.end_byte()));
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() || cursor.node() == node {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{ImportTarget, Item, ParseFailure, TypeKind, parse, position};

    const COMMENTS: &str = include_str!("../tests/fixtures/parser/Comments.compact");

    const MODULE: &str = include_str!("../tests/fixtures/parser/Sample.compact");

    #[test]
    fn every_declaration_kind_is_read() {
        let file = parse(Path::new("/m/Sample.compact"), MODULE).expect("the module parses");
        assert_eq!(
            file.pragma.as_deref(),
            Some("pragma language_version >= 0.28.0;")
        );
        assert_eq!(file.module_count, 1);
        assert!(!file.has_constructor);

        let module = file.module.expect("a module");
        assert_eq!(module.name, "Sample");
        assert_eq!(module.generics.len(), 2);
        assert!(module.generics[0].numeric);
        assert!(!module.generics[1].numeric);

        assert_eq!(module.imports.len(), 3);
        assert_eq!(
            module.imports[0].target,
            ImportTarget::Library("CompactStandardLibrary".to_owned())
        );
        assert_eq!(module.imports[1].selection[1].local(), "Renamed");
        assert_eq!(module.imports[1].selection[1].spelled(), "Other as Renamed");
        assert_eq!(
            module.imports[2].target,
            ImportTarget::Path("./Helper".to_owned())
        );
        assert_eq!(
            module.imports[2].generic_args.as_deref(),
            Some("<Bytes<32>>")
        );
        assert_eq!(module.imports[2].prefix.as_deref(), Some("Helper_"));

        let Item::ExportList(names) = &module.items[0] else {
            panic!("the export list comes first");
        };
        let names: Vec<&str> = names.iter().map(|named| named.name.as_str()).collect();
        assert_eq!(names, ["_shared"]);

        let Item::Type(wide) = &module.items[3] else {
            panic!("the alias is the fourth item");
        };
        assert_eq!(
            wide.kind,
            TypeKind::Alias {
                rhs: "Either<Bytes<32>, ContractAddress>".to_owned(),
                nominal: false
            }
        );
        let Item::Type(tag) = &module.items[4] else {
            panic!("the nominal alias is the fifth item");
        };
        assert!(matches!(tag.kind, TypeKind::Alias { nominal: true, .. }));

        let Item::Ledger(salt) = &module.items[5] else {
            panic!("the sealed ledger is the sixth item");
        };
        assert!(salt.exported && salt.sealed);

        let Item::Circuit(hash) = &module.items[8] else {
            panic!("the pure circuit is the ninth item");
        };
        assert!(hash.exported && hash.pure);
        assert_eq!(hash.generics[0].name, "k");
        assert_eq!(hash.params.len(), 2);
        assert_eq!(hash.params[0].ty, "Vector<k, Field>");
        assert_eq!(hash.ret, "Bytes<32>");

        let Item::Circuit(helper) = &module.items[9] else {
            panic!("the helper is the last item");
        };
        assert!(!helper.exported);
        assert_eq!(helper.params[0].name(), None);
    }

    #[test]
    fn a_contract_circuit_keeps_its_unicode_name_and_parameters() {
        let text = "module M {\n  export contract Bank {\n    circuit dépôt(größe: Uint<64>): [];\n    circuit नमस्ते(ชื่อ: Field): [];\n  }\n}\n";
        let file = parse(Path::new("/m/M.compact"), text).expect("the module parses");

        let Item::Contract(bank) = &file.module.expect("a module").items[0] else {
            panic!("the contract is the first item");
        };
        assert_eq!(bank.circuits[0].name, "dépôt");
        assert_eq!(bank.circuits[1].name, "नमस्ते");
        assert_eq!(bank.circuits[1].params, Some(vec!["Field".to_owned()]));
        assert_eq!(bank.circuits[0].params, Some(vec!["Uint<64>".to_owned()]));
    }

    #[test]
    fn a_syntax_error_reports_its_position() {
        let failure = parse(Path::new("/m/Bad.compact"), "module M {\n  circuit (\n}\n");
        assert!(matches!(failure, Err(ParseFailure::At { line: 2, .. })));
    }

    #[test]
    fn a_cast_to_a_generic_alias_in_a_body_parses() {
        let source = "module CastAlias {\n  export new type Amount<#n> = Uint<n>;\n\n  \
                      export circuit widen(x: Uint<8>): Amount<64> {\n    \
                      return x as Amount<64>;\n  }\n}\n";
        let module = parse(Path::new("/m/CastAlias.compact"), source)
            .expect("a body defect does not refuse the module")
            .module
            .expect("a module");
        let Item::Circuit(widen) = &module.items[1] else {
            panic!("the circuit follows the alias");
        };
        assert_eq!(widen.ret, "Amount<64>");
    }

    #[test]
    fn a_defect_outside_a_body_still_refuses_the_file() {
        let signature = parse(
            Path::new("/m/Signature.compact"),
            "module M {\n  export circuit f(x: ): [] { }\n}\n",
        );
        assert!(
            matches!(signature, Err(ParseFailure::At { line: 2, .. })),
            "{signature:?}"
        );

        let unclosed = parse(
            Path::new("/m/Unclosed.compact"),
            "module M {\n  export circuit f(): [] {\n    return;\n\n  export ledger x: Field;\n}\n",
        );
        assert!(
            matches!(unclosed, Err(ParseFailure::At { .. })),
            "{unclosed:?}"
        );
    }

    #[test]
    fn a_comment_overrunning_a_star_run_closer_reports_the_closer() {
        let failure = parse(
            Path::new("/m/Overrun.compact"),
            "module M {\n  /** a **/\n  export ledger first: Field;\n  /* b */\n}\n",
        );
        assert_eq!(
            failure.err(),
            Some(ParseFailure::At {
                line: 2,
                column: 10
            })
        );

        let top_level = parse(
            Path::new("/m/Overrun.compact"),
            "/** a **/\nexport ledger first: Field;\n/* b */\nexport ledger second: Field;\n",
        );
        assert_eq!(
            top_level.err(),
            Some(ParseFailure::At { line: 1, column: 8 })
        );
    }

    #[test]
    fn a_skipped_closer_with_no_later_closer_reports_the_closer() {
        let failure = parse(
            Path::new("/m/Unclosed.compact"),
            "module M {\n  export circuit f(): [] {\n    /* note **/\n  }\n}\n",
        );
        assert_eq!(
            failure.err(),
            Some(ParseFailure::At {
                line: 3,
                column: 14
            })
        );
    }

    #[test]
    fn a_closer_in_a_string_or_a_line_comment_is_not_an_overrun() {
        let source = "module M {\n  // **/\n  export circuit f(): [] {\n    \
                      assert(true, \"**/\");\n  }\n}\n";
        assert!(parse(Path::new("/m/Quoted.compact"), source).is_ok());
    }

    #[test]
    fn deep_nesting_is_walked_without_recursion() {
        let depth = 2_000;
        let vectors = format!("{}Field{}", "Vector<1, ".repeat(depth), ">".repeat(depth));
        let clean = format!("module M {{\n  /** a ***/\n  export ledger a: {vectors};\n}}\n");
        let broken = format!(
            "module M {{\n  export ledger a: {}Field ;{};\n}}\n",
            "Vector<1, ".repeat(depth),
            ">".repeat(depth)
        );

        let (clean, broken) = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                (
                    parse(Path::new("/m/Deep.compact"), &clean).map(|file| file.module_count),
                    parse(Path::new("/m/Deep.compact"), &broken).map(|file| file.module_count),
                )
            })
            .expect("the thread starts")
            .join()
            .expect("the walk fits a small stack");

        assert_eq!(clean, Ok(1));
        assert!(
            matches!(broken, Err(ParseFailure::At { line: 2, .. })),
            "{broken:?}"
        );
    }

    #[test]
    fn modules_and_constructors_are_counted() {
        let file = parse(
            Path::new("/m/Two.compact"),
            "module A { }\nmodule B { }\nconstructor() { }\n",
        )
        .expect("the file parses");
        assert_eq!(file.module_count, 2);
        assert!(file.has_constructor);
        assert!(file.pragma.is_none());
    }

    #[test]
    fn comments_are_blanked_in_every_type_text_and_the_first_pragma_is_verbatim() {
        let file = parse(Path::new("/m/Comments.compact"), COMMENTS).expect("the module parses");
        assert_eq!(
            file.pragma.as_deref(),
            Some("pragma language_version   >=   0.28.0;")
        );
        let module = file.module.expect("a module");
        assert_eq!(
            module.imports[1].generic_args.as_deref(),
            Some("<Bytes< 32>>")
        );
        let mut texts = Vec::new();
        for item in &module.items {
            match item {
                Item::Ledger(ledger) => texts.push(ledger.ty.clone()),
                Item::Type(decl) => {
                    if let TypeKind::Alias { rhs, .. } = &decl.kind {
                        texts.push(rhs.clone());
                    }
                }
                Item::Circuit(circuit) => {
                    texts.extend(circuit.params.iter().map(|param| param.ty.clone()));
                    texts.push(circuit.ret.clone());
                }
                _ => {}
            }
        }
        assert_eq!(
            texts,
            [
                "Map< Uint<64>, Bytes<32> >",
                "Either< Field, Uint<8>>",
                "Field",
                "Opaque<\"x  y\">",
                "Either< Field, Uint<8> >",
            ]
        );
    }

    #[test]
    fn export_flags_and_type_kinds_are_read_per_declaration() {
        let module = parse(Path::new("/m/Comments.compact"), COMMENTS)
            .expect("the module parses")
            .module
            .expect("a module");
        let flags: Vec<(String, bool)> = module
            .items
            .iter()
            .filter_map(|item| {
                let exported = match item {
                    Item::Witness(witness) => witness.exported,
                    Item::Type(decl) => decl.exported,
                    _ => return None,
                };
                Some((item.name()?.to_owned(), exported))
            })
            .collect();
        assert_eq!(
            flags,
            [
                ("Pair".to_owned(), true),
                ("wit_seed".to_owned(), true),
                ("wit_hidden".to_owned(), false),
                ("Mode".to_owned(), true),
                ("Hidden".to_owned(), false),
            ]
        );
        let kinds: Vec<&TypeKind> = module
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Type(decl) => Some(&decl.kind),
                _ => None,
            })
            .collect();
        assert!(matches!(kinds[1], TypeKind::Enum));
        assert!(matches!(kinds[2], TypeKind::Struct));
    }

    #[test]
    fn a_struct_keeps_its_type_parameters_and_field_types_without_comments() {
        let module = parse(
            Path::new("/m/Box.compact"),
            "module M {\n  struct Box<T> { a: T; /* b: Wrong; */ c: Maybe<Who>; }\n}\n",
        )
        .expect("the module parses")
        .module
        .expect("a module");
        let Item::Type(boxed) = &module.items[0] else {
            panic!("the struct is the only item");
        };
        assert_eq!(boxed.generics[0].name, "T");
        assert_eq!(boxed.fields, ["T", "Maybe<Who>"]);
    }

    #[test]
    fn a_crlf_module_parses_like_its_lf_copy() {
        let lf = parse(Path::new("/m/Sample.compact"), MODULE).expect("LF parses");
        let crlf = parse(
            Path::new("/m/Sample.compact"),
            &MODULE.replace('\n', "\r\n"),
        )
        .expect("CRLF parses");
        assert_eq!(lf.pragma, crlf.pragma);
        assert_eq!(format!("{:?}", lf.module), format!("{:?}", crlf.module));
    }

    #[test]
    fn a_parse_position_counts_lines_and_characters_from_one() {
        assert_eq!(
            position("\u{e9} x", 3),
            ParseFailure::At { line: 1, column: 3 }
        );
        assert_eq!(
            position("a\n\u{1f642}b", 6),
            ParseFailure::At { line: 2, column: 2 }
        );
        assert_eq!(position("ab", 99), ParseFailure::At { line: 1, column: 3 });
    }

    #[test]
    fn a_missing_token_is_a_parse_error() {
        let failure = parse(
            Path::new("/m/Missing.compact"),
            "module M {\n  export ledger x: Field\n}\n",
        );
        assert!(
            matches!(failure, Err(ParseFailure::At { .. })),
            "{failure:?}"
        );
    }
}
