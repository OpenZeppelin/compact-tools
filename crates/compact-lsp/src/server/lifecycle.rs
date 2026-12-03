//! Lifecycle helpers for the server.

use super::*;

/// Tree-sitter syntax errors for `content` as `compact-syntax` diagnostics.
fn syntax_diagnostics(parser_engine: &Mutex<ParserEngine>, content: &str) -> Vec<Diagnostic> {
    let mut parser = parser_engine.lock().unwrap();
    parser
        .get_syntax_errors(content)
        .into_iter()
        .map(|e| Diagnostic {
            range: e.range,
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("compact-syntax".to_string()),
            message: e.message,
            ..Default::default()
        })
        .collect()
}

/// The decoded path of a `file:` URI; `None` for any other scheme.
fn file_path(uri: &Uri) -> Option<std::path::PathBuf> {
    if !uri.scheme().as_str().eq_ignore_ascii_case("file") {
        return None;
    }
    uri.to_file_path().map(std::borrow::Cow::into_owned)
}

/// Whether `uri` is still open in `session`, at `version` or later. A result
/// computed for a document that was closed, or closed and reopened, must not
/// recreate its layers: a reopen restarts the version sequence.
fn is_open_at(
    documents: &DashMap<String, Document>,
    uri: &str,
    session: u64,
    version: i32,
) -> bool {
    documents
        .get(uri)
        .is_some_and(|doc| doc.session == session && doc.version >= version)
}

/// Publish `merged`, then republish the latest merge while another replace
/// for `uri` landed after it, so the client ends on the newest state even when
/// two producers' sends cross.
async fn publish_merged(
    client: &Client,
    store: &DiagnosticStore,
    uri: Uri,
    mut merged: MergedDiagnostics,
) {
    let uri_string = uri.to_string();
    loop {
        let generation = merged.generation;
        client
            .publish_diagnostics(uri.clone(), merged.diagnostics, merged.version)
            .await;
        match store.merged(&uri_string) {
            Some(latest) if latest.generation != generation => merged = latest,
            _ => return,
        }
    }
}

impl CompactLanguageServer {
    /// Replace one diagnostics layer for `uri` and publish the merge. A replace
    /// older than the layer's current version publishes nothing.
    pub(super) async fn publish_layer(
        &self,
        uri: Uri,
        layer: DiagnosticLayer,
        version: Option<i32>,
        diagnostics: Vec<Diagnostic>,
    ) {
        if let Some(merged) =
            self.diagnostic_store
                .replace(&uri.to_string(), layer, version, diagnostics)
        {
            publish_merged(&self.client, &self.diagnostic_store, uri, merged).await;
        }
    }

    /// Recompute the syntax and compiler layers for a document and publish.
    async fn publish_diagnostics(&self, uri: Uri) {
        let uri_string = uri.to_string();

        // An immediate publish supersedes any pending debounced compiler pass,
        // so diagnostics cannot arrive out of order afterwards.
        if let Some((_, handle)) = self.pending_diagnostics.remove(&uri_string) {
            handle.abort();
        }

        let path = file_path(&uri);
        let (content, open) = match self.documents.get(&uri_string) {
            Some(doc) => (
                doc.content.to_string(),
                Some((doc.content.clone(), doc.version, doc.session)),
            ),
            None => match path.as_deref().map(std::fs::read_to_string) {
                Some(Ok(content)) => (content, None),
                _ => return,
            },
        };
        let version = open.as_ref().map(|(_, version, _)| *version);

        let syntax = syntax_diagnostics(&self.parser_engine, &content);
        // Only an open document has a lint layer; a closed dependent has no buffer.
        let lint = match &open {
            Some((rope, version, _)) => {
                Some(self.lint_diagnostics(&uri, &content, rope, *version).await)
            }
            None => None,
        };

        // Prefer the live buffer for open documents: unsaved edits must be
        // diagnosed, not the stale copy on disk.
        let compiler = match (path.as_deref(), version) {
            (Some(path), Some(_)) => {
                self.diagnostic_engine
                    .diagnose_content(path, &content)
                    .await
            }
            (Some(path), None) => self.diagnostic_engine.diagnose(path, &content).await,
            (None, _) => Vec::new(),
        };

        // A pass over a closed file's disk text is void once the file opens.
        let current = match open {
            Some((_, version, session)) => {
                is_open_at(&self.documents, &uri_string, session, version)
            }
            None => !self.documents.contains_key(&uri_string),
        };
        if !current {
            return;
        }

        let after_syntax =
            self.diagnostic_store
                .replace(&uri_string, DiagnosticLayer::Syntax, version, syntax);
        let after_lint = lint.and_then(|lint| {
            self.diagnostic_store
                .replace(&uri_string, DiagnosticLayer::Lint, version, lint)
        });
        let after_compiler = self.diagnostic_store.replace(
            &uri_string,
            DiagnosticLayer::Compiler,
            version,
            compiler,
        );
        if let Some(merged) = after_compiler.or(after_lint).or(after_syntax) {
            publish_merged(&self.client, &self.diagnostic_store, uri, merged).await;
        }
    }

    /// Recompute the compiler layer of a file that imports a saved file.
    ///
    /// An open dependent keeps its syntax layer; a closed one has none, so it
    /// is diagnosed whole from disk.
    async fn publish_dependent_diagnostics(&self, uri: Uri) {
        let uri_string = uri.to_string();
        let Some((content, version, session)) = self
            .documents
            .get(&uri_string)
            .map(|doc| (doc.content.to_string(), doc.version, doc.session))
        else {
            self.publish_diagnostics(uri).await;
            return;
        };

        if let Some((_, handle)) = self.pending_diagnostics.remove(&uri_string) {
            handle.abort();
        }

        let compiler = match file_path(&uri) {
            Some(path) => {
                self.diagnostic_engine
                    .diagnose_content(&path, &content)
                    .await
            }
            None => Vec::new(),
        };
        if is_open_at(&self.documents, &uri_string, session, version) {
            self.publish_layer(uri, DiagnosticLayer::Compiler, Some(version), compiler)
                .await;
        }
    }

    /// Schedule the compiler layer for `rope` (document `version` in open
    /// `session`) after a 500 ms debounce. It has no await point, so a caller
    /// that runs it right after mutating the buffer schedules in edit order.
    fn schedule_semantic_diagnostics(&self, uri: Uri, rope: Rope, session: u64, version: i32) {
        let uri_string = uri.to_string();

        if let Some((_, handle)) = self.pending_diagnostics.remove(&uri_string) {
            handle.abort();
        }

        let client = self.client.clone();
        let diagnostic_engine = self.diagnostic_engine.clone();
        let documents = self.documents.clone();
        let store = self.diagnostic_store.clone();
        let pending = self.pending_diagnostics.clone();
        let uri_clone = uri_string.clone();
        let path = file_path(&uri);

        let handle = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;

            let content = rope.to_string();
            let compiler = match &path {
                Some(path) => diagnostic_engine.diagnose_content(path, &content).await,
                None => Vec::new(),
            };

            // Only the current text's result applies; an older pass that was not
            // aborted in time must not replace it.
            let current = documents
                .get(&uri_clone)
                .is_some_and(|doc| doc.session == session && doc.version == version);
            if current
                && let Some(merged) = store.replace(
                    &uri_clone,
                    DiagnosticLayer::Compiler,
                    Some(version),
                    compiler,
                )
            {
                publish_merged(&client, &store, uri, merged).await;
            }
            pending.remove(&uri_clone);
        });

        self.pending_diagnostics.insert(uri_string, handle);
    }

    /// Scan workspace for all .compact files and cache their symbols.
    async fn scan_workspace(&self) {
        let root = {
            let guard = self.workspace_root.lock().unwrap();
            match guard.as_ref() {
                Some(uri) => uri.clone(),
                None => {
                    tracing::warn!("No workspace root set, skipping workspace scan");
                    return;
                }
            }
        };

        let Some(root_path) = root.parse::<Uri>().ok().as_ref().and_then(file_path) else {
            tracing::warn!("Workspace root is not a file URI: {}", root);
            return;
        };

        tracing::info!(
            "Scanning workspace for .compact files: {}",
            root_path.display()
        );

        let mut files_found = 0;
        let mut symbols_found = 0;

        if let Ok(entries) = workspace::find_compact_files(&root_path) {
            for file_path in entries {
                let content = match std::fs::read_to_string(&file_path) {
                    Ok(content) => content,
                    Err(e) => {
                        tracing::warn!("Failed to read {}: {}", file_path.display(), e);
                        continue;
                    }
                };

                let symbols = {
                    let mut parser = self.parser_engine.lock().unwrap();
                    parser.get_completion_symbols(&content)
                };

                let canonical_path = file_path.canonicalize().unwrap_or(file_path);
                let Some(uri) = Uri::from_file_path(&canonical_path).map(|uri| uri.to_string())
                else {
                    continue;
                };

                self.source_cache.insert(uri.clone(), content.clone());

                let symbol_count = symbols.len();
                if symbol_count > 0 {
                    self.symbol_cache.insert(uri.clone(), symbols);
                    symbols_found += symbol_count;
                }

                self.update_reverse_dependencies(&uri, &content);
                files_found += 1;
            }
        }

        tracing::info!(
            "Workspace scan complete: {} files, {} symbols cached",
            files_found,
            symbols_found
        );

        let dep_count: usize = self
            .reverse_dependencies
            .iter()
            .map(|e| e.value().len())
            .sum();
        tracing::info!("Reverse dependencies: {} entries", dep_count);
    }

    /// Update the symbol and source cache for a specific file.
    pub(super) fn update_symbol_cache(&self, uri: &str, content: &str) {
        let symbols = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.get_completion_symbols(content)
        };

        self.source_cache
            .insert(uri.to_string(), content.to_string());

        if symbols.is_empty() {
            self.symbol_cache.remove(uri);
        } else {
            self.symbol_cache.insert(uri.to_string(), symbols);
        }
    }

    /// Update reverse dependencies for a file based on its imports.
    pub(super) fn update_reverse_dependencies(&self, uri: &str, content: &str) {
        self.remove_reverse_dependencies(uri);

        let file_imports = {
            let mut parser = self.parser_engine.lock().unwrap();
            parser.get_imports(content)
        };

        for import in file_imports {
            if import.is_file
                && let Some(imported_uri) = imports::resolve_import_path(uri, &import.path)
            {
                self.reverse_dependencies
                    .entry(imported_uri)
                    .or_default()
                    .push(uri.to_string());
            }
        }
    }

    /// Remove a file from all reverse dependency lists.
    pub(super) fn remove_reverse_dependencies(&self, uri: &str) {
        for mut entry in self.reverse_dependencies.iter_mut() {
            entry.value_mut().retain(|dep| dep != uri);
        }
        self.reverse_dependencies.retain(|_, deps| !deps.is_empty());
    }

    /// Get all files that depend on (import) the given file.
    ///
    /// Dependencies are recorded against canonical paths during the workspace
    /// scan while callers may hold the client's URI, so compare physically.
    pub(super) fn get_dependents(&self, uri: &str) -> Vec<String> {
        let key = canonical_key(uri);
        let mut dependents = Vec::new();
        for entry in self.reverse_dependencies.iter() {
            if canonical_key(entry.key()) == key {
                dependents.extend(entry.value().iter().cloned());
            }
        }
        dependents.sort();
        dependents.dedup();
        dependents
    }
}

impl CompactLanguageServer {
    #[allow(deprecated)]
    pub(super) async fn handle_initialize(
        &self,
        params: InitializeParams,
    ) -> Result<InitializeResult> {
        tracing::info!("Received initialize request");

        let workspace_root = params
            .workspace_folders
            .as_ref()
            .and_then(|folders| folders.first())
            .map(|f| f.uri.to_string())
            .or_else(|| {
                #[allow(deprecated)]
                params.root_uri.as_ref().map(|u| u.to_string())
            });

        if let Some(root_str) = workspace_root {
            tracing::info!("Workspace root: {}", root_str);
            let mut guard = self.workspace_root.lock().unwrap();
            *guard = Some(root_str);
        } else {
            tracing::warn!("No workspace root provided by client");
        }

        let lint_enabled = params
            .initialization_options
            .as_ref()
            .and_then(|options| options.pointer("/lint/enable"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        self.lint.set_enabled(lint_enabled);

        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::INCREMENTAL),
                        save: Some(TextDocumentSyncSaveOptions::SaveOptions(SaveOptions {
                            include_text: Some(false),
                        })),
                        ..Default::default()
                    },
                )),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![
                        ".".to_string(),
                        ":".to_string(),
                        "<".to_string(),
                    ]),
                    resolve_provider: Some(false),
                    ..Default::default()
                }),
                document_formatting_provider: Some(OneOf::Left(true)),
                document_range_formatting_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                workspace_symbol_provider: Some(OneOf::Left(true)),
                folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                references_provider: Some(OneOf::Left(true)),
                rename_provider: Some(OneOf::Right(RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: Default::default(),
                })),
                code_action_provider: Some(code_actions::capability()),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
                    retrigger_characters: None,
                    work_done_progress_options: Default::default(),
                }),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            legend: SemanticTokensLegend {
                                token_types: vec![
                                    SemanticTokenType::FUNCTION,
                                    SemanticTokenType::TYPE,
                                    SemanticTokenType::STRUCT,
                                    SemanticTokenType::ENUM,
                                    SemanticTokenType::ENUM_MEMBER,
                                    SemanticTokenType::PARAMETER,
                                    SemanticTokenType::PROPERTY,
                                    SemanticTokenType::VARIABLE,
                                    SemanticTokenType::NAMESPACE,
                                    SemanticTokenType::TYPE_PARAMETER,
                                    SemanticTokenType::KEYWORD,
                                ],
                                token_modifiers: vec![
                                    SemanticTokenModifier::DECLARATION,
                                    SemanticTokenModifier::READONLY,
                                    SemanticTokenModifier::DEFAULT_LIBRARY,
                                ],
                            },
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                            range: Some(false),
                            ..Default::default()
                        },
                    ),
                ),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "compact-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
            // Keep the client's default offset encoding (UTF-16); we do not
            // implement the clangd UTF-8 offsets extension.
            offset_encoding: None,
        })
    }

    pub(super) async fn handle_initialized(&self, _params: InitializedParams) {
        tracing::info!("Server initialized - handshake complete");

        // Surface the detected compiler/language version so registry-vs-compiler
        // drift (e.g. the LSP registry being ahead of the installed compiler) is
        // visible in the logs.
        let version_msg = self.diagnostic_engine.version_summary();
        tracing::info!("{version_msg}");

        self.scan_workspace().await;
        self.client
            .log_message(
                MessageType::INFO,
                format!("Compact LSP server ready — {version_msg}"),
            )
            .await;
    }

    pub(super) async fn handle_shutdown(&self) -> Result<()> {
        tracing::info!("Shutdown requested");
        builtins::remove_docs_dir();
        Ok(())
    }

    pub(super) async fn handle_did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.to_string();
        tracing::debug!("Document opened: {}", uri);

        let rope = Rope::from_str(&params.text_document.text);
        self.documents.insert(
            uri.clone(),
            Document::open(rope, params.text_document.version),
        );
        // An open starts a new version sequence, so no earlier layer applies.
        self.diagnostic_store.remove(&uri);

        // Index the opened file immediately so it's searchable via workspace
        // symbols and usable for cross-file features even before it's saved.
        self.update_symbol_cache(&uri, &params.text_document.text);
        self.update_reverse_dependencies(&uri, &params.text_document.text);

        self.publish_diagnostics(params.text_document.uri).await;
    }

    pub(super) async fn handle_did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        let uri_string = uri.to_string();

        let Some((content, rope, session, version)) =
            self.documents.get_mut(&uri_string).map(|mut doc| {
                for change in params.content_changes {
                    doc.apply_change(change.range.as_ref(), &change.text);
                }
                doc.version = params.text_document.version;
                (
                    doc.content.to_string(),
                    doc.content.clone(),
                    doc.session,
                    doc.version,
                )
            })
        else {
            return;
        };
        // Scheduled before any await, so a handler parked below cannot replace
        // a newer edit's pass with its own.
        self.schedule_semantic_diagnostics(uri.clone(), rope.clone(), session, version);

        // Syntax and lint are replaced now and published together; the compiler
        // layer stays until the debounced pass replaces it.
        let syntax = syntax_diagnostics(&self.parser_engine, &content);
        let lint = self.lint_diagnostics(&uri, &content, &rope, version).await;
        let after_syntax = self.diagnostic_store.replace(
            &uri_string,
            DiagnosticLayer::Syntax,
            Some(version),
            syntax,
        );
        let after_lint =
            self.diagnostic_store
                .replace(&uri_string, DiagnosticLayer::Lint, Some(version), lint);
        if let Some(merged) = after_lint.or(after_syntax) {
            publish_merged(&self.client, &self.diagnostic_store, uri, merged).await;
        }
    }

    pub(super) async fn handle_did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        let uri_str = uri.to_string();

        if let Some(doc) = self.documents.get(&uri_str) {
            let content = doc.content.to_string();
            self.update_symbol_cache(&uri_str, &content);
            self.update_reverse_dependencies(&uri_str, &content);
        }

        self.publish_diagnostics(uri).await;

        let dependents = self.get_dependents(&uri_str);
        if !dependents.is_empty() {
            for dependent_uri in dependents {
                if let Ok(dep_uri) = dependent_uri.parse::<Uri>() {
                    self.publish_dependent_diagnostics(dep_uri).await;
                }
            }
        }
    }

    pub(super) async fn handle_did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri.to_string();

        if let Some((_, handle)) = self.pending_diagnostics.remove(&uri) {
            handle.abort();
        }

        self.documents.remove(&uri);
        self.diagnostic_store.remove(&uri);

        self.client
            .publish_diagnostics(params.text_document.uri, vec![], None)
            .await;
    }
}
