//! Node resolution and CommonJS against Node: `main.mjs` prints one line per behaviour and
//! the engine's transcript must equal Node's. The error rows are Rust tests on static
//! imports, whose `code` reaches `ScriptError`; each code is the one Node 24 gives.

mod support;

use std::path::Path;

use compact_engine::{Console, EngineError, Runtime, ScriptErrorKind};
use serde_json::json;

fn parity<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("parity", |builder| builder.console(Console::Capture), f)
}

/// The `code` of the load error a static import of `specifier` gives.
fn load_error_code(specifier: &'static str) -> Option<String> {
    let error = parity(move |runtime| {
        runtime
            .run_main_code("main", format!("import '{specifier}';"))
            .map(drop)
    })
    .unwrap_err();
    match error {
        EngineError::Script(error) => {
            assert_eq!(error.kind, ScriptErrorKind::Load, "{specifier}");
            error.code
        }
        other => panic!("{specifier}: not a script error: {other:?}"),
    }
}

#[test]
fn resolution_and_commonjs_match_node() {
    let output = parity(|runtime| {
        runtime.run_main_module(Path::new("main.mjs"))?;
        Ok(runtime.take_output())
    })
    .unwrap();
    let expected = std::fs::read_to_string(support::fixture("parity").join("node.out")).unwrap();
    assert_eq!(output.stderr, "");
    assert_eq!(output.stdout, expected);
}

#[test]
fn import_of_an_extensionless_path_fails() {
    assert_eq!(
        load_error_code("./lib/rel").as_deref(),
        Some("ERR_MODULE_NOT_FOUND")
    );
}

#[test]
fn a_directory_import_is_unsupported() {
    assert_eq!(
        load_error_code("./lib").as_deref(),
        Some("ERR_UNSUPPORTED_DIR_IMPORT")
    );
}

#[test]
fn an_unknown_node_builtin_is_err_unknown_builtin_module() {
    assert_eq!(
        load_error_code("node:nope").as_deref(),
        Some("ERR_UNKNOWN_BUILTIN_MODULE")
    );
}

#[test]
fn a_prefix_only_builtin_is_a_package_without_its_prefix() {
    assert_eq!(
        load_error_code("test").as_deref(),
        Some("ERR_MODULE_NOT_FOUND")
    );
    parity(|runtime| {
        runtime
            .run_main_code("main", "import 'node:test';")
            .map(drop)
    })
    .unwrap();
}

#[test]
fn an_exports_target_leaving_its_package_is_invalid() {
    for specifier in ["escape/up", "escape/nested"] {
        assert_eq!(
            load_error_code(specifier).as_deref(),
            Some("ERR_INVALID_PACKAGE_TARGET"),
            "{specifier}"
        );
    }
}

#[test]
fn a_pattern_match_climbing_out_is_an_invalid_specifier() {
    assert_eq!(
        load_error_code("escape/star/../../x").as_deref(),
        Some("ERR_INVALID_MODULE_SPECIFIER")
    );
}

#[test]
fn an_invalid_package_json_is_err_invalid_package_config() {
    assert_eq!(
        load_error_code("badjson").as_deref(),
        Some("ERR_INVALID_PACKAGE_CONFIG")
    );
}

#[test]
fn a_builtin_modules_bare_import_resolves_from_the_project_root() {
    let value = support::with_fixture(
        "parity",
        |builder| builder.builtin_module("virtual", "export { where } from 'dep';"),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { where } from 'virtual'; globalThis.out = where;",
            )?;
            support::eval_json(runtime, "globalThis.out")
        },
    )
    .unwrap();
    assert_eq!(value, json!("hoisted"));
}

/// Node gives 65533 for the JSON file; it does not strip TypeScript under `node_modules`.
#[test]
fn invalid_utf8_in_json_and_typescript_decodes_to_replacement_characters() {
    let value = parity(|runtime| {
        runtime.run_main_code(
            "main",
            "import data from 'utf8bad/data.json' with { type: 'json' };
             import { text } from 'utf8bad/strip.ts';
             globalThis.out = [data.text.charCodeAt(1), text.charCodeAt(1)];",
        )?;
        support::eval_json(runtime, "globalThis.out")
    })
    .unwrap();
    assert_eq!(value, json!([65533, 65533]));
}

#[test]
fn a_symlink_loop_is_module_not_found() {
    assert_eq!(
        load_error_code("./node_modules/looped/loop.js").as_deref(),
        Some("ERR_MODULE_NOT_FOUND")
    );
}
