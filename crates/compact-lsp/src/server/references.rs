//! References helpers for the server.

use super::resolver::ImportBinding;
use super::*;
use compact_analyzer::ReferenceLocation;

/// A resolved struct-field or enum-variant symbol target (owner type + member).
pub(super) struct MemberTarget {
    owner_uri: String,
    owner_name: String,
    member_name: String,
    kind: TypeMemberKind,
}

/// The declaration a generic rename or references request resolves to.
pub(super) struct SymbolTarget {
    defining_uri: String,
    /// The declared name, without the import prefix the cursor word carries.
    name: String,
    prefix: Option<String>,
    /// A selective-import alias: occurrences stay in the requesting file.
    local_only: bool,
}

/// One occurrence of a [`SymbolTarget`].
pub(super) struct Occurrence {
    uri: String,
    reference: ReferenceLocation,
    /// The import prefix this spelling carries, or `None` for an alias.
    prefix: Option<String>,
}

impl CompactLanguageServer {
    /// Resolve `word` in `uri` to its declaration: this file when it declares
    /// the name, else the file an import binds it from.
    pub(super) fn symbol_target(&self, uri: &str, content: &str, word: &str) -> SymbolTarget {
        let binding = self.import_binding(uri, content, word);
        let declared_here = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser
                .find_references(content, word)
                .iter()
                .any(|r| r.is_definition)
        };
        let local = |local_only| SymbolTarget {
            defining_uri: uri.to_string(),
            name: word.to_string(),
            prefix: None,
            local_only,
        };
        // An alias is a local binding, so it is checked before declarations.
        if matches!(binding, Some(ImportBinding::Alias)) {
            return local(true);
        }
        if declared_here {
            return local(false);
        }
        match binding {
            Some(ImportBinding::Alias) => local(true),
            Some(ImportBinding::Export { uri, name, prefix }) => SymbolTarget {
                defining_uri: uri,
                name,
                prefix,
                local_only: false,
            },
            None => local(false),
        }
    }

    /// Every occurrence of `target`: all of them in the defining file, and the
    /// uses in each file that imports it.
    pub(super) fn symbol_occurrences(
        &self,
        uri: &str,
        content: &str,
        target: &SymbolTarget,
    ) -> Vec<Occurrence> {
        let find = |source: &str, name: &str| {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.find_references(source, name)
        };
        if target.local_only {
            return find(content, &target.name)
                .into_iter()
                .map(|reference| Occurrence {
                    uri: uri.to_string(),
                    reference,
                    prefix: Some(String::new()),
                })
                .collect();
        }

        let sources = self.workspace_sources(&target.name);
        let defining_content = sources
            .iter()
            .find(|(file_uri, _)| same_file(file_uri, &target.defining_uri))
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        let mut occurrences = Vec::new();
        for (file_uri, file_content) in sources {
            if same_file(&file_uri, &target.defining_uri) {
                for reference in find(&file_content, &target.name) {
                    occurrences.push(Occurrence {
                        uri: file_uri.clone(),
                        reference,
                        prefix: Some(String::new()),
                    });
                }
                continue;
            }
            let search_names = self.get_search_names_for_file(
                &file_uri,
                &file_content,
                &target.defining_uri,
                &target.name,
            );
            for (search_name, prefix) in search_names {
                let refs = {
                    let mut parser = self.parser_engine.lock().unwrap();
                    parser.find_imported_references(
                        &file_content,
                        &search_name,
                        &defining_content,
                        &target.name,
                    )
                };
                for reference in refs {
                    if reference.is_definition {
                        continue;
                    }
                    occurrences.push(Occurrence {
                        uri: file_uri.clone(),
                        reference,
                        prefix: prefix.clone(),
                    });
                }
            }
        }
        occurrences
    }

    /// Workspace files whose text contains `needle`, one entry per physical
    /// file. An open buffer supplies its edited text; the scan cache is only
    /// used for files that are not open.
    pub(super) fn workspace_sources(&self, needle: &str) -> Vec<(String, String)> {
        let mut seen = std::collections::HashSet::new();
        let mut sources = Vec::new();
        for doc in self.documents.iter() {
            if seen.insert(canonical_key(doc.key())) {
                let content = doc.content.to_string();
                if content.contains(needle) {
                    sources.push((doc.key().clone(), content));
                }
            }
        }
        for entry in self.source_cache.iter() {
            if seen.insert(canonical_key(entry.key())) && entry.value().contains(needle) {
                sources.push((entry.key().clone(), entry.value().clone()));
            }
        }
        sources
    }

    /// If `position` targets a contract-type circuit (its declaration or a
    /// `base.circuit(...)` use), return the defining file, contract, and name.
    pub(super) fn contract_circuit_target(
        &self,
        uri: &str,
        content: &str,
        line: u32,
        character: u32,
    ) -> Option<(String, ContractTypeInfo, String)> {
        // (a) Cursor on an `ecdecl_circuit` declaration.
        let at_decl = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.circuit_at_position(content, line, character)
        };
        if let Some((contract_name, circuit_name)) = at_decl
            && let Some((file_uri, contract)) = self.resolve_contract_type(uri, &contract_name)
        {
            return Some((file_uri, contract, circuit_name));
        }

        // (b) Cursor on a `base.circuit` member whose base is a contract value.
        let member = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.get_member_access_context(content, line, character)
        }?;
        let cursor = Position { line, character };
        let (file_uri, contract) =
            self.resolve_base_contract_type_at(uri, content, &member.base, Some(cursor))?;
        if contract
            .circuits
            .iter()
            .any(|c| c.name == member.member_name)
        {
            return Some((file_uri, contract, member.member_name));
        }
        None
    }

    /// Collect references (and optionally the declaration) of a contract circuit
    /// across all cached files, gated by each base's resolved contract type.
    pub(super) fn collect_contract_circuit_refs(
        &self,
        contract_uri: &str,
        contract: &ContractTypeInfo,
        circuit_name: &str,
        include_definition: bool,
    ) -> Vec<Location> {
        let mut locations = Vec::new();

        if include_definition
            && let Some(circuit) = contract.circuits.iter().find(|c| c.name == circuit_name)
            && let Ok(def_uri) = contract_uri.parse::<Uri>()
        {
            locations.push(Location {
                uri: def_uri,
                range: Range {
                    start: Position {
                        line: circuit.name_location.start_line,
                        character: circuit.name_location.start_char,
                    },
                    end: Position {
                        line: circuit.name_location.end_line,
                        character: circuit.name_location.end_char,
                    },
                },
            });
        }

        for (file_uri, file_content) in self.workspace_sources(circuit_name) {
            let uses = {
                let mut parser = self.parser_engine.lock().unwrap();
                parser.collect_member_accesses(&file_content, circuit_name)
            };
            for use_ctx in uses {
                let Some((resolved_uri, resolved_contract)) = self.resolve_base_contract_type_at(
                    &file_uri,
                    &file_content,
                    &use_ctx.base,
                    Some(use_ctx.member_range.start),
                ) else {
                    continue;
                };
                if same_file(&resolved_uri, contract_uri)
                    && resolved_contract.name == contract.name
                    && let Ok(loc_uri) = file_uri.parse::<Uri>()
                {
                    locations.push(Location {
                        uri: loc_uri,
                        range: use_ctx.member_range,
                    });
                }
            }
        }

        // Prefer open-buffer URIs and drop duplicates (the same file can appear
        // under canonical and non-canonical URIs, e.g. macOS `/var`).
        let mut seen = std::collections::HashSet::new();
        let mut unique = Vec::new();
        for mut loc in locations {
            let uri_str = self.preferred_uri(&loc.uri.to_string());
            if !seen.insert((
                canonical_key(&uri_str),
                loc.range.start.line,
                loc.range.start.character,
                loc.range.end.line,
                loc.range.end.character,
            )) {
                continue;
            }
            if let Ok(u) = uri_str.parse::<Uri>() {
                loc.uri = u;
                unique.push(loc);
            }
        }
        unique
    }

    /// If `position` targets a struct-field or enum-variant symbol (its
    /// declaration or a `base.member` use gated by the owner type), return the
    /// resolved target.
    pub(super) fn type_member_target(
        &self,
        uri: &str,
        content: &str,
        line: u32,
        character: u32,
    ) -> Option<MemberTarget> {
        // (a) Cursor on a field/variant declaration.
        let at_decl = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.type_member_at_position(content, line, character)
        };
        if let Some((owner_name, member_name, kind)) = at_decl {
            let home = match kind {
                TypeMemberKind::Field => self.find_struct_home(uri, content, &owner_name),
                TypeMemberKind::Variant => self.find_enum_home(uri, content, &owner_name),
            };
            if let Some((owner_uri, _owner_content, resolved_name)) = home {
                return Some(MemberTarget {
                    owner_uri,
                    owner_name: resolved_name,
                    member_name,
                    kind,
                });
            }
        }

        // (b) Cursor on a `base.member` usage.
        let member = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.get_member_access_context(content, line, character)
        }?;
        // Struct field: resolve the base's struct type.
        let cursor = Position { line, character };
        if let Some((raw, scope_uri)) =
            self.resolve_base_raw_type_at(uri, content, &member.base, Some(cursor))
        {
            let scope_content = self
                .source_for(&scope_uri)
                .unwrap_or_else(|| content.to_string());
            if let Some((owner_uri, owner_content, owner_name)) =
                self.find_struct_home(&scope_uri, &scope_content, &raw)
                && {
                    let mut parser = self.parser_engine.lock().unwrap();
                    parser
                        .get_struct_field_type(&owner_content, &owner_name, &member.member_name)
                        .is_some()
                }
            {
                return Some(MemberTarget {
                    owner_uri,
                    owner_name,
                    member_name: member.member_name,
                    kind: TypeMemberKind::Field,
                });
            }
        }
        // Enum variant: the base is the enum type name itself.
        if let MemberBase::Path(chain) = &member.base
            && chain.len() == 1
            && let Some((owner_uri, owner_content, owner_name)) =
                self.find_enum_home(uri, content, &chain[0])
            && {
                let mut parser = self.parser_engine.lock().unwrap();
                parser
                    .find_member_definition_location(
                        &owner_content,
                        &owner_name,
                        &member.member_name,
                        TypeMemberKind::Variant,
                    )
                    .is_some()
            }
        {
            return Some(MemberTarget {
                owner_uri,
                owner_name,
                member_name: member.member_name,
                kind: TypeMemberKind::Variant,
            });
        }
        None
    }

    /// Collect references (and optionally the declaration) of a struct field or
    /// enum variant across all cached files, gated by each base's owner type.
    pub(super) fn collect_type_member_refs(
        &self,
        target: &MemberTarget,
        include_declaration: bool,
    ) -> Vec<Location> {
        let mut locations = Vec::new();

        if include_declaration
            && let Some(owner_content) = self.source_for(&target.owner_uri)
            && let Some(range) = {
                let mut parser = self.parser_engine.lock().unwrap();
                parser.find_member_definition_location(
                    &owner_content,
                    &target.owner_name,
                    &target.member_name,
                    target.kind,
                )
            }
            && let Ok(def_uri) = target.owner_uri.parse::<Uri>()
        {
            locations.push(Location {
                uri: def_uri,
                range,
            });
        }

        for (file_uri, file_content) in self.workspace_sources(&target.member_name) {
            let uses = {
                let mut parser = self.parser_engine.lock().unwrap();
                parser.collect_member_accesses(&file_content, &target.member_name)
            };
            for use_ctx in uses {
                let matches = match target.kind {
                    TypeMemberKind::Field => {
                        let Some((raw, scope_uri)) = self.resolve_base_raw_type_at(
                            &file_uri,
                            &file_content,
                            &use_ctx.base,
                            Some(use_ctx.member_range.start),
                        ) else {
                            continue;
                        };
                        let scope_content = self
                            .source_for(&scope_uri)
                            .unwrap_or_else(|| file_content.clone());
                        match self.find_struct_home(&scope_uri, &scope_content, &raw) {
                            Some((owner_uri, _c, owner_name)) => {
                                same_file(&owner_uri, &target.owner_uri)
                                    && owner_name == target.owner_name
                            }
                            None => false,
                        }
                    }
                    TypeMemberKind::Variant => {
                        if let MemberBase::Path(chain) = &use_ctx.base
                            && chain.len() == 1
                            && let Some((owner_uri, _c, owner_name)) =
                                self.find_enum_home(&file_uri, &file_content, &chain[0])
                        {
                            same_file(&owner_uri, &target.owner_uri)
                                && owner_name == target.owner_name
                        } else {
                            false
                        }
                    }
                };
                if matches && let Ok(loc_uri) = file_uri.parse::<Uri>() {
                    locations.push(Location {
                        uri: loc_uri,
                        range: use_ctx.member_range,
                    });
                }
            }
        }

        // Prefer open-buffer URIs and drop duplicates (the same file can appear
        // under canonical and non-canonical URIs, e.g. macOS `/var`).
        let mut seen = std::collections::HashSet::new();
        let mut unique = Vec::new();
        for mut loc in locations {
            let uri_str = self.preferred_uri(&loc.uri.to_string());
            if !seen.insert((
                canonical_key(&uri_str),
                loc.range.start.line,
                loc.range.start.character,
                loc.range.end.line,
                loc.range.end.character,
            )) {
                continue;
            }
            if let Ok(u) = uri_str.parse::<Uri>() {
                loc.uri = u;
                unique.push(loc);
            }
        }
        unique
    }
}

impl CompactLanguageServer {
    pub(super) async fn handle_references(
        &self,
        params: ReferenceParams,
    ) -> Result<Option<Vec<Location>>> {
        let uri = params.text_document_position.text_document.uri.clone();
        let uri_string = uri.to_string();
        let position = params.text_document_position.position;
        let include_declaration = params.context.include_declaration;

        let content = match self.documents.get(&uri_string) {
            Some(doc) => doc.content.to_string(),
            None => return Ok(None),
        };

        // Parser ranges count lines at `\n` only.
        if utils::has_lone_carriage_return(&content) {
            return Ok(None);
        }

        // Contract-type circuit references: declaration or `base.circuit(...)`.
        if let Some((contract_uri, contract, circuit_name)) =
            self.contract_circuit_target(&uri_string, &content, position.line, position.character)
        {
            let locations = self.collect_contract_circuit_refs(
                &contract_uri,
                &contract,
                &circuit_name,
                include_declaration,
            );
            return Ok(if locations.is_empty() {
                None
            } else {
                Some(locations)
            });
        }

        // Struct-field / enum-variant references, gated by the owner type.
        if let Some(target) =
            self.type_member_target(&uri_string, &content, position.line, position.character)
        {
            let locations = self.collect_type_member_refs(&target, include_declaration);
            return Ok(if locations.is_empty() {
                None
            } else {
                Some(locations)
            });
        }

        let symbol_name =
            match utils::get_word_at_position(&content, position.line, position.character) {
                Some(name) => name,
                None => return Ok(None),
            };

        let target = self.symbol_target(&uri_string, &content, &symbol_name);
        let all_locations: Vec<Location> = self
            .symbol_occurrences(&uri_string, &content, &target)
            .into_iter()
            .filter(|occurrence| include_declaration || !occurrence.reference.is_definition)
            .filter_map(|occurrence| {
                Some(Location {
                    uri: occurrence.uri.parse::<lsp_types::Uri>().ok()?,
                    range: occurrence.reference.range,
                })
            })
            .collect();

        if all_locations.is_empty() {
            Ok(None)
        } else {
            Ok(Some(all_locations))
        }
    }
    pub(super) async fn handle_prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> Result<Option<PrepareRenameResponse>> {
        let uri = params.text_document.uri.to_string();
        let position = params.position;

        let content = match self.documents.get(&uri) {
            Some(doc) => doc.content.to_string(),
            None => return Ok(None),
        };

        // Parser ranges count lines at `\n` only.
        if utils::has_lone_carriage_return(&content) {
            return Ok(None);
        }

        let symbol_name =
            match utils::get_word_at_position(&content, position.line, position.character) {
                Some(name) => name,
                None => return Ok(None),
            };

        if validation::is_keyword(&symbol_name) || validation::is_builtin_type(&symbol_name) {
            return Ok(None);
        }

        let range =
            match utils::get_word_range_at_position(&content, position.line, position.character) {
                Some(r) => r,
                None => return Ok(None),
            };

        Ok(Some(PrepareRenameResponse::Range(range)))
    }
    pub(super) async fn handle_rename(
        &self,
        params: RenameParams,
    ) -> Result<Option<WorkspaceEdit>> {
        let uri = params.text_document_position.text_document.uri.clone();
        let uri_string = uri.to_string();
        let position = params.text_document_position.position;
        let new_name = params.new_name;

        let content = match self.documents.get(&uri_string) {
            Some(doc) => doc.content.to_string(),
            None => return Ok(None),
        };

        // Parser ranges count lines at `\n` only, so edits would land on the
        // wrong lines.
        if utils::has_lone_carriage_return(&content) {
            return Err(tower_lsp::jsonrpc::Error::invalid_params(
                "Rename is not supported in a file with lone carriage-return line endings",
            ));
        }

        let old_name =
            match utils::get_word_at_position(&content, position.line, position.character) {
                Some(name) => name,
                None => return Ok(None),
            };

        if validation::is_keyword(&old_name) || validation::is_builtin_type(&old_name) {
            return Err(tower_lsp::jsonrpc::Error::invalid_params(
                "Cannot rename a keyword or built-in type",
            ));
        }

        if !validation::is_valid_identifier(&new_name) {
            return Err(tower_lsp::jsonrpc::Error::invalid_params(
                "Invalid identifier: must start with letter or underscore",
            ));
        }

        if validation::is_keyword(&new_name) {
            return Err(tower_lsp::jsonrpc::Error::invalid_params(
                "Cannot rename to a keyword",
            ));
        }

        if validation::is_builtin_type(&new_name) {
            return Err(tower_lsp::jsonrpc::Error::invalid_params(
                "Cannot rename to a built-in type name",
            ));
        }

        // Contract-type circuit: rename its declaration and `base.circuit(...)` uses.
        if let Some((contract_uri, contract, circuit_name)) =
            self.contract_circuit_target(&uri_string, &content, position.line, position.character)
        {
            let locations =
                self.collect_contract_circuit_refs(&contract_uri, &contract, &circuit_name, true);
            if locations.is_empty() {
                return Ok(None);
            }
            let mut edits: std::collections::HashMap<lsp_types::Uri, Vec<TextEdit>> =
                std::collections::HashMap::new();
            for loc in locations {
                edits.entry(loc.uri).or_default().push(TextEdit {
                    range: loc.range,
                    new_text: new_name.clone(),
                });
            }
            return Ok(Some(WorkspaceEdit {
                changes: Some(edits),
                document_changes: None,
                change_annotations: None,
            }));
        }

        // Struct-field / enum-variant rename, gated by the owner type.
        if let Some(target) =
            self.type_member_target(&uri_string, &content, position.line, position.character)
        {
            let locations = self.collect_type_member_refs(&target, true);
            if locations.is_empty() {
                return Ok(None);
            }
            let mut edits: std::collections::HashMap<lsp_types::Uri, Vec<TextEdit>> =
                std::collections::HashMap::new();
            for loc in locations {
                edits.entry(loc.uri).or_default().push(TextEdit {
                    range: loc.range,
                    new_text: new_name.clone(),
                });
            }
            return Ok(Some(WorkspaceEdit {
                changes: Some(edits),
                document_changes: None,
                change_annotations: None,
            }));
        }

        let target = self.symbol_target(&uri_string, &content, &old_name);
        // A prefixed spelling (`Lib_total`) names the export `total`.
        let declared_new_name = match &target.prefix {
            Some(prefix) => match new_name.strip_prefix(prefix.as_str()) {
                Some(rest) if !rest.is_empty() => rest.to_string(),
                _ => {
                    return Err(tower_lsp::jsonrpc::Error::invalid_params(format!(
                        "Keep the `{prefix}` import prefix in the new name"
                    )));
                }
            },
            None => new_name.clone(),
        };

        let mut changes: std::collections::HashMap<lsp_types::Uri, Vec<TextEdit>> =
            std::collections::HashMap::new();
        for occurrence in self.symbol_occurrences(&uri_string, &content, &target) {
            // An alias keeps its spelling; the import element it names is
            // renamed instead.
            let Some(prefix) = occurrence.prefix else {
                continue;
            };
            if let Ok(loc_uri) = occurrence.uri.parse::<lsp_types::Uri>() {
                changes.entry(loc_uri).or_default().push(TextEdit {
                    range: occurrence.reference.range,
                    new_text: format!("{prefix}{declared_new_name}"),
                });
            }
        }

        if changes.is_empty() {
            return Ok(None);
        }

        Ok(Some(WorkspaceEdit {
            changes: Some(changes),
            document_changes: None,
            change_annotations: None,
        }))
    }
}
