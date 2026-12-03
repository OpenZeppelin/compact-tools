//! compact-lint code actions: per-diagnostic quick fixes and the two fix-all kinds.

mod common;

use std::path::{Path, PathBuf};

use common::{LspClient, apply_text_edits, change_full, copy_lint_case, initialize, open};
use compact_lint::buffer::{self, Session};
use serde_json::{Value, json};

const UNDOCUMENTED: &str = "Undocumented.compact";
const FIX_ALL: &str = "source.fixAll.compact-lint";
const FIX_ALL_WITH_PLACEHOLDERS: &str = "source.compact-lint.fixAllWithPlaceholders";

/// The value an inserted constraints annotation carries.
const UNMEASURED: &str = "k=?, rows=?";

/// A server with the `undocumented` case open at version 1, plus its first publish.
struct Opened {
    client: LspClient,
    root: PathBuf,
    uri: String,
    source: String,
    published: Value,
    _temp: tempfile::TempDir,
}

fn open_undocumented() -> Opened {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let uri = format!("file://{}", path.display());
    let source = std::fs::read_to_string(&path).expect("the fixture is readable");

    let mut client = LspClient::start();
    initialize(&mut client, &format!("file://{}", root.display()));
    open(&mut client, &uri, &source);
    let published = client.wait_for_publish_until(&uri, |p| version(p) == Some(1));
    Opened {
        client,
        root,
        uri,
        source,
        published,
        _temp: temp,
    }
}

fn version(params: &Value) -> Option<i64> {
    params.get("version").and_then(Value::as_i64)
}

fn lint_with_code(params: &Value, code: &str) -> Vec<Value> {
    params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|d| {
                    d.get("source").and_then(Value::as_str) == Some("compact-lint")
                        && d.get("code").and_then(Value::as_str) == Some(code)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn the_diagnostic(params: &Value, code: &str) -> Value {
    let matching = lint_with_code(params, code);
    assert_eq!(matching.len(), 1, "one {code} in {params}");
    matching.into_iter().next().expect("one diagnostic")
}

fn code_actions(
    opened: &mut Opened,
    range: &Value,
    diagnostics: &[Value],
    only: &[&str],
) -> Vec<Value> {
    let response = opened.client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": opened.uri },
            "range": range,
            "context": { "diagnostics": diagnostics, "only": only }
        }),
    );
    response
        .get("result")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("a code action list: {response}"))
}

fn kind(action: &Value) -> &str {
    action.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn edits<'a>(action: &'a Value, uri: &str) -> &'a [Value] {
    action
        .get("edit")
        .and_then(|edit| edit.get("changes"))
        .and_then(|changes| changes.get(uri))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("edits for {uri}: {action}"))
}

fn whole_file() -> Value {
    json!({
        "start": { "line": 0, "character": 0 },
        "end": { "line": 0, "character": 0 }
    })
}

fn the_action(actions: &[Value], wanted: &str) -> Value {
    let matching: Vec<&Value> = actions.iter().filter(|a| kind(a) == wanted).collect();
    assert_eq!(matching.len(), 1, "one {wanted} in {actions:#?}");
    matching[0].clone()
}

fn loaded_config(root: &Path) -> buffer::LoadedConfig {
    buffer::load(&root.join("compact.toml"))
        .expect("the config loads")
        .expect("the config has a [lint] table")
}

#[test]
fn test_missing_doc_quick_fix_removes_the_diagnostic() {
    let mut opened = open_undocumented();
    let missing = the_diagnostic(&opened.published, "missing-doc");

    let actions = code_actions(
        &mut opened,
        &missing["range"],
        std::slice::from_ref(&missing),
        &["quickfix"],
    );
    let action = the_action(&actions, "quickfix");
    assert_eq!(action.get("isPreferred"), Some(&json!(false)), "{action}");
    assert_eq!(
        action.get("diagnostics"),
        Some(&json!([missing])),
        "{action}"
    );
    assert!(
        action
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| title.contains("Insert a doc skeleton")),
        "{action}"
    );

    let fixed = apply_text_edits(&opened.source, edits(&action, &opened.uri));
    let uri = opened.uri.clone();
    change_full(&mut opened.client, &uri, 2, &fixed);
    let republished = opened
        .client
        .wait_for_publish_until(&uri, |p| version(p) == Some(2));
    assert!(
        lint_with_code(&republished, "missing-doc").is_empty(),
        "{republished}"
    );
    assert_eq!(
        lint_with_code(&republished, "forbidden-tag").len(),
        1,
        "{republished}"
    );

    opened.client.shutdown();
}

#[test]
fn test_safe_quick_fix_is_preferred() {
    let mut opened = open_undocumented();
    let forbidden = the_diagnostic(&opened.published, "forbidden-tag");

    let actions = code_actions(
        &mut opened,
        &forbidden["range"],
        std::slice::from_ref(&forbidden),
        &["quickfix"],
    );
    let action = the_action(&actions, "quickfix");
    assert_eq!(action.get("isPreferred"), Some(&json!(true)), "{action}");
    assert_eq!(
        apply_text_edits(&opened.source, edits(&action, &opened.uri)),
        opened.source.replace("@return ", "@returns ")
    );

    opened.client.shutdown();
}

#[test]
fn test_fix_all_safe_inserts_no_placeholder() {
    let mut opened = open_undocumented();
    let placeholder = loaded_config(&opened.root).config.fix.placeholder;
    // The missing-doc fix would insert the placeholder.
    assert_eq!(lint_with_code(&opened.published, "missing-doc").len(), 1);

    let actions = code_actions(&mut opened, &whole_file(), &[], &[FIX_ALL]);
    let action = the_action(&actions, FIX_ALL);
    let fix_edits = edits(&action, &opened.uri);

    for edit in fix_edits {
        let text = edit.get("newText").and_then(Value::as_str).unwrap_or("");
        assert!(!text.contains(&placeholder), "{placeholder} in {edit}");
        assert!(!text.contains(UNMEASURED), "{UNMEASURED} in {edit}");
    }
    let fixed = apply_text_edits(&opened.source, fix_edits);
    assert_eq!(fixed, opened.source.replace("@return ", "@returns "));

    opened.client.shutdown();
}

#[test]
fn test_fix_all_with_placeholders_equals_session_fix_all() {
    let mut opened = open_undocumented();
    let config = loaded_config(&opened.root);
    let mut expected = opened.source.clone();
    for replacement in Session::new()
        .expect("the bundled grammar loads")
        .fix_all(Path::new(UNDOCUMENTED), &opened.source, &config, false)
        .expect("the buffer fixes")
        .iter()
        .rev()
    {
        expected.replace_range(replacement.range.clone(), &replacement.text);
    }
    assert!(expected.contains(&config.config.fix.placeholder));

    let actions = code_actions(
        &mut opened,
        &whole_file(),
        &[],
        &[FIX_ALL_WITH_PLACEHOLDERS],
    );
    let action = the_action(&actions, FIX_ALL_WITH_PLACEHOLDERS);

    assert_eq!(
        apply_text_edits(&opened.source, edits(&action, &opened.uri)),
        expected
    );

    opened.client.shutdown();
}

#[test]
fn test_only_separates_quick_fixes_from_source_actions() {
    let mut opened = open_undocumented();
    let diagnostics = [
        the_diagnostic(&opened.published, "missing-doc"),
        the_diagnostic(&opened.published, "forbidden-tag"),
    ];

    let quick = code_actions(&mut opened, &whole_file(), &diagnostics, &["quickfix"]);
    assert_eq!(quick.len(), 2, "{quick:#?}");
    assert!(quick.iter().all(|a| kind(a) == "quickfix"), "{quick:#?}");

    let source = code_actions(&mut opened, &whole_file(), &diagnostics, &["source"]);
    let kinds: Vec<&str> = source.iter().map(kind).collect();
    assert_eq!(kinds, [FIX_ALL], "{source:#?}");

    let ours = code_actions(
        &mut opened,
        &whole_file(),
        &diagnostics,
        &["source.compact-lint"],
    );
    let kinds: Vec<&str> = ours.iter().map(kind).collect();
    assert_eq!(kinds, [FIX_ALL_WITH_PLACEHOLDERS], "{ours:#?}");

    opened.client.shutdown();
}
