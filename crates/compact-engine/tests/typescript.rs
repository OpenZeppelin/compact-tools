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

/// The README's doc test runs the fixture, so its `ts` block must be the file.
#[test]
fn the_readme_typescript_example_is_the_fixture() {
    let readme = include_str!("../README.md");
    let block = readme
        .split_once("```ts\n")
        .and_then(|(_, rest)| rest.split_once("```"))
        .map(|(block, _)| block);
    assert_eq!(block, Some(include_str!("fixtures/typescript/example.ts")));
}
