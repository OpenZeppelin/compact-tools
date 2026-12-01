//! Layered diagnostics: each producer replaces only its own layer, and every
//! publish carries the merge plus the document version.

mod common;

use common::{
    LspClient, change_full, change_range, close, initialize, open, require_compiler, save,
};
use serde_json::Value;

const SYNTAX_BROKEN: &str =
    "import CompactStandardLibrary;\n\nexport circuit alpha(): Uint<64> {\n  return 1 +;\n}\n";
const SYNTAX_FIXED: &str =
    "import CompactStandardLibrary;\n\nexport circuit alpha(): Uint<64> {\n  return 1;\n}\n";
const UNBOUND: &str =
    "import CompactStandardLibrary;\n\nexport circuit ok(): Uint<8> {\n  return noSuchSymbol;\n}\n";
const UNBOUND_FIXED: &str =
    "\nimport CompactStandardLibrary;\n\nexport circuit ok(): Uint<8> {\n  return 1;\n}\n";

fn start_client(root: &std::path::Path) -> LspClient {
    let mut client = LspClient::start();
    initialize(&mut client, &format!("file://{}", root.display()));
    client
}

fn diagnostics(params: &Value) -> Vec<Value> {
    params
        .get("diagnostics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn version(params: &Value) -> Option<i64> {
    params.get("version").and_then(Value::as_i64)
}

fn from_source<'a>(params: &'a Value, source: &str) -> Vec<&'a Value> {
    params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|d| d.get("source").and_then(Value::as_str) == Some(source))
                .collect()
        })
        .unwrap_or_default()
}

/// Start lines of the `compactc` diagnostics that mention `noSuchSymbol`.
fn unbound_lines(params: &Value) -> Vec<u64> {
    from_source(params, "compactc")
        .into_iter()
        .filter(|d| {
            d.get("message")
                .and_then(Value::as_str)
                .is_some_and(|m| m.contains("unbound identifier noSuchSymbol"))
        })
        .filter_map(|d| d.pointer("/range/start/line").and_then(Value::as_u64))
        .collect()
}

#[test]
fn test_syntax_error_survives_keystroke_and_clears_when_fixed() {
    let temp = tempfile::tempdir().expect("tempdir");
    let uri = format!("file://{}/main.compact", temp.path().display());
    let mut client = start_client(temp.path());

    open(&mut client, &uri, SYNTAX_BROKEN);
    let opened = client.wait_for_publish_until(&uri, |_| true);
    assert_eq!(version(&opened), Some(1), "{opened}");
    assert!(
        !from_source(&opened, "compact-syntax").is_empty(),
        "{opened}"
    );

    // A keystroke elsewhere keeps the error.
    change_range(&mut client, &uri, 2, 0, 0, 0, 0, "// edit\n");
    let edited = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));
    assert!(
        !from_source(&edited, "compact-syntax").is_empty(),
        "{edited}"
    );

    // The first publish after the fix already drops the syntax layer.
    change_full(&mut client, &uri, 3, SYNTAX_FIXED);
    let fixed = client.wait_for_publish_until(&uri, |p| version(p) == Some(3));
    assert!(from_source(&fixed, "compact-syntax").is_empty(), "{fixed}");

    client.shutdown();
}

#[test]
fn test_compiler_layer_kept_on_keystroke_until_debounced_pass() {
    if !require_compiler() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("unbound.compact");
    std::fs::write(&path, UNBOUND).expect("write fixture");
    let uri = format!("file://{}", path.display());
    let mut client = start_client(temp.path());

    open(&mut client, &uri, UNBOUND);
    let opened = client.wait_for_publish_until(&uri, |_| true);
    assert_eq!(unbound_lines(&opened), [3], "{opened}");

    // Inserting a line above the error: the immediate publish keeps the
    // compiler layer computed for version 1, so the error is still on line 3.
    change_range(&mut client, &uri, 2, 0, 0, 0, 0, "\n");
    let kept = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));
    assert_eq!(unbound_lines(&kept), [3], "{kept}");

    // The debounced pass recompiles and moves it to line 4.
    let recompiled = client.wait_for_publish_until(&uri, |p| unbound_lines(p) == [4]);
    assert_eq!(version(&recompiled), Some(2), "{recompiled}");

    // Fixing it keeps the stale compiler layer until the next debounced pass.
    change_full(&mut client, &uri, 3, UNBOUND_FIXED);
    let stale = client.wait_for_publish_until(&uri, |p| version(p) == Some(3));
    assert_eq!(unbound_lines(&stale), [4], "{stale}");

    let cleared = client.wait_for_publish_until(&uri, |p| from_source(p, "compactc").is_empty());
    assert_eq!(version(&cleared), Some(3), "{cleared}");
    assert!(diagnostics(&cleared).is_empty(), "{cleared}");

    client.shutdown();
}

#[test]
fn test_did_close_publishes_empty_list() {
    let temp = tempfile::tempdir().expect("tempdir");
    let uri = format!("file://{}/main.compact", temp.path().display());
    let mut client = start_client(temp.path());

    open(&mut client, &uri, SYNTAX_BROKEN);
    let opened = client.wait_for_publish_until(&uri, |_| true);
    assert!(!diagnostics(&opened).is_empty(), "{opened}");

    close(&mut client, &uri);
    let closed = client.wait_for_publish_until(&uri, |_| true);
    assert!(diagnostics(&closed).is_empty(), "{closed}");
    assert_eq!(closed.get("version"), None, "{closed}");

    client.shutdown();
}

#[test]
fn test_reopen_after_close_during_save_publishes() {
    if !require_compiler() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("reopen.compact");
    std::fs::write(&path, SYNTAX_FIXED).expect("write fixture");
    let uri = format!("file://{}", path.display());
    let mut client = start_client(temp.path());

    open(&mut client, &uri, SYNTAX_FIXED);
    client.wait_for_publish_until(&uri, |_| true);
    change_full(&mut client, &uri, 3, SYNTAX_FIXED);
    client.wait_for_publish_until(&uri, |p| version(p) == Some(3));

    // The save compiles for version 3 while the close lands.
    save(&mut client, &uri);
    close(&mut client, &uri);
    client.wait_for_publish_until(&uri, |p| version(p).is_none() && diagnostics(p).is_empty());

    open(&mut client, &uri, SYNTAX_BROKEN);
    let reopened = client.wait_for_publish_until(&uri, |p| version(p) == Some(1));
    assert!(
        !from_source(&reopened, "compact-syntax").is_empty(),
        "{reopened}"
    );

    client.shutdown();
}

#[test]
fn test_dependent_republish_keeps_open_syntax_layer() {
    let temp = tempfile::tempdir().expect("tempdir");
    let lib_path = temp.path().join("lib.compact");
    let main_path = temp.path().join("main.compact");
    let lib_src = "export circuit one(): Uint<64> {\n  return 1;\n}\n";
    let main_src =
        "import \"./lib\";\n\nexport circuit alpha(): Uint<64> {\n  return one() +;\n}\n";
    std::fs::write(&lib_path, lib_src).expect("write lib");
    std::fs::write(&main_path, main_src).expect("write main");
    let lib_uri = format!("file://{}", lib_path.display());
    let main_uri = format!("file://{}", main_path.display());

    let mut client = start_client(temp.path());
    client.wait_for_log_message("server ready");

    open(&mut client, &main_uri, main_src);
    let opened = client.wait_for_publish_until(&main_uri, |_| true);
    assert!(
        !from_source(&opened, "compact-syntax").is_empty(),
        "{opened}"
    );
    open(&mut client, &lib_uri, lib_src);
    client.wait_for_publish_until(&lib_uri, |_| true);

    save(&mut client, &lib_uri);
    let republished = client.wait_for_publish_until(&main_uri, |_| true);
    assert_eq!(version(&republished), Some(1), "{republished}");
    assert_eq!(
        from_source(&republished, "compact-syntax"),
        from_source(&opened, "compact-syntax"),
        "{republished}"
    );

    client.shutdown();
}
