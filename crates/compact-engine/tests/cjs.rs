//! CommonJS: `require`, the module cache, cycles, JSON, named exports for `import`, and
//! the errors and positions a CommonJS file reports.

mod support;

use compact_engine::deno_core::url::Url;
use compact_engine::{EngineError, Runtime, ScriptError, ScriptErrorKind};
use serde_json::{Value, json};

fn cjs<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("cjs", |builder| builder, f)
}

/// Runs `source` as the main module and returns `globalThis.out` as JSON.
fn out(source: &'static str) -> Value {
    cjs(move |runtime| {
        runtime.run_main_code("main", source)?;
        support::eval_json(runtime, "globalThis.out")
    })
    .unwrap()
}

fn script_error(error: EngineError) -> ScriptError {
    match error {
        EngineError::Script(error) => *error,
        other => panic!("not a script error: {other:?}"),
    }
}

fn fixture_url(name: &str) -> String {
    let path = std::fs::canonicalize(support::fixture("cjs").join(name)).unwrap();
    Url::from_file_path(path).unwrap().into()
}

#[test]
fn import_and_require_share_one_exports_object() {
    let value = out("import shared from './shared.cjs';
        import viaRequire from './requires-shared.cjs';
        shared.bump();
        globalThis.out = { same: shared === viaRequire, count: viaRequire.count };");
    assert_eq!(value, json!({ "same": true, "count": 1 }));
}

#[test]
fn a_body_that_threw_runs_again_on_the_next_require() {
    let value = out("import result from './requires-twice.cjs';
        globalThis.out = result;");
    assert_eq!(
        value,
        json!({ "first": "first run", "second": { "ok": true }, "runs": 2 })
    );
}

#[test]
fn a_require_cycle_sees_partial_exports() {
    let value = out("import a from './cycle-a.cjs';
        globalThis.out = { loaded: a.loaded, bSawLoaded: a.bSawLoaded };");
    assert_eq!(value, json!({ "loaded": true, "bSawLoaded": false }));
}

#[test]
fn require_of_json_is_parsed_and_cached() {
    let value = out("import twice from './json-twice.cjs'; globalThis.out = twice;");
    assert_eq!(value, json!({ "same": true, "value": 1 }));
}

#[test]
fn named_exports_follow_reexports_through_assigned_requires_and_spreads() {
    let value = out("import * as ns from './reexport.cjs';
        globalThis.out = { keys: Object.keys(ns), leaf: ns.leaf, middle: ns.middle };");
    assert_eq!(
        value,
        json!({
            "keys": ["default", "leaf", "middle", "module.exports"],
            "leaf": 1,
            "middle": 2,
        })
    );
}

#[test]
fn the_default_export_is_module_exports() {
    let value = out("import * as ns from './shared.cjs';
        globalThis.out = ns.default === ns['module.exports'] && typeof ns.bump;");
    assert_eq!(value, json!("function"));
}

#[test]
fn a_cjs_reexport_cycle_loads() {
    let value = out("import * as ns from './loop-a.cjs';
        globalThis.out = { keys: Object.keys(ns), a: ns.a, b: ns.b };");
    assert_eq!(
        value,
        json!({ "keys": ["a", "b", "default", "module.exports"], "a": "a", "b": "b" })
    );
}

#[test]
fn require_uses_the_require_condition() {
    let value = out("import dual from './requires-dual.cjs';
        import { condition } from '#dual';
        globalThis.out = [dual.condition, condition];");
    assert_eq!(value, json!(["require", "import"]));
}

#[test]
fn require_of_esm_throws_err_require_esm() {
    let value = out("import esm from './requires-esm.cjs';
        try { esm.load(); globalThis.out = 'loaded'; }
        catch (e) { globalThis.out = { code: e.code, message: e.message }; }");
    let message = value["message"].as_str().unwrap();
    assert_eq!(value["code"], json!("ERR_REQUIRE_ESM"));
    assert!(
        message.contains("esm.mjs") && message.contains("requires-esm.cjs"),
        "{message}"
    );
}

#[test]
fn an_uncaught_require_error_keeps_its_code() {
    let error = script_error(
        cjs(|runtime| {
            let module = runtime.run_main_code(
                "main",
                "import esm from './requires-esm.cjs'; export const load = () => esm.load();",
            )?;
            runtime.call(&module, "load", &[]).map(drop)
        })
        .unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert_eq!(error.code.as_deref(), Some("ERR_REQUIRE_ESM"));
}

/// The wrapper's script name is the file's URL: `deno_core` names compiled functions by URL.
#[test]
fn a_cjs_throw_reports_its_url_line_and_column() {
    let error = script_error(
        cjs(|runtime| {
            let module = runtime.run_main_code(
                "main",
                "import { fail } from './throws.cjs'; export { fail };",
            )?;
            runtime.call(&module, "fail", &[]).map(drop)
        })
        .unwrap_err(),
    );
    let frame = &error.frames[0];
    assert_eq!(
        frame.url.as_deref(),
        Some(fixture_url("throws.cjs").as_str())
    );
    assert_eq!((frame.line, frame.column), (Some(3), Some(9)));
}

#[test]
fn a_cjs_file_with_a_shebang_keeps_its_positions() {
    let error = script_error(
        cjs(|runtime| {
            let module = runtime.run_main_code(
                "main",
                "import { fail } from './shebang.cjs'; export { fail };",
            )?;
            runtime.call(&module, "fail", &[]).map(drop)
        })
        .unwrap_err(),
    );
    let frame = &error.frames[0];
    assert_eq!(
        frame.url.as_deref(),
        Some(fixture_url("shebang.cjs").as_str())
    );
    assert_eq!((frame.line, frame.column), (Some(3), Some(9)));
}

#[test]
fn a_dynamic_import_inside_cjs_resolves_from_its_file() {
    let value = out("import later from './imports-later.cjs';
        globalThis.out = (await later.load()).value;");
    assert_eq!(value, json!("esm"));
}

#[test]
fn filename_and_dirname_are_plain_paths() {
    let value = out("import later from './imports-later.cjs'; globalThis.out = later.where();");
    let dir = std::fs::canonicalize(support::fixture("cjs")).unwrap();
    assert_eq!(
        value,
        json!({
            "filename": dir.join("imports-later.cjs").to_string_lossy(),
            "dirname": dir.to_string_lossy(),
        })
    );
}

/// Node reports the same message and `throws-at-load.cjs:2:7`.
#[test]
fn a_commonjs_body_that_throws_at_load_fails_its_importer_with_the_cjs_frame() {
    let error = script_error(
        cjs(|runtime| {
            runtime
                .run_main_code("main", "import './throws-at-load.cjs';")
                .map(drop)
        })
        .unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert_eq!(error.headline(), "Error: cjs load boom");
    let frame = &error.frames[0];
    assert_eq!(
        frame.url.as_deref(),
        Some(fixture_url("throws-at-load.cjs").as_str())
    );
    assert_eq!((frame.line, frame.column), (Some(2), Some(7)));
}

#[test]
fn require_of_a_native_addon_is_a_load_error_naming_the_file() {
    let value = out("import { load } from '../api/requires.cjs';
        try { load('../cjs/addon.node'); globalThis.out = 'loaded'; }
        catch (e) { globalThis.out = { code: e.code, message: e.message }; }");
    assert_eq!(value["code"], json!("ERR_UNKNOWN_FILE_EXTENSION"));
    let message = value["message"].as_str().unwrap();
    assert!(message.contains("addon.node"), "{message}");
}

#[test]
fn a_relative_commonjs_path_is_refused() {
    let code = cjs(|runtime| {
        support::eval_json(
            runtime,
            "try {
               globalThis[Symbol.for('compact-engine.internal')].loadCjs('shared.cjs', 'file:///shared.cjs');
               'loaded';
             } catch (e) { e.code; }",
        )
    })
    .unwrap();
    assert_eq!(code, json!("ERR_INVALID_ARG_VALUE"));
}
