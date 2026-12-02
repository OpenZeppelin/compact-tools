//! References concerns for the parser engine.

use super::*;

/// What a searched name declares in its defining file, which decides the
/// usage forms collected for it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SymbolKinds {
    is_type: bool,
    is_ledger: bool,
}

impl ParserEngine {
    /// Find all references to a symbol in source code.
    ///
    /// Returns both definition sites and usage sites.
    pub fn find_references(&mut self, source: &str, symbol_name: &str) -> Vec<ReferenceLocation> {
        self.find_references_with(source, symbol_name, SymbolKinds::default())
    }

    /// Like [`Self::find_references`] for a file that imports the symbol:
    /// `symbol_name` is its spelling here, and `declared_name` in
    /// `defining_source` decides whether it is a type or a ledger field.
    pub fn find_imported_references(
        &mut self,
        source: &str,
        symbol_name: &str,
        defining_source: &str,
        declared_name: &str,
    ) -> Vec<ReferenceLocation> {
        let declared = match self.parse(defining_source) {
            Some(tree) => {
                let root = tree.root_node();
                let bytes = defining_source.as_bytes();
                SymbolKinds {
                    is_type: self.declares_type(root, bytes, declared_name),
                    is_ledger: self.declares_ledger(root, bytes, declared_name),
                }
            }
            None => SymbolKinds::default(),
        };
        self.find_references_with(source, symbol_name, declared)
    }

    fn find_references_with(
        &mut self,
        source: &str,
        symbol_name: &str,
        declared: SymbolKinds,
    ) -> Vec<ReferenceLocation> {
        let tree = match self.parse(source) {
            Some(t) => t,
            None => return vec![],
        };

        let root = tree.root_node();
        let source_bytes = source.as_bytes();
        // A name declared as a type can also be the base of a member access
        // (`EnumName.variant`, `StructName.field`); a same-named variable must
        // not be touched, so gate that case on the declaration.
        let kinds = SymbolKinds {
            is_type: declared.is_type || self.declares_type(root, source_bytes, symbol_name),
            is_ledger: declared.is_ledger || self.declares_ledger(root, source_bytes, symbol_name),
        };

        let mut refs = Vec::new();
        self.collect_references(root, source_bytes, symbol_name, kinds, &mut refs);
        refs
    }

    /// Whether `name` is declared as a ledger field in this tree.
    pub(super) fn declares_ledger(&self, node: Node, source: &[u8], name: &str) -> bool {
        if node.kind() == "ldecl"
            && self.get_field_text(node, "name", source).as_deref() == Some(name)
        {
            return true;
        }
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .any(|child| self.declares_ledger(child, source, name))
    }

    /// Whether a parameter or local binding of `name` in the enclosing circuit
    /// or constructor is in scope at `node`.
    pub(super) fn shadowed_locally(&self, node: Node, source: &[u8], name: &str) -> bool {
        let mut scope = node.parent();
        while let Some(current) = scope {
            if matches!(current.kind(), "cdefn" | "lconstructor") {
                let mut bindings = Vec::new();
                self.bindings_in_scope(current, node.start_byte(), source, name, &mut bindings);
                return !bindings.is_empty();
            }
            scope = current.parent();
        }
        false
    }

    /// Whether `source` declares `name` as a circuit, witness, ledger field,
    /// type, contract or module. An import alias is not a declaration.
    pub fn declares(&mut self, source: &str, name: &str) -> bool {
        let Some(tree) = self.parse(source) else {
            return false;
        };
        let mut found = false;
        self.walk_declarations(tree.root_node(), source.as_bytes(), &mut |declared, _| {
            found |= declared == name;
        });
        found
    }

    /// Whether `source` exports `name`: its declaration carries `export`, or an
    /// export list names it.
    pub fn exports(&mut self, source: &str, name: &str) -> bool {
        let Some(tree) = self.parse(source) else {
            return false;
        };
        let bytes = source.as_bytes();
        let mut found = false;
        self.walk_declarations(tree.root_node(), bytes, &mut |declared, node| {
            found |= declared == name && node.child_by_field_name("export").is_some();
        });
        found || self.export_list_names(tree.root_node(), bytes, name)
    }

    /// Call `visit` with the name and node of each declaration under `node`.
    fn walk_declarations(&self, node: Node, source: &[u8], visit: &mut impl FnMut(&str, Node)) {
        let field = match node.kind() {
            "cdefn" | "wdecl" => Some("id"),
            "struct" | "enumdef" | "mdefn" | "type_alias_declaration" | "ecdecl" | "ldecl" => {
                Some("name")
            }
            _ => None,
        };
        if let Some(name) = field.and_then(|field| self.get_field_text(node, field, source)) {
            visit(&name, node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_declarations(child, source, visit);
        }
    }

    fn export_list_names(&self, node: Node, source: &[u8], name: &str) -> bool {
        if node.kind() == "xdecl" {
            let mut cursor = node.walk();
            if node
                .children_by_field_name("id", &mut cursor)
                .any(|id| self.node_text(id, source) == name)
            {
                return true;
            }
        }
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .any(|child| self.export_list_names(child, source, name))
    }

    /// Whether `name` is declared as a type in this tree.
    pub(super) fn declares_type(&self, node: Node, source: &[u8], name: &str) -> bool {
        if matches!(
            node.kind(),
            "struct" | "enumdef" | "mdefn" | "ecdecl" | "type_decl" | "type_alias_declaration"
        ) && self.get_field_text(node, "name", source).as_deref() == Some(name)
        {
            return true;
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if self.declares_type(child, source, name) {
                return true;
            }
        }
        false
    }

    /// Recursively collect references to a symbol from the AST.
    pub(super) fn collect_references(
        &self,
        node: Node,
        source: &[u8],
        symbol_name: &str,
        kinds: SymbolKinds,
        refs: &mut Vec<ReferenceLocation>,
    ) {
        let kind = node.kind();

        // Check for definition sites
        match kind {
            "cdefn" | "wdecl" => {
                // Check function_name child for circuit/witness definitions
                if let Some(name_node) = node
                    .children(&mut node.walk())
                    .find(|n| n.kind() == "function_name")
                    && self.node_text(name_node, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(name_node),
                        is_definition: true,
                    });
                };
            }
            "struct" | "enumdef" | "mdefn" | "type_alias_declaration" | "ecdecl" => {
                if let Some(name) = node.child_by_field_name("name")
                    && self.node_text(name, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(name),
                        is_definition: true,
                    });
                }
            }
            "ldecl" => {
                if let Some(name) = node.child_by_field_name("name")
                    && self.node_text(name, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(name),
                        is_definition: true,
                    });
                }
            }
            _ => {}
        }

        // Check for usage sites
        match kind {
            // Function calls - look for the function name being called
            "function_call_term" | "map_term" | "fold_term" => {
                if let Some(fun) = node.child_by_field_name("fun") {
                    // The fun field contains the function being called
                    // It could be an id directly or a more complex expression
                    self.check_function_call_name(fun, source, symbol_name, refs);
                }
            }
            // Type references (struct/enum usage in type positions)
            "tref" => {
                if let Some(id) = node.child_by_field_name("id")
                    && self.node_text(id, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(id),
                        is_definition: false,
                    });
                }
            }
            // Selective imports bind the exported symbol, so the element id is
            // a reference: `import { Order } from "./lib"`. An `as` alias is
            // the local binding: `import { Order as O } from "./lib"`.
            "import_element" => {
                if let Some(id) = node.child_by_field_name("id")
                    && self.node_text(id, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(id),
                        is_definition: false,
                    });
                }
                if let Some(alias) = node.child_by_field_name("alias")
                    && self.node_text(alias, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(alias),
                        is_definition: true,
                    });
                }
            }
            // Export lists: `export { double };`.
            "xdecl" => {
                let mut cursor = node.walk();
                for id in node.children_by_field_name("id", &mut cursor) {
                    if self.node_text(id, source) == symbol_name {
                        refs.push(ReferenceLocation {
                            range: self.node_range(id),
                            is_definition: false,
                        });
                    }
                }
            }
            // A module imported by name: `import Utils;` (not a file path).
            "import_name" => {
                if let Some(id) = node.named_child(0)
                    && id.kind() == "id"
                    && self.node_text(id, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(id),
                        is_definition: false,
                    });
                }
            }
            // Member-access base that names a type: `EnumName.variant`. The
            // base may be an `id` or a `term` wrapping one, so compare text.
            "member_access_expr" if kinds.is_type => {
                if let Some(base) = node.child_by_field_name("base")
                    && self.node_text(base, source) == symbol_name
                {
                    refs.push(ReferenceLocation {
                        range: self.node_range(base),
                        is_definition: false,
                    });
                }
            }
            // A ledger field read, written, or used as an operation receiver
            // (`balance.insert(...)`), unless a local binding shadows it.
            "id" if kinds.is_ledger
                && !kinds.is_type
                && node.parent().is_some_and(|p| p.kind() == "term")
                && self.node_text(node, source) == symbol_name
                && !self.shadowed_locally(node, source, symbol_name) =>
            {
                refs.push(ReferenceLocation {
                    range: self.node_range(node),
                    is_definition: false,
                });
            }
            _ => {}
        }

        // Recurse into children
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.collect_references(child, source, symbol_name, kinds, refs);
        }
    }

    /// Check if a function call's target matches the symbol name.
    pub(super) fn check_function_call_name(
        &self,
        fun_node: Node,
        source: &[u8],
        symbol_name: &str,
        refs: &mut Vec<ReferenceLocation>,
    ) {
        // `fun` is `id gargs?` (`add`, `id<Field>`), a lambda, or a
        // parenthesized `fun`; only the `id` names the callee.
        let callee = if fun_node.kind() == "id" {
            Some(fun_node)
        } else if let Some(id) = fun_node.child_by_field_name("id") {
            Some(id)
        } else {
            let mut cursor = fun_node.walk();
            let inner = fun_node
                .named_children(&mut cursor)
                .find(|child| child.kind() == "fun");
            if let Some(inner) = inner {
                self.check_function_call_name(inner, source, symbol_name, refs);
            }
            None
        };
        if let Some(id) = callee
            && self.node_text(id, source) == symbol_name
        {
            refs.push(ReferenceLocation {
                range: self.node_range(id),
                is_definition: false,
            });
        }
    }
}
