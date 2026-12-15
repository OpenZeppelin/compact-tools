//! TypeScript at load: semantics against vitest, `.ts` positions in stack frames, and the
//! one documented difference, no import elision.

mod support;

use compact_engine::deno_core::url::Url;
use compact_engine::{EngineError, Frame, Runtime, ScriptError, ScriptErrorKind};

fn typescript<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("typescript", |builder| builder, f)
}

fn script_error(error: EngineError) -> ScriptError {
    match error {
        EngineError::Script(error) => *error,
        other => panic!("not a script error: {other:?}"),
    }
}

fn fixture_url(name: &str) -> String {
    let path = std::fs::canonicalize(support::fixture("typescript").join(name)).unwrap();
    Url::from_file_path(path).unwrap().into()
}

/// The first frame's file, line and column.
fn top(error: &ScriptError) -> (Option<&str>, Option<u32>, Option<u32>) {
    let Frame {
        url, line, column, ..
    } = &error.frames[0];
    (url.as_deref(), *line, *column)
}

/// Calls `export` of a main module that re-exports it from `module`.
fn failing_call(module: &'static str, export: &'static str) -> ScriptError {
    script_error(
        typescript(move |runtime| {
            let source = format!("export {{ {export} }} from './{module}';");
            let main = runtime.run_main_code("main", source)?;
            runtime.call(&main, export, &[]).map(drop)
        })
        .unwrap_err(),
    )
}

#[test]
fn typescript_rows_match_vitest() {
    let rows = typescript(|runtime| {
        runtime.run_main_code(
            "main",
            "import { values } from './values.ts';
             globalThis.rows = values()
               .map(([row, value]) => `${JSON.stringify({ row, value })}\\n`)
               .join('');",
        )?;
        let rows = runtime.execute_script("rows.js", "globalThis.rows")?;
        runtime.value_string(&rows)
    })
    .unwrap();
    let expected =
        std::fs::read_to_string(support::fixture("typescript").join("vitest.out")).unwrap();
    assert_eq!(rows, expected);
}

#[test]
fn a_throw_in_a_stripped_ts_file_reports_its_ts_position() {
    let url = fixture_url("throws.ts");
    let sync = failing_call("throws.ts", "failNow");
    assert_eq!(sync.kind, ScriptErrorKind::Uncaught);
    assert_eq!(top(&sync), (Some(url.as_str()), Some(2), Some(9)));
    let after_await = failing_call("throws.ts", "failLater");
    assert_eq!(top(&after_await), (Some(url.as_str()), Some(7), Some(9)));
}

#[test]
fn a_throw_in_a_transformed_ts_file_maps_to_its_ts_position() {
    let error = failing_call("transformed.ts", "boom");
    assert_eq!(
        top(&error),
        (
            Some(fixture_url("transformed.ts").as_str()),
            Some(39),
            Some(9)
        )
    );
}

#[test]
fn a_type_only_import_without_type_fails_at_link_after_either_pass() {
    for module in ["elision.ts", "elision-transformed.ts"] {
        let error = script_error(
            typescript(move |runtime| {
                runtime
                    .run_main_code("main", format!("import './{module}';"))
                    .map(drop)
            })
            .unwrap_err(),
        );
        assert_eq!(error.kind, ScriptErrorKind::Load, "{module}");
        assert_eq!(error.name.as_deref(), Some("SyntaxError"), "{module}");
        assert!(
            error
                .message
                .contains("does not provide an export named 'Shape'"),
            "{module}: {}",
            error.message
        );
    }
}

#[test]
fn a_js_specifier_loads_the_ts_file_when_no_js_exists() {
    let green = typescript(|runtime| {
        runtime.run_main_code(
            "main",
            "const { Color } = await import('./transformed.js'); globalThis.green = Color.Green;",
        )?;
        support::eval_json(runtime, "globalThis.green")
    })
    .unwrap();
    assert_eq!(green, serde_json::json!(1));
}

/// Byte offsets of every `\n`.
fn newlines(text: &str) -> Vec<usize> {
    text.match_indices('\n').map(|(at, _)| at).collect()
}

#[test]
fn stripping_keeps_every_line_and_column() {
    for name in ["throws.ts", "values.ts", "shapes.ts"] {
        let source = std::fs::read_to_string(support::fixture("typescript").join(name)).unwrap();
        let code = compact_engine::strip_types(name, &source).unwrap();
        assert_eq!(code.len(), source.len(), "{name}");
        assert_eq!(newlines(&code), newlines(&source), "{name}");
    }
}

#[test]
fn a_stripped_builtin_throws_at_its_ts_position() {
    let source = std::fs::read_to_string(support::fixture("typescript").join("throws.ts")).unwrap();
    let code = compact_engine::strip_types("ns/throws.ts", &source).unwrap();
    let error = script_error(
        support::with_fixture(
            "typescript",
            move |builder| builder.builtin_module("ns/throws.ts", code),
            |runtime| {
                let main =
                    runtime.run_main_code("main", "export { failNow } from 'ns/throws.ts';")?;
                runtime.call(&main, "failNow", &[]).map(drop)
            },
        )
        .unwrap_err(),
    );
    assert_eq!(top(&error), (Some("engine:ns/throws.ts"), Some(2), Some(9)));
}

fn strip_error(source: &str) -> (String, String) {
    match compact_engine::strip_types("ns/a.ts", source).unwrap_err() {
        EngineError::TypeScript { name, message } => (name, message),
        other => panic!("not a TypeScript error: {other:?}"),
    }
}

#[test]
fn strip_types_refuses_an_enum_naming_the_file() {
    for source in [
        "export enum E { A = 1 }\n",
        "export namespace N { export const x = 1; }\n",
        "export class C { constructor(private x: number) {} }\n",
        "import fs = require('fs');\n",
    ] {
        let (name, message) = strip_error(source);
        assert_eq!(name, "ns/a.ts");
        assert!(
            message.contains("needs more than type erasure"),
            "{source}: {message}"
        );
    }
}

#[test]
fn strip_types_refuses_a_decorator_and_a_syntax_error_with_their_positions() {
    for (source, at) in [
        ("@dec\nclass A {}\n", "ns/a.ts:1:"),
        ("const a = 1;\nconst = 2;\n", "ns/a.ts:2:"),
    ] {
        let (_, message) = strip_error(source);
        assert!(message.contains(at), "{source}: {message}");
    }
}

#[test]
fn strip_types_refuses_deep_nesting() {
    let source = format!(
        "export const x = {}1{};\n",
        "(".repeat(3_000),
        ")".repeat(3_000)
    );
    let (_, message) = strip_error(&source);
    assert!(message.contains("nests brackets deeper than"), "{message}");
}
