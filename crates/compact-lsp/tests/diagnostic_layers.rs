//! Layered diagnostics: each producer replaces only its own layer, and every
//! publish carries the merge plus the document version.

mod common;

use std::time::Duration;

use common::{
    LspClient, change_burst, change_full, change_range, close, initialize, open, require_compiler,
    save, slow_compiler,
};
use serde_json::Value;

const SYNTAX_BROKEN: &str =
    "import CompactStandardLibrary;\n\nexport circuit alpha(): Uint<64> {\n  return 1 +;\n}\n";
const SYNTAX_FIXED: &str =
    "import CompactStandardLibrary;\n\nexport circuit alpha(): Uint<64> {\n  return 1;\n}\n";
const UNBOUND: &str =
    "import CompactStandardLibrary;\n\nexport circuit ok(): Uint<8> {\n  return noSuchSymbol;\n}\n";
/// How long the slow compiler sleeps on a marked source.
const SLOW_SECONDS: u64 = 3;
const UNBOUND_FIXED: &str =
    "\nimport CompactStandardLibrary;\n\nexport circuit ok(): Uint<8> {\n  return 1;\n}\n";

fn start_client(root: &std::path::Path) -> LspClient {
    let mut client = LspClient::start();
    let root_uri = format!("file://{}", root.display()).replace(' ', "%20");
    initialize(&mut client, &root_uri);
    client
}

/// A client whose compiler sleeps `seconds` on a source containing `needle`.
fn start_slow_client(root: &std::path::Path, needle: &str, seconds: u32) -> LspClient {
    let compiler = slow_compiler(root, needle, seconds);
    let compiler = compiler.to_str().expect("a UTF-8 temp path");
    let mut client = LspClient::start_with_env(&[("COMPACT_COMPILER", compiler)]);
    initialize(&mut client, &format!("file://{}", root.display()));
    client
}

/// A client whose compiler is a stub: for each source it reports one error,
/// `compiled <mark>`, where `<mark>` follows `MARK_` in the source. A source
/// containing `SLOW` first creates `<root>/started-<mark>`, then sleeps
/// `SLOW_SECONDS`.
fn start_stub_client(root: &std::path::Path) -> LspClient {
    let body = root.join("stub-compactc.sh");
    let script = root.join("stub-compactc");
    let marker = root.join("started-");
    std::fs::write(
        &body,
        format!(
            "#!/bin/sh\n\
             for arg; do\n\
             \x20 case \"$arg\" in\n\
             \x20   *.compact)\n\
             \x20     mark=$(sed -n 's/.*MARK_\\([A-Za-z]*\\).*/\\1/p' \"$arg\" | head -n 1)\n\
             \x20     if grep -q SLOW \"$arg\"; then touch '{}'\"$mark\"; sleep {SLOW_SECONDS}; fi\n\
             \x20     echo \"Exception: $(basename \"$arg\") line 1 char 1: compiled $mark\" >&2 ;;\n\
             \x20 esac\n\
             done\n\
             exit 1\n",
            marker.display()
        ),
    )
    .expect("write the stub");
    // `install` writes the executable from a child process, so no write fd
    // of this test process can make the server's exec fail with ETXTBSY.
    let installed = std::process::Command::new("install")
        .args(["-m", "755"])
        .arg(&body)
        .arg(&script)
        .status()
        .expect("run install");
    assert!(installed.success(), "install the stub");

    let compiler = script.to_str().expect("a UTF-8 temp path");
    let mut client = LspClient::start_with_env(&[("COMPACT_COMPILER", compiler)]);
    initialize(&mut client, &format!("file://{}", root.display()));
    client
}

fn wait_for_file(path: &std::path::Path) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !path.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn compiled_marks(params: &Value) -> Vec<String> {
    from_source(params, "compactc")
        .into_iter()
        .filter_map(|d| d.get("message").and_then(Value::as_str))
        .filter_map(|m| m.split("compiled ").nth(1).map(str::to_string))
        .collect()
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
fn test_compiler_layer_for_a_path_with_a_space() {
    if !require_compiler() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("with space");
    std::fs::create_dir(&root).expect("create the spaced directory");
    let path = root.join("unbound.compact");
    std::fs::write(&path, UNBOUND).expect("write fixture");
    let uri = format!("file://{}", path.display()).replace(' ', "%20");
    let mut client = start_client(&root);

    open(&mut client, &uri, UNBOUND);
    let opened = client.wait_for_publish_until(&uri, |_| true);
    assert_eq!(unbound_lines(&opened), [3], "{opened}");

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
    let mut client = start_slow_client(temp.path(), "return 1;", SLOW_SECONDS as u32);

    open(&mut client, &uri, SYNTAX_FIXED);
    client.wait_for_publish_until(&uri, |_| true);
    change_full(&mut client, &uri, 3, SYNTAX_FIXED);
    client.wait_for_publish_until(&uri, |p| version(p) == Some(3));

    // The save compiles for version 3 while the close and the reopen land, and its
    // result arrives last.
    save(&mut client, &uri);
    close(&mut client, &uri);
    client.wait_for_publish_until(&uri, |p| version(p).is_none() && diagnostics(p).is_empty());

    open(&mut client, &uri, SYNTAX_BROKEN);
    let reopened = client.wait_for_publish_until(&uri, |p| version(p) == Some(1));
    assert!(
        !from_source(&reopened, "compact-syntax").is_empty(),
        "{reopened}"
    );

    let later = client.publishes_within(&uri, Duration::from_secs(SLOW_SECONDS + 2));
    assert!(
        later.iter().all(|p| version(p) == Some(1)),
        "the closed version's result was published: {later:#?}"
    );

    client.shutdown();
}

#[test]
fn test_change_burst_ends_on_the_last_text() {
    if !require_compiler() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("burst.compact");
    std::fs::write(&path, UNBOUND_FIXED).expect("write fixture");
    let uri = format!("file://{}", path.display());
    let mut client = start_client(temp.path());

    open(&mut client, &uri, UNBOUND_FIXED);
    client.wait_for_publish_until(&uri, |_| true);

    let first = format!("{UNBOUND_FIXED}// edit 0\n");
    let second = format!("{UNBOUND_FIXED}// edit 1\n");
    change_burst(
        &mut client,
        &uri,
        &[(2, &first), (3, &second), (4, UNBOUND), (5, UNBOUND_FIXED)],
    );

    let publishes = client.publishes_within(&uri, Duration::from_secs(6));
    let last = publishes.last().expect("the burst publishes");
    assert_eq!(version(last), Some(5), "{publishes:#?}");
    assert!(
        from_source(last, "compactc").is_empty(),
        "a superseded text's compiler result won: {publishes:#?}"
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

#[test]
fn test_a_pass_from_a_closed_session_is_dropped_after_reopen_at_the_same_version() {
    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("session.compact");
    let first = "// SLOW MARK_first\n";
    std::fs::write(&path, first).expect("write fixture");
    let uri = format!("file://{}", path.display());
    let mut client = start_stub_client(temp.path());

    open(&mut client, &uri, first);
    client.wait_for_publish_until(&uri, |p| compiled_marks(p) == ["first"]);
    std::fs::remove_file(temp.path().join("started-first")).expect("reset the marker");

    // The save compiles the first session's text; the close and the reopen at
    // the same version land while it runs.
    save(&mut client, &uri);
    wait_for_file(&temp.path().join("started-first"));
    close(&mut client, &uri);
    client.wait_for_publish_until(&uri, |p| version(p).is_none());
    open(&mut client, &uri, "// MARK_second\n");
    client.wait_for_publish_until(&uri, |p| compiled_marks(p) == ["second"]);

    let later = client.publishes_within(&uri, Duration::from_secs(SLOW_SECONDS + 2));
    assert!(
        later.iter().all(|p| compiled_marks(p) == ["second"]),
        "the closed session's result was published: {later:#?}"
    );

    client.shutdown();
}

#[test]
fn test_a_disk_pass_is_dropped_once_the_document_opens() {
    let temp = tempfile::tempdir().expect("tempdir");
    let lib_path = temp.path().join("lib.compact");
    let main_path = temp.path().join("main.compact");
    let lib_src = "// MARK_lib\n";
    std::fs::write(&lib_path, lib_src).expect("write lib");
    std::fs::write(&main_path, "import \"./lib\";\n// SLOW MARK_disk\n").expect("write main");
    let lib_uri = format!("file://{}", lib_path.display());
    let main_uri = format!("file://{}", main_path.display());
    let mut client = start_stub_client(temp.path());
    client.wait_for_log_message("server ready");

    open(&mut client, &lib_uri, lib_src);
    client.wait_for_publish_until(&lib_uri, |_| true);

    // Saving the library recompiles the closed dependent from disk; the
    // dependent opens with other text while that compile runs.
    save(&mut client, &lib_uri);
    wait_for_file(&temp.path().join("started-disk"));
    open(
        &mut client,
        &main_uri,
        "import \"./lib\";\n// MARK_buffer\n",
    );
    client.wait_for_publish_until(&main_uri, |p| compiled_marks(p) == ["buffer"]);

    let later = client.publishes_within(&main_uri, Duration::from_secs(SLOW_SECONDS + 2));
    assert!(
        later.iter().all(|p| compiled_marks(p) == ["buffer"]),
        "the disk text's result replaced the open buffer's: {later:#?}"
    );

    client.shutdown();
}
