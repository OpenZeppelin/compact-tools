//! compact-lint in the server at its edges: findings that share a range, stale
//! diagnostics, `only` filters, documents without a usable config, and CRLF buffers.

mod common;

use std::path::{Path, PathBuf};

use common::{LspClient, change_full, change_range, close, copy_lint_case, initialize, open};
use serde_json::{Value, json};

const UNDOCUMENTED: &str = "Undocumented.compact";
const FIX_ALL: &str = "source.fixAll.compact-lint";

/// A documented module whose doc lacks both tags its kind requires.
const TWO_MISSING_TAGS: &str = "pragma language_version >= 0.23.0;\n\n\
                                /**\n * Prose only.\n */\n\
                                export module TwoTags {\n}\n";

fn uri_of(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn version(params: &Value) -> Option<i64> {
    params.get("version").and_then(Value::as_i64)
}

fn lint(params: &Value) -> Vec<Value> {
    params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|d| d.get("source").and_then(Value::as_str) == Some("compact-lint"))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn with_code(params: &Value, code: &str) -> Vec<Value> {
    lint(params)
        .into_iter()
        .filter(|d| d.get("code").and_then(Value::as_str) == Some(code))
        .collect()
}

/// The raw `textDocument/codeAction` result.
fn code_action_result(
    client: &mut LspClient,
    uri: &str,
    diagnostics: &[Value],
    only: &[&str],
) -> Value {
    let response = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 0, "character": 0 }
            },
            "context": { "diagnostics": diagnostics, "only": only }
        }),
    );
    assert!(response.get("error").is_none(), "{response}");
    response.get("result").cloned().unwrap_or(Value::Null)
}

fn actions(result: &Value) -> Vec<Value> {
    result
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("a code action list: {result}"))
}

fn kind(action: &Value) -> &str {
    action.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn title(action: &Value) -> &str {
    action.get("title").and_then(Value::as_str).unwrap_or("")
}

fn edits<'a>(action: &'a Value, uri: &str) -> &'a [Value] {
    action
        .pointer("/edit/changes")
        .and_then(|changes| changes.get(uri))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("edits for {uri}: {action}"))
}

/// A server initialised on `root`, with `path` open at version 1 holding `text`.
fn open_text(root: &Path, path: &Path, text: &str) -> (LspClient, String, Value) {
    let uri = uri_of(path);
    let mut client = LspClient::start();
    initialize(&mut client, &uri_of(root));
    open(&mut client, &uri, text);
    let published = client.wait_for_publish_until(&uri, |p| version(p) == Some(1));
    (client, uri, published)
}

fn undocumented_case(temp: &Path) -> (PathBuf, PathBuf, String) {
    let root = copy_lint_case(temp, "undocumented");
    let path = root.join(UNDOCUMENTED);
    let source = std::fs::read_to_string(&path).expect("the fixture is readable");
    (root, path, source)
}

/// Byte offset of an LSP position, counting `\r\n`, `\r` and `\n` as line breaks and
/// `character` in UTF-16 code units.
fn lsp_offset(text: &str, line: u64, character: u64) -> usize {
    let bytes = text.as_bytes();
    let mut offset = 0;
    for _ in 0..line {
        let Some(found) = text[offset..].find(['\r', '\n']) else {
            return text.len();
        };
        offset += found + 1;
        if bytes[offset - 1] == b'\r' && bytes.get(offset) == Some(&b'\n') {
            offset += 1;
        }
    }
    let line_end = text[offset..]
        .find(['\r', '\n'])
        .map_or(text.len(), |end| offset + end);
    let mut units = 0;
    for (index, character_at) in text[offset..line_end].char_indices() {
        if units >= character {
            return offset + index;
        }
        units += character_at.len_utf16() as u64;
    }
    line_end
}

fn point(edit: &Value, end: &str) -> (u64, u64) {
    let line = edit
        .pointer(&format!("/range/{end}/line"))
        .and_then(Value::as_u64)
        .expect("a line");
    let character = edit
        .pointer(&format!("/range/{end}/character"))
        .and_then(Value::as_u64)
        .expect("a character");
    (line, character)
}

/// `text` with LSP `TextEdit`s applied against the original positions.
fn lsp_apply(text: &str, edits: &[Value]) -> String {
    let mut spans: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|edit| {
            let (start_line, start_character) = point(edit, "start");
            let (end_line, end_character) = point(edit, "end");
            (
                lsp_offset(text, start_line, start_character),
                lsp_offset(text, end_line, end_character),
                edit.get("newText")
                    .and_then(Value::as_str)
                    .expect("newText")
                    .to_owned(),
            )
        })
        .collect();
    spans.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
    let mut out = text.to_owned();
    for (start, end, new_text) in spans {
        out.replace_range(start..end, &new_text);
    }
    out
}

/// The text an LSP range covers.
fn lsp_text<'a>(text: &'a str, diagnostic: &Value) -> &'a str {
    let (start_line, start_character) = point(diagnostic, "start");
    let (end_line, end_character) = point(diagnostic, "end");
    &text[lsp_offset(text, start_line, start_character)..lsp_offset(text, end_line, end_character)]
}

#[test]
fn test_findings_sharing_a_range_each_get_their_own_quick_fix() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, _, _) = undocumented_case(temp.path());
    let path = root.join("TwoTags.compact");
    std::fs::write(&path, TWO_MISSING_TAGS).expect("the source is writable");
    let (mut client, uri, published) = open_text(&root, &path, TWO_MISSING_TAGS);

    let missing = with_code(&published, "missing-tag");
    assert_eq!(missing.len(), 2, "{published}");
    assert_eq!(missing[0]["range"], missing[1]["range"], "{published}");

    for (diagnostic, tag) in missing.iter().zip(["@module", "@description"]) {
        let message = diagnostic["message"].as_str().unwrap_or("");
        assert!(message.contains(tag), "{diagnostic}");

        let quick = actions(&code_action_result(
            &mut client,
            &uri,
            std::slice::from_ref(diagnostic),
            &["quickfix"],
        ));
        assert_eq!(quick.len(), 1, "{quick:#?}");
        assert!(title(&quick[0]).contains(tag), "{tag}: {quick:#?}");
        assert!(
            lsp_apply(TWO_MISSING_TAGS, edits(&quick[0], &uri)).contains(tag),
            "{tag}: {quick:#?}"
        );
    }

    client.shutdown();
}

#[test]
fn test_a_stale_diagnostic_gets_no_quick_fix() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, path, source) = undocumented_case(temp.path());
    let (mut client, uri, published) = open_text(&root, &path, &source);
    let stale = with_code(&published, "missing-doc");
    assert_eq!(stale.len(), 1, "{published}");

    // Two lines above shift every finding down; the old range now covers other text.
    change_range(&mut client, &uri, 2, 0, 0, 0, 0, "// one\n// two\n");
    let edited = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));
    let current = with_code(&edited, "missing-doc");
    assert_eq!(current.len(), 1, "{edited}");
    assert_ne!(current[0]["range"], stale[0]["range"]);

    let quick = actions(&code_action_result(
        &mut client,
        &uri,
        &stale,
        &["quickfix"],
    ));
    assert_eq!(quick, Vec::<Value>::new());

    let quick = actions(&code_action_result(
        &mut client,
        &uri,
        &current,
        &["quickfix"],
    ));
    assert_eq!(quick.len(), 1, "{quick:#?}");

    client.shutdown();
}

#[test]
fn test_only_source_fix_all_selects_the_safe_fix_all_alone() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, path, source) = undocumented_case(temp.path());
    let (mut client, uri, published) = open_text(&root, &path, &source);

    let found = actions(&code_action_result(
        &mut client,
        &uri,
        &lint(&published),
        &["source.fixAll"],
    ));
    let kinds: Vec<&str> = found.iter().map(kind).collect();
    assert_eq!(kinds, [FIX_ALL], "{found:#?}");

    client.shutdown();
}

#[test]
fn test_a_document_outside_any_compact_toml_has_no_lint_and_no_actions() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, _, source) = undocumented_case(temp.path());
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).expect("the directory is creatable");
    let path = outside.join(UNDOCUMENTED);
    std::fs::write(&path, &source).expect("the source is writable");
    let (mut client, uri, published) = open_text(&root, &path, &source);

    assert_eq!(lint(&published), Vec::<Value>::new(), "{published}");
    assert_eq!(code_action_result(&mut client, &uri, &[], &[]), Value::Null);

    client.shutdown();
}

#[test]
fn test_deleting_compact_toml_turns_lint_off_for_an_open_document() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, path, source) = undocumented_case(temp.path());
    let (mut client, uri, published) = open_text(&root, &path, &source);
    assert!(!lint(&published).is_empty(), "{published}");

    std::fs::remove_file(root.join("compact.toml")).expect("the config is removable");
    change_range(&mut client, &uri, 2, 0, 0, 0, 0, "// edit\n");
    let edited = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));

    assert_eq!(lint(&edited), Vec::<Value>::new(), "{edited}");
    assert_eq!(
        code_action_result(&mut client, &uri, &lint(&published), &[]),
        Value::Null
    );

    client.shutdown();
}

#[test]
fn test_a_non_file_uri_has_no_lint_and_no_actions() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, _, source) = undocumented_case(temp.path());
    let mut client = LspClient::start();
    initialize(&mut client, &uri_of(&root));
    let uri = "untitled:Untitled-1";

    open(&mut client, uri, &source);
    let published = client.wait_for_publish_until(uri, |p| version(p) == Some(1));

    assert_eq!(lint(&published), Vec::<Value>::new(), "{published}");
    assert_eq!(code_action_result(&mut client, uri, &[], &[]), Value::Null);

    client.shutdown();
}

#[test]
fn test_reopening_a_document_does_not_resurrect_its_old_lint() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, path, source) = undocumented_case(temp.path());
    let (mut client, uri, published) = open_text(&root, &path, &source);
    assert_eq!(with_code(&published, "missing-doc").len(), 1, "{published}");

    close(&mut client, &uri);
    let closed = client.wait_for_publish_until(&uri, |p| version(p).is_none());
    assert_eq!(closed["diagnostics"], json!([]), "{closed}");

    let documented = "pragma language_version >= 0.23.0;\n\n\
                      /**\n * @description A clean ledger.\n */\n\
                      export ledger clean: Field;\n";
    open(&mut client, &uri, documented);
    let reopened = client.wait_for_publish_until(&uri, |p| version(p) == Some(1));
    assert_eq!(lint(&reopened), Vec::<Value>::new(), "{reopened}");

    change_full(&mut client, &uri, 2, documented);
    let edited = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));
    assert_eq!(lint(&edited), Vec::<Value>::new(), "{edited}");

    client.shutdown();
}

#[test]
fn test_crlf_document_ranges_and_fix_edits_agree() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (root, path, source) = undocumented_case(temp.path());
    let windows = source.replace('\n', "\r\n");
    std::fs::write(&path, &windows).expect("the source is writable");
    let (mut client, uri, published) = open_text(&root, &path, &windows);

    let missing = with_code(&published, "missing-doc");
    assert_eq!(missing.len(), 1, "{published}");
    assert_eq!(lsp_text(&windows, &missing[0]), "export ledger lintTotal");
    let forbidden = with_code(&published, "forbidden-tag");
    assert_eq!(forbidden.len(), 1, "{published}");
    assert_eq!(lsp_text(&windows, &forbidden[0]), "@return");

    let quick = actions(&code_action_result(
        &mut client,
        &uri,
        &forbidden,
        &["quickfix"],
    ));
    assert_eq!(quick.len(), 1, "{quick:#?}");
    assert_eq!(
        lsp_apply(&windows, edits(&quick[0], &uri)),
        windows.replace("@return ", "@returns ")
    );

    let quick = actions(&code_action_result(
        &mut client,
        &uri,
        &missing,
        &["quickfix"],
    ));
    assert_eq!(quick.len(), 1, "{quick:#?}");
    let fixed = lsp_apply(&windows, edits(&quick[0], &uri));
    assert!(!fixed.replace("\r\n", "").contains('\n'), "{fixed:?}");

    change_full(&mut client, &uri, 2, &fixed);
    let republished = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));
    assert_eq!(with_code(&republished, "missing-doc"), Vec::<Value>::new());

    client.shutdown();
}
