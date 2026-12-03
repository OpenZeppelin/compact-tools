//! Sources past the engine's size and nesting guards, loaded through a real runtime on a
//! JS thread: each ends in an error the caller can match, never a panic or an abort.

mod support;

use std::io::Write;
use std::path::{Path, PathBuf};

use compact_engine::deno_core::v8;
use compact_engine::{EngineError, ScriptError, ScriptErrorKind};
use serde_json::{Value, json};

/// The bracket depth past which TypeScript and CommonJS sources never reach swc.
const NESTING_LIMIT: usize = 2_500;

fn script_error(error: EngineError) -> ScriptError {
    match error {
        EngineError::Script(error) => *error,
        other => panic!("not a script error: {other:?}"),
    }
}

/// A new file with `suffix` in `dir` holding `bytes`.
fn file_with(dir: &Path, suffix: &str, bytes: &[u8]) -> tempfile::NamedTempFile {
    let mut file = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(dir)
        .unwrap();
    file.write_all(bytes).unwrap();
    file
}

/// A sparse file of `length` zero bytes: nothing is written to disk.
fn sparse_file(dir: &Path, suffix: &str, length: usize) -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(dir)
        .unwrap();
    file.as_file()
        .set_len(u64::try_from(length).unwrap())
        .unwrap();
    file
}

/// `prefix`, then `depth` nested arrays around `1`, then `suffix`. V8 itself parses arrays
/// this deep, where it refuses parentheses.
fn nested(prefix: &str, depth: usize, suffix: &str) -> Vec<u8> {
    format!(
        "{prefix}{}1{}{suffix}",
        "[".repeat(depth),
        "]".repeat(depth)
    )
    .into_bytes()
}

/// Runs `source` as the main module of a runtime rooted at `root` on a JS thread.
fn run_main(root: PathBuf, source: String) -> Result<Value, EngineError> {
    compact_engine::run(move |builder| {
        let mut runtime = builder.project_root(root).build()?;
        runtime.run_main_code("main", source)?;
        support::eval_json(&mut runtime, "globalThis.out")
    })?
}

#[test]
fn a_source_over_the_v8_string_limit_is_refused_by_import_require_and_read_file_sync() {
    let dir = tempfile::tempdir().unwrap();
    let over = v8::String::MAX_LENGTH + 1;
    let esm = sparse_file(dir.path(), ".mjs", over);
    let cjs = sparse_file(dir.path(), ".cjs", over);
    let esm_path = esm.path().to_owned();
    let static_error = script_error(
        compact_engine::run({
            let root = dir.path().to_owned();
            move |builder| {
                let mut runtime = builder.project_root(root).build()?;
                runtime.run_main_module(&esm_path).map(drop)
            }
        })
        .unwrap()
        .unwrap_err(),
    );
    assert_eq!(static_error.kind, ScriptErrorKind::Load);
    assert_eq!(static_error.code.as_deref(), Some("ERR_STRING_TOO_LONG"));
    let name = esm
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        static_error.message.contains(&name),
        "{}",
        static_error.message
    );
    let codes = run_main(
        dir.path().to_owned(),
        format!(
            "import fs from 'node:fs';
             import {{ load }} from '{}';
             const code = (run) => {{ try {{ run(); return 'loaded'; }} catch (e) {{ return e.code; }} }};
             globalThis.out = [code(() => load('{cjs}')), code(() => fs.readFileSync('{cjs}', 'utf8'))];",
            support::fixture("api/requires.cjs").display(),
            cjs = cjs.path().display(),
        ),
    )
    .unwrap();
    assert_eq!(codes, json!(["ERR_STRING_TOO_LONG", "ERR_STRING_TOO_LONG"]));
}

#[test]
fn a_typescript_module_nested_2000_deep_loads_on_a_js_thread() {
    let dir = tempfile::tempdir().unwrap();
    let module = file_with(
        dir.path(),
        ".ts",
        &nested(
            "export const depth: number = JSON.stringify(",
            2_000,
            ").length;",
        ),
    );
    let out = run_main(
        dir.path().to_owned(),
        format!(
            "import {{ depth }} from '{}'; globalThis.out = depth;",
            module.path().display()
        ),
    )
    .unwrap();
    assert_eq!(out, json!(4_001));
}

#[test]
fn a_typescript_module_nested_past_the_limit_is_a_load_error() {
    let dir = tempfile::tempdir().unwrap();
    let module = file_with(
        dir.path(),
        ".ts",
        &nested("export const x = ", NESTING_LIMIT + 1, ";"),
    );
    let error = script_error(
        run_main(
            dir.path().to_owned(),
            format!("import '{}';", module.path().display()),
        )
        .unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(error.code.as_deref(), Some("ERR_ENGINE_NESTING_TOO_DEEP"));
}

#[test]
fn a_commonjs_module_nested_at_the_limit_keeps_its_named_exports() {
    let dir = tempfile::tempdir().unwrap();
    let module = file_with(
        dir.path(),
        ".cjs",
        &nested("exports.a = ", NESTING_LIMIT, ";"),
    );
    let keys = run_main(
        dir.path().to_owned(),
        format!(
            "import * as ns from '{}'; globalThis.out = Object.keys(ns);",
            module.path().display()
        ),
    )
    .unwrap();
    assert_eq!(keys, json!(["a", "default", "module.exports"]));
}

#[test]
fn a_commonjs_module_nested_past_the_limit_exports_only_default() {
    let dir = tempfile::tempdir().unwrap();
    let module = file_with(
        dir.path(),
        ".cjs",
        &nested("exports.a = ", NESTING_LIMIT + 1, ";"),
    );
    let out = run_main(
        dir.path().to_owned(),
        format!(
            "import * as ns from '{}'; globalThis.out = [Object.keys(ns), Array.isArray(ns.default.a)];",
            module.path().display()
        ),
    )
    .unwrap();
    assert_eq!(out, json!([["default"], true]));
}

#[test]
fn a_commonjs_module_nested_past_the_limit_adds_no_names_through_a_reexport() {
    let dir = tempfile::tempdir().unwrap();
    let deep = file_with(
        dir.path(),
        ".cjs",
        &nested("exports.a = ", NESTING_LIMIT + 1, ";"),
    );
    let shallow = file_with(
        dir.path(),
        ".cjs",
        format!("module.exports = require('{}');", deep.path().display()).as_bytes(),
    );
    let out = run_main(
        dir.path().to_owned(),
        format!(
            "import * as ns from '{}'; globalThis.out = [Object.keys(ns), Array.isArray(ns.default.a)];",
            shallow.path().display()
        ),
    )
    .unwrap();
    assert_eq!(out, json!([["default", "module.exports"], true]));
}

#[test]
fn decoding_bytes_past_the_v8_string_limit_is_refused() {
    let out = run_main(
        support::crate_dir(),
        format!(
            "const big = Buffer.alloc({});
             const code = (run) => {{ try {{ run(); return 'decoded'; }} catch (e) {{ return e.code; }} }};
             globalThis.out = [code(() => big.toString()), code(() => new TextDecoder().decode(big))];",
            v8::String::MAX_LENGTH + 1
        ),
    )
    .unwrap();
    assert_eq!(out, json!(["ERR_STRING_TOO_LONG", "ERR_STRING_TOO_LONG"]));
}
