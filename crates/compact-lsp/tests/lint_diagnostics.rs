//! compact-lint diagnostics: the lint layer published beside syntax and compiler.

mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    LspClient, change_range, close, copy_lint_case, initialize, initialize_with_options, open,
    require_compiler,
};
use serde_json::{Value, json};

const UNDOCUMENTED: &str = "Undocumented.compact";

/// The line holding `/* Größe → 日本 */ export ledger lintTotal: Field;`.
const LEDGER_LINE: u32 = 7;

fn start_client(root: &Path) -> LspClient {
    let mut client = LspClient::start();
    initialize(&mut client, &uri_of(root));
    client
}

fn uri_of(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("the fixture is readable")
}

/// Open `path` and return the first publish for its version 1.
fn open_file(client: &mut LspClient, path: &Path) -> Value {
    let uri = uri_of(path);
    open(client, &uri, &read(path));
    client.wait_for_publish_until(&uri, |p| version(p) == Some(1))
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

fn with_code<'a>(params: &'a Value, code: &str) -> Vec<&'a Value> {
    from_source(params, "compact-lint")
        .into_iter()
        .filter(|d| d.get("code").and_then(Value::as_str) == Some(code))
        .collect()
}

fn severity(diagnostic: &Value) -> Option<i64> {
    diagnostic.get("severity").and_then(Value::as_i64)
}

/// Rewrite `compact.toml` under `root` and move its mtime `minutes` ahead, so a cache
/// keyed on the stamp cannot miss the edit on a coarse-grained filesystem clock.
fn rewrite_config(root: &Path, from: &str, to: &str, minutes: u64) {
    let path = root.join("compact.toml");
    let text = read(&path);
    assert!(text.contains(from), "{from} is in {}", path.display());
    std::fs::write(&path, text.replace(from, to)).expect("the config is writable");
    let modified = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("the config has an mtime");
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(modified + Duration::from_secs(60 * minutes)))
        .expect("the mtime is settable");
}

/// Insert a comment line at the top, shifting every finding down one line.
fn keystroke(client: &mut LspClient, path: &Path, version: i32) -> Value {
    let uri = uri_of(path);
    change_range(client, &uri, version, 0, 0, 0, 0, "// edit\n");
    client.wait_for_publish_until(&uri, |p| self::version(p) == Some(i64::from(version)))
}

#[test]
fn test_missing_doc_is_published_at_its_utf16_range() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    let missing = with_code(&opened, "missing-doc");
    assert_eq!(missing.len(), 1, "{opened}");
    let diagnostic = missing[0];

    let source = read(&path);
    let line = source
        .lines()
        .nth(LEDGER_LINE as usize)
        .expect("the ledger line exists");
    let head = "export ledger lintTotal";
    let byte_column = line.find(head).expect("the ledger is on the line");
    let utf16_column = line[..byte_column].encode_utf16().count();
    assert_ne!(byte_column, utf16_column, "the line holds non-ASCII text");

    assert_eq!(
        diagnostic.get("range"),
        Some(&json!({
            "start": { "line": LEDGER_LINE, "character": utf16_column },
            "end": { "line": LEDGER_LINE, "character": utf16_column + head.len() }
        })),
        "{diagnostic}"
    );
    assert_eq!(severity(diagnostic), Some(1), "{diagnostic}");
    assert_eq!(
        diagnostic.get("data"),
        Some(&json!({ "rule": "missing-doc", "version": 1 })),
        "{diagnostic}"
    );
    assert_eq!(
        diagnostic.get("message").and_then(Value::as_str),
        Some(
            "Ledger `lintTotal` has no doc comment.\n\
             Add a doc comment above it, or run compact-lint fix."
        ),
        "{diagnostic}"
    );

    client.shutdown();
}

#[test]
fn test_keystroke_publishes_syntax_and_lint_together() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let uri = uri_of(&path);
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    assert!(
        from_source(&opened, "compact-syntax").is_empty(),
        "{opened}"
    );

    // Break the circuit body: the syntax layer reports it, and the doc rules still run
    // because the defect is inside a body.
    let source = read(&path);
    let (line, character) = common::position_of(&source, "value + value;");
    change_range(
        &mut client,
        &uri,
        2,
        line,
        character,
        line,
        character + "value + value".len() as u32,
        "value +",
    );
    let edited = client.wait_for_publish_until(&uri, |p| version(p) == Some(2));

    assert!(
        !from_source(&edited, "compact-syntax").is_empty(),
        "{edited}"
    );
    let missing = with_code(&edited, "missing-doc");
    assert_eq!(missing.len(), 1, "{edited}");
    assert_eq!(
        missing[0].pointer("/data/version").and_then(Value::as_i64),
        Some(2),
        "{edited}"
    );

    client.shutdown();
}

#[test]
fn test_keystroke_keeps_the_compiler_layer_beside_lint() {
    if !require_compiler() {
        return;
    }

    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join("LintCompiler.compact");
    std::fs::write(
        &path,
        "import CompactStandardLibrary;\n\nexport ledger lintCompilerTotal: Field;\n\n\
         /**\n * @description Returns an unbound name.\n */\n\
         export circuit lintUnbound(): Field {\n  return noSuchSymbol;\n}\n",
    )
    .expect("the source is writable");
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    assert!(!from_source(&opened, "compactc").is_empty(), "{opened}");
    assert_eq!(with_code(&opened, "missing-doc").len(), 1, "{opened}");

    // The immediate publish keeps the compiler layer computed for version 1.
    let edited = keystroke(&mut client, &path, 2);
    assert_eq!(
        from_source(&edited, "compactc"),
        from_source(&opened, "compactc"),
        "{edited}"
    );
    let missing = with_code(&edited, "missing-doc");
    assert_eq!(missing.len(), 1, "{edited}");
    assert_eq!(
        missing[0]
            .pointer("/range/start/line")
            .and_then(Value::as_u64),
        Some(3),
        "{edited}"
    );

    client.shutdown();
}

#[test]
fn test_compact_toml_edits_set_the_published_level() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    let missing = with_code(&opened, "missing-doc");
    assert_eq!(missing.len(), 1, "{opened}");
    assert_eq!(severity(missing[0]), Some(1), "{opened}");

    rewrite_config(
        &root,
        "missing-doc = \"error\"",
        "missing-doc = \"warn\"",
        1,
    );
    let warned = keystroke(&mut client, &path, 2);
    let missing = with_code(&warned, "missing-doc");
    assert_eq!(missing.len(), 1, "{warned}");
    assert_eq!(severity(missing[0]), Some(2), "{warned}");

    rewrite_config(&root, "missing-doc = \"warn\"", "missing-doc = \"off\"", 2);
    let silenced = keystroke(&mut client, &path, 3);
    assert!(with_code(&silenced, "missing-doc").is_empty(), "{silenced}");
    assert_eq!(with_code(&silenced, "forbidden-tag").len(), 1, "{silenced}");

    client.shutdown();
}

#[test]
fn test_a_same_size_compact_toml_edit_with_its_mtime_kept_applies() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let config = root.join("compact.toml");
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    let missing = with_code(&opened, "missing-doc");
    assert_eq!(missing.len(), 1, "{opened}");
    assert_eq!(severity(missing[0]), Some(1), "{opened}");

    let before = std::fs::metadata(&config).expect("the config exists");
    let text = read(&config);
    let edited = text.replace("missing-doc = \"error\"", "missing-doc = \"warn\" ");
    assert_ne!(edited, text, "the config sets missing-doc to error");
    assert_eq!(edited.len(), text.len());
    std::fs::write(&config, edited).expect("the config is writable");
    std::fs::File::options()
        .write(true)
        .open(&config)
        .and_then(|file| file.set_modified(before.modified()?))
        .expect("the mtime is settable");

    let warned = keystroke(&mut client, &path, 2);
    let missing = with_code(&warned, "missing-doc");
    assert_eq!(missing.len(), 1, "{warned}");
    assert_eq!(severity(missing[0]), Some(2), "{warned}");

    client.shutdown();
}

#[test]
fn test_unconfigured_excluded_and_fragment_files_publish_no_lint() {
    let temp = tempfile::tempdir().expect("tempdir");
    let undocumented = copy_lint_case(temp.path(), "undocumented");
    let no_lint_table = copy_lint_case(temp.path(), "no-lint-table");
    let no_config = temp.path().join("no-config");
    std::fs::create_dir_all(&no_config).expect("the directory is creatable");
    std::fs::copy(
        no_lint_table.join("Plain.compact"),
        no_config.join("Plain.compact"),
    )
    .expect("the source is copyable");
    let mut client = start_client(temp.path());

    for path in [
        no_config.join("Plain.compact"),
        no_lint_table.join("Plain.compact"),
        undocumented.join("excluded/Skipped.compact"),
        undocumented.join("Mock.fragment.compact"),
    ] {
        let opened = open_file(&mut client, &path);
        assert!(
            from_source(&opened, "compact-lint").is_empty(),
            "{}: {opened}",
            path.display()
        );
    }

    // The same server lints a selected file, so the silence above is the selection.
    let opened = open_file(&mut client, &undocumented.join(UNDOCUMENTED));
    assert!(!from_source(&opened, "compact-lint").is_empty(), "{opened}");

    client.shutdown();
}

#[test]
fn test_malformed_compact_toml_warns_once() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "malformed");
    let path = root.join("Malformed.compact");
    let uri = uri_of(&path);
    let mut client = start_client(&root);

    let is_publish_at = |version: i64| {
        let uri = uri.clone();
        move |message: &Value| {
            message.get("method") == Some(&json!("textDocument/publishDiagnostics"))
                && message.pointer("/params/uri").and_then(Value::as_str) == Some(uri.as_str())
                && message.pointer("/params/version").and_then(Value::as_i64) == Some(version)
        }
    };

    open(&mut client, &uri, &read(&path));
    let mut received = client.collect_until(is_publish_at(1));
    change_range(&mut client, &uri, 2, 0, 0, 0, 0, "// edit\n");
    received.extend(client.collect_until(is_publish_at(2)));

    let warnings: Vec<&Value> = received
        .iter()
        .filter(|message| message.get("method") == Some(&json!("window/showMessage")))
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:#?}");
    assert_eq!(
        warnings[0].pointer("/params/type").and_then(Value::as_i64),
        Some(2),
        "{warnings:#?}"
    );
    let last = received.last().expect("a publish");
    assert!(
        from_source(&last["params"], "compact-lint").is_empty(),
        "{last}"
    );

    client.shutdown();
}

#[test]
fn test_lint_enable_false_turns_lint_off() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let mut client = LspClient::start();
    initialize_with_options(
        &mut client,
        &uri_of(&root),
        json!({ "lint": { "enable": false } }),
    );

    let opened = open_file(&mut client, &root.join(UNDOCUMENTED));
    assert!(from_source(&opened, "compact-lint").is_empty(), "{opened}");

    client.shutdown();
}

#[test]
fn test_comment_overrun_is_published_at_the_real_closer() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "overrun");
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &root.join("Overrun.compact"));

    assert!(
        from_source(&opened, "compact-syntax").is_empty(),
        "{opened}"
    );
    let lint = from_source(&opened, "compact-lint");
    assert_eq!(lint.len(), 1, "{opened}");
    assert_eq!(lint[0].get("code"), Some(&json!("parse")), "{opened}");
    // The first `*/` of `/** a **/`, which compactc closes the comment at.
    assert_eq!(
        lint[0].get("range"),
        Some(&json!({
            "start": { "line": 2, "character": 7 },
            "end": { "line": 2, "character": 9 }
        })),
        "{opened}"
    );

    client.shutdown();
}

#[test]
fn test_did_close_clears_lint_diagnostics() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = copy_lint_case(temp.path(), "undocumented");
    let path = root.join(UNDOCUMENTED);
    let uri = uri_of(&path);
    let mut client = start_client(&root);

    let opened = open_file(&mut client, &path);
    assert!(!from_source(&opened, "compact-lint").is_empty(), "{opened}");

    close(&mut client, &uri);
    let closed = client.wait_for_publish_until(&uri, |p| version(p).is_none());
    assert_eq!(closed.get("diagnostics"), Some(&json!([])), "{closed}");

    client.shutdown();
}
