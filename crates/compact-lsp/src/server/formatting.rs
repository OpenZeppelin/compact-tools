//! Formatting handlers for the server.

use super::*;

impl CompactLanguageServer {
    pub(super) async fn handle_formatting(
        &self,
        params: DocumentFormattingParams,
    ) -> Result<Option<Vec<TextEdit>>> {
        let uri = params.text_document.uri.to_string();

        // The end of the document in the rope's lines, which break at `\r\n`,
        // `\r` and `\n` as LSP lines do.
        let (content, end) = match self.documents.get(&uri) {
            Some(doc) => {
                let last = doc.content.len_lines() - 1;
                let end = Position {
                    line: last as u32,
                    character: doc.content.line(last).len_utf16_cu() as u32,
                };
                (doc.content.to_string(), end)
            }
            None => return Ok(None),
        };

        let formatted = match self.formatter_engine.format(&content).await {
            Ok(formatted) => formatted,
            Err(e) => {
                self.client
                    .show_message(MessageType::ERROR, format!("Formatting failed: {}", e))
                    .await;
                return Ok(None);
            }
        };

        if formatted == content {
            return Ok(Some(vec![]));
        }

        let range = Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end,
        };

        Ok(Some(vec![TextEdit {
            range,
            new_text: formatted,
        }]))
    }

    pub(super) async fn handle_range_formatting(
        &self,
        params: DocumentRangeFormattingParams,
    ) -> Result<Option<Vec<TextEdit>>> {
        let uri = params.text_document.uri.to_string();

        let content = match self.documents.get(&uri) {
            Some(doc) => doc.content.to_string(),
            None => return Ok(None),
        };

        // The line diff below breaks lines at `\n` only.
        if utils::has_lone_carriage_return(&content) {
            return Ok(None);
        }

        // `format-compact` only formats whole files, so format everything and
        // keep only the changes that intersect the requested range.
        let formatted = match self.formatter_engine.format(&content).await {
            Ok(formatted) => formatted,
            Err(e) => {
                self.client
                    .show_message(MessageType::ERROR, format!("Formatting failed: {}", e))
                    .await;
                return Ok(None);
            }
        };

        if formatted == content {
            return Ok(Some(vec![]));
        }

        Ok(Some(range_format_edits(
            &content,
            &formatted,
            params.range.start.line,
            params.range.end.line,
        )))
    }
}
