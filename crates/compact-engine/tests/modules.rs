//! Module loading: main and side modules, `call`, built-in modules, the module hook, and
//! the errors each step reports.

mod support;

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::Path;
use std::rc::Rc;

use compact_engine::deno_core::url::Url;
use compact_engine::deno_core::{OpState, extension, op2};
use compact_engine::{
    Arg, EngineError, ImportKind, ModuleHook, Request, Runtime, RuntimeBuilder, ScriptError,
    ScriptErrorKind, Substitution,
};
use serde_json::json;

fn api<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("api", |builder| builder, f)
}

fn script_error(error: EngineError) -> ScriptError {
    match error {
        EngineError::Script(error) => *error,
        other => panic!("not a script error: {other:?}"),
    }
}

fn main_code_error(source: &'static str) -> ScriptError {
    script_error(api(move |runtime| runtime.run_main_code("main", source).map(drop)).unwrap_err())
}

fn json_arg(value: serde_json::Value) -> Arg {
    Arg::Json(value)
}

#[test]
fn a_relative_main_path_resolves_from_the_project_root() {
    let (url, sum) = api(|runtime| {
        let module = runtime.run_main_module(Path::new("exports.mjs"))?;
        let sum = runtime.call(&module, "add", &[json_arg(json!(2)), json_arg(json!(3))])?;
        Ok((module.url().clone(), runtime.value_json(&sum)?))
    })
    .unwrap();
    assert_eq!(
        url,
        Url::from_file_path(std::fs::canonicalize(support::fixture("api/exports.mjs")).unwrap())
            .unwrap()
    );
    assert_eq!(sum, json!(5));
}

#[test]
fn call_awaits_an_async_export() {
    let value = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        let value = runtime.call(&module, "doubleLater", &[json_arg(json!(21))])?;
        runtime.value_json(&value)
    })
    .unwrap();
    assert_eq!(value, json!(42));
}

#[test]
fn call_passes_bytes_and_js_values() {
    let (tail, described) = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        let tail = runtime.call(&module, "tail", &[Arg::Bytes(vec![1, 2, 3])])?;
        let value = runtime.execute_script("t.js", "[1n].length")?;
        let described = runtime.call(&module, "describe", &[Arg::Value(value)])?;
        Ok((runtime.value_bytes(&tail)?, runtime.value_json(&described)?))
    })
    .unwrap();
    assert_eq!(tail, [2, 3]);
    assert_eq!(described, json!({ "type": "number", "json": "1" }));
}

#[test]
fn call_refuses_a_missing_export_and_a_non_function() {
    let (missing, not_function) = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        Ok((
            runtime.call(&module, "nope", &[]).unwrap_err(),
            runtime.call(&module, "notAFunction", &[]).unwrap_err(),
        ))
    })
    .unwrap();
    assert!(
        matches!(&missing, EngineError::NoSuchExport { export, .. } if export == "nope"),
        "{missing:?}"
    );
    assert!(
        matches!(&not_function, EngineError::NotCallable { export, .. } if export == "notAFunction"),
        "{not_function:?}"
    );
}

#[test]
fn a_throwing_or_rejecting_call_is_an_uncaught_script_error() {
    let (thrown, rejected) = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        Ok((
            runtime.call(&module, "throws", &[]).unwrap_err(),
            runtime.call(&module, "rejects", &[]).unwrap_err(),
        ))
    })
    .unwrap();
    let thrown = script_error(thrown);
    assert_eq!(thrown.kind, ScriptErrorKind::Uncaught);
    assert_eq!(thrown.headline(), "TypeError: thrown");
    let rejected = script_error(rejected);
    assert_eq!(rejected.kind, ScriptErrorKind::Uncaught);
    assert_eq!(rejected.headline(), "Error: rejected");
}

#[test]
fn a_call_that_never_settles_returns_unsettled() {
    let error = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        Ok(runtime.call(&module, "never", &[]).unwrap_err())
    })
    .unwrap();
    assert!(matches!(error, EngineError::Unsettled), "{error:?}");
}

#[test]
fn call_returns_before_an_unrelated_timer_fires() {
    let (returned, before) = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        let returned = runtime.call(&module, "leaveTimer", &[])?;
        Ok((
            runtime.value_json(&returned)?,
            support::eval_json(runtime, "globalThis.timerRan")?,
        ))
    })
    .unwrap();
    assert_eq!(returned, json!("returned"));
    assert_eq!(before, json!(false));
}

#[test]
fn run_event_loop_runs_work_a_call_left_queued() {
    let after = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        runtime.call(&module, "leaveTimer", &[])?;
        runtime.run_event_loop()?;
        support::eval_json(runtime, "globalThis.timerRan")
    })
    .unwrap();
    assert_eq!(after, json!(true));
}

#[test]
fn a_stray_rejection_fails_the_call_that_was_driving_the_loop() {
    let error = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        Ok(runtime
            .call(&module, "resolvesWithStrayRejection", &[])
            .unwrap_err())
    })
    .unwrap();
    assert_eq!(script_error(error).headline(), "Error: stray");
}

#[test]
fn a_rejection_from_a_sync_call_surfaces_on_the_next_loop_drive() {
    let (returned, error) = api(|runtime| {
        let module = runtime.import("./exports.mjs")?;
        let returned = runtime.call(&module, "rejectsLater", &[])?;
        Ok((
            runtime.value_json(&returned)?,
            runtime.run_event_loop().unwrap_err(),
        ))
    })
    .unwrap();
    assert_eq!(returned, json!("sync"));
    assert_eq!(script_error(error).headline(), "Error: late");
}

#[test]
fn a_missing_static_import_is_a_load_error_with_its_code() {
    let error = script_error(
        api(|runtime| {
            runtime
                .run_main_module(Path::new("imports-missing.mjs"))
                .map(drop)
        })
        .unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(error.name.as_deref(), Some("Error"));
    assert_eq!(error.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
    assert!(error.message.contains("missing.mjs"), "{}", error.message);
}

#[test]
fn a_missing_main_module_is_a_load_error() {
    let error = script_error(
        api(|runtime| runtime.run_main_module(Path::new("nope.mjs")).map(drop)).unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(error.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
}

#[test]
fn a_bad_wasm_module_is_a_load_error() {
    let error = main_code_error("import './bad.wasm';");
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert!(error.message.contains("bad.wasm"), "{}", error.message);
}

#[test]
fn wasm_loads_as_an_es_module() {
    let sum = api(|runtime| {
        runtime.run_main_code(
            "main",
            "import { add } from './add.wasm'; globalThis.sum = add(2, 3);",
        )?;
        support::eval_json(runtime, "globalThis.sum")
    })
    .unwrap();
    assert_eq!(sum, json!(5));
}

#[test]
fn json_loads_only_with_its_import_attribute() {
    let values = api(|runtime| {
        runtime.run_main_code(
            "main",
            "import data from './data.json' with { type: 'json' }; globalThis.values = data.values;",
        )?;
        support::eval_json(runtime, "globalThis.values")
    })
    .unwrap();
    assert_eq!(values, json!([1, 2, 3]));
    let error = main_code_error("import data from './data.json';");
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(error.code.as_deref(), Some("ERR_IMPORT_ATTRIBUTE_MISSING"));
}

#[test]
fn a_module_throw_and_an_unhandled_rejection_are_both_uncaught() {
    for source in [
        "throw new Error('at load');",
        "await null; throw new Error('after await');",
        "Promise.reject(new Error('unhandled'));",
        "globalThis.testTimeout(() => { throw new Error('in timer'); }, 1);",
    ] {
        let error = main_code_error(source);
        assert_eq!(error.kind, ScriptErrorKind::Uncaught, "{source}");
        assert_eq!(error.name.as_deref(), Some("Error"), "{source}");
    }
}

#[test]
fn a_top_level_await_that_never_settles_returns_an_error() {
    let error = main_code_error("await new Promise(() => {});");
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert!(
        error
            .message
            .contains("Top-level await promise never resolved"),
        "{}",
        error.message
    );
}

#[test]
fn an_unhandled_rejection_stops_the_run_before_a_later_timer() {
    let (error, before, after) = api(|runtime| {
        let error = runtime
            .run_main_code(
                "main",
                "globalThis.after = false;
                 globalThis.testTimeout(() => { globalThis.after = true; }, 10);
                 Promise.reject(new Error('boom'));",
            )
            .unwrap_err();
        let before = support::eval_json(runtime, "globalThis.after")?;
        runtime.run_event_loop()?;
        Ok((
            error,
            before,
            support::eval_json(runtime, "globalThis.after")?,
        ))
    })
    .unwrap();
    assert_eq!(script_error(error).headline(), "Error: boom");
    assert_eq!(before, json!(false));
    assert_eq!(after, json!(true));
}

#[test]
fn a_user_assigned_code_is_not_carried() {
    let error = main_code_error("const e = new Error('coded'); e.code = 'ERR_X'; throw e;");
    assert_eq!(error.code, None);
}

#[test]
fn a_code_listed_under_the_shared_property_keys_symbol_is_carried() {
    let error = main_code_error(
        "const e = new Error('coded');
         e[Symbol.for('errorAdditionalPropertyKeys')] = ['code'];
         e.code = 'ERR_MODULE_NOT_FOUND';
         throw e;",
    );
    assert_eq!(error.kind, ScriptErrorKind::Uncaught);
    assert_eq!(error.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
}

#[test]
fn a_self_referencing_cause_maps_to_a_finite_chain() {
    let error = main_code_error("const e = new Error('self'); e.cause = e; throw e;");
    let mut depth = 0;
    let mut cause = error.cause.as_deref();
    while let Some(next) = cause {
        depth += 1;
        assert!(depth < 64, "the cause chain does not end");
        cause = next.cause.as_deref();
    }
}

#[test]
fn a_dynamic_import_failure_has_code_in_js() {
    let seen = api(|runtime| {
        runtime.run_main_code(
            "main",
            "try { await import('./missing.mjs'); } catch (e) { globalThis.seen = e.code; }",
        )?;
        support::eval_json(runtime, "globalThis.seen")
    })
    .unwrap();
    assert_eq!(seen, json!("ERR_MODULE_NOT_FOUND"));
}

#[test]
fn importing_ext_core_ops_from_user_code_is_refused() {
    let error = main_code_error("import 'ext:core/ops';");
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(
        error.code.as_deref(),
        Some("ERR_UNSUPPORTED_ESM_URL_SCHEME")
    );
    let seen = api(|runtime| {
        runtime.run_main_code(
            "main",
            "globalThis.seen = await import('ext:core/mod.js').then(() => 'loaded', (e) => e.message);",
        )?;
        support::eval_json(runtime, "globalThis.seen")
    })
    .unwrap();
    // deno_core rebuilds a failed dynamic import's error with code ERR_MODULE_NOT_FOUND;
    // the engine's reason survives in the message.
    let seen = seen.as_str().unwrap();
    assert!(seen.contains("Received protocol 'ext:'"), "{seen}");
}

#[test]
fn a_builtin_module_is_served_by_its_exact_specifier() {
    let value = support::with_fixture(
        "api",
        |builder| builder.builtin_module("virtual", "export const value = 7;"),
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { value } from 'virtual'; globalThis.value = value;",
            )?;
            support::eval_json(runtime, "globalThis.value")
        },
    )
    .unwrap();
    assert_eq!(value, json!(7));
}

/// Built-ins under one namespace that import each other by relative paths.
fn with_namespace<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture(
        "api",
        |builder| {
            builder
                .builtin_module(
                    "ns/lib/a.ts",
                    "import { box } from '../util/b.js';
                     import { box as same } from '../util/b.ts';
                     import { c } from './c.ts';
                     export const late = () => import('../util/b.js').then((m) => m.box);
                     export { box, same, c };",
                )
                .builtin_module("ns/util/b.ts", "export const box = {};")
                .builtin_module("ns/lib/c.ts", "export const c = 'c';")
        },
        f,
    )
}

#[test]
fn a_relative_import_from_a_builtin_joins_its_path_once_per_module() {
    let value = with_namespace(|runtime| {
        runtime.run_main_code(
            "main",
            "import { box, same, c, late } from 'ns/lib/a.ts';
             import { box as bare } from 'ns/util/b.ts';
             globalThis.value = [box === same, box === bare, (await late()) === box, c];",
        )?;
        support::eval_json(runtime, "globalThis.value")
    })
    .unwrap();
    assert_eq!(value, json!([true, true, true, "c"]));
}

#[test]
fn a_js_builtin_wins_over_the_ts_one_and_no_extension_is_guessed() {
    let errors = support::with_fixture(
        "api",
        |builder| {
            builder
                .builtin_module(
                    "ns/load.ts",
                    "export const load = (s) => import(s).then((m) => m.which);",
                )
                .builtin_module("ns/x.js", "export const which = 'js';")
                .builtin_module("ns/x.ts", "export const which = 'ts';")
                .builtin_module("ns/y.ts", "export const which = 'ts';")
        },
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { load } from 'ns/load.ts';
                 const settle = (s) => load(s).then((v) => v, (e) => e.message);
                 globalThis.value = [
                   await settle('./x.js'), await settle('./x.ts'), await settle('./y.js'),
                   await settle('./y'), await settle('./y.mjs'),
                 ];",
            )?;
            support::eval_json(runtime, "globalThis.value")
        },
    )
    .unwrap();
    let errors = errors.as_array().unwrap();
    assert_eq!(errors[..3], [json!("js"), json!("ts"), json!("ts")]);
    for error in &errors[3..] {
        assert!(error.as_str().unwrap().contains("is registered"), "{error}");
    }
}

#[test]
fn a_relative_import_from_a_flat_builtin_name_fails() {
    let error = script_error(
        support::with_fixture(
            "api",
            |builder| builder.builtin_module("virtual", "import './exports.mjs';"),
            |runtime| runtime.run_main_code("main", "import 'virtual';").map(drop),
        )
        .unwrap_err(),
    );
    assert_eq!(error.kind, ScriptErrorKind::Load);
    assert_eq!(
        error.code.as_deref(),
        Some("ERR_UNSUPPORTED_RESOLVE_REQUEST")
    );
    assert!(
        error.message.contains("has no directory"),
        "{}",
        error.message
    );
}

#[test]
fn a_relative_import_from_a_builtin_never_reads_the_disk() {
    // `exports.mjs` exists in the project root; no built-in has that name.
    let error = script_error(
        support::with_fixture(
            "api",
            |builder| builder.builtin_module("ns/a.ts", "import './exports.mjs';"),
            |runtime| runtime.run_main_code("main", "import 'ns/a.ts';").map(drop),
        )
        .unwrap_err(),
    );
    assert_eq!(
        error.code.as_deref(),
        Some("ERR_UNSUPPORTED_RESOLVE_REQUEST")
    );
    assert!(
        error
            .message
            .contains("no built-in module \"ns/exports.mjs\" is registered"),
        "{}",
        error.message
    );
}

#[test]
fn a_relative_import_cannot_climb_out_of_its_builtin_namespace() {
    let errors = support::with_fixture(
        "api",
        |builder| {
            builder
                .builtin_module("ns/lib/a.ts", "export const load = (s) => import(s);")
                .builtin_module("ns/b.ts", "export {};")
                .builtin_module("vitest", "export {};")
        },
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { load } from 'ns/lib/a.ts';
                 const settle = (s) => load(s).then(() => 'loaded', (e) => e.message);
                 globalThis.value = [
                   await settle('../b.ts'), await settle('../../vitest'),
                   await settle('../../ns/b.ts'), await settle('/ns/b.ts'),
                   await settle('../b.ts?v=1'), await settle('../b.ts#x'),
                   await settle('../b%2Ets'), await settle('../b.ts/'),
                   await settle('..//b.ts'),
                 ];",
            )?;
            support::eval_json(runtime, "globalThis.value")
        },
    )
    .unwrap();
    let errors = errors.as_array().unwrap();
    assert_eq!(errors[0], json!("loaded"));
    assert_eq!(errors.len(), 9);
    for (error, reason) in errors[1..].iter().zip([
        "climbs out",
        "climbs out",
        "has no directory",
        "cannot hold",
        "cannot hold",
        "cannot hold",
        "must name a file",
        "must name a file",
    ]) {
        assert!(error.as_str().unwrap().contains(reason), "{error}");
    }
}

#[test]
fn a_relative_node_spelling_from_a_builtin_names_only_the_exact_join() {
    let value = support::with_fixture(
        "api",
        |builder| {
            builder
                .builtin_module(
                    "compact-simulate/internal/index.ts",
                    "export const load = (s) => import(s);",
                )
                .builtin_module("compact-simulate/node:fs", "export const which = 'joined';")
        },
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { load } from 'compact-simulate/internal/index.ts';
                 const settle = (s) => load(s).then(
                   (m) => m.which ?? typeof m.readFileSync, (e) => e.message);
                 globalThis.value = [
                   await settle('../node:fs'), await settle('./node:fs'),
                   await settle('../../node:fs'), await settle('node:fs'),
                 ];",
            )?;
            support::eval_json(runtime, "globalThis.value")
        },
    )
    .unwrap();
    let value = value.as_array().unwrap();
    assert_eq!(value[0], json!("joined"));
    assert!(
        value[1]
            .as_str()
            .unwrap()
            .contains("no built-in module \"compact-simulate/internal/node:fs\" is registered"),
        "{}",
        value[1]
    );
    assert!(
        value[2].as_str().unwrap().contains("climbs out"),
        "{}",
        value[2]
    );
    assert_eq!(value[3], json!("function"));
}

/// A request's specifier and the URL the engine resolved it to.
type Resolution = (String, Option<String>);

/// Records each request's resolution.
struct Urls(Rc<RefCell<Vec<Resolution>>>);

impl ModuleHook for Urls {
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution> {
        self.0.borrow_mut().push((
            request.specifier.to_owned(),
            request.resolved.map(Url::to_string),
        ));
        None
    }
}

#[test]
fn the_hook_sees_a_joined_builtin_url() {
    let seen = compact_engine::run(|builder: RuntimeBuilder| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let result = builder
            .project_root(support::fixture("api"))
            .builtin_module("ns/lib/a.ts", "import '../b.js';")
            .builtin_module("ns/b.ts", "export {};")
            .module_hook(Urls(Rc::clone(&seen)))
            .build()
            .and_then(|mut runtime| runtime.run_main_code("main", "import 'ns/lib/a.ts';"));
        result.map(|_| seen.take())
    })
    .unwrap()
    .unwrap();
    assert_eq!(
        seen,
        [
            (
                "ns/lib/a.ts".to_owned(),
                Some("engine:ns/lib/a.ts".to_owned())
            ),
            ("../b.js".to_owned(), Some("engine:ns/b.ts".to_owned())),
        ]
    );
}

#[test]
fn import_of_an_unregistered_builtin_url_is_module_not_found() {
    let error = main_code_error("import 'engine:nothing';");
    assert_eq!(error.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
}

/// One request as the hook saw it: specifier, kind, and the scheme Node rules resolved to.
type Seen = (String, ImportKind, Option<String>);

/// Records each request and answers from a fixed table.
struct Table {
    seen: Rc<RefCell<Vec<Seen>>>,
    answers: Vec<(&'static str, Substitution)>,
}

impl ModuleHook for Table {
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution> {
        self.seen.borrow_mut().push((
            request.specifier.to_owned(),
            request.kind,
            request.resolved.map(|url| url.scheme().to_owned()),
        ));
        self.answers
            .iter()
            .find(|(specifier, _)| *specifier == request.specifier)
            .map(|(_, answer)| answer.clone())
    }
}

fn with_table<T: Send + 'static>(
    answers: Vec<(&'static str, Substitution)>,
    builtins: &'static [(&'static str, &'static str)],
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> (Result<T, EngineError>, Vec<Seen>) {
    compact_engine::run(move |builder: RuntimeBuilder| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut builder = builder
            .project_root(support::fixture("api"))
            .extension(support::timers())
            .module_hook(Table {
                seen: Rc::clone(&seen),
                answers,
            });
        for (specifier, source) in builtins {
            builder = builder.builtin_module(*specifier, *source);
        }
        let result = builder.build().and_then(|mut runtime| f(&mut runtime));
        let seen = seen.take();
        (result, seen)
    })
    .unwrap()
}

fn exports_url() -> Url {
    Url::from_file_path(support::fixture("api/exports.mjs")).unwrap()
}

#[test]
fn a_hook_substitutes_a_builtin_or_a_url_and_never_sees_its_own_result() {
    let (value, seen) = with_table(
        vec![
            ("swap-builtin", Substitution::Builtin("virtual".to_owned())),
            ("swap-url", Substitution::Url(exports_url())),
        ],
        &[("virtual", "export const value = 7;")],
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { value } from 'swap-builtin';
                 import { add } from 'swap-url';
                 globalThis.result = add(value, 1);",
            )?;
            support::eval_json(runtime, "globalThis.result")
        },
    );
    assert_eq!(value.unwrap(), json!(8));
    assert_eq!(
        seen,
        [
            ("swap-builtin".to_owned(), ImportKind::Static, None),
            ("swap-url".to_owned(), ImportKind::Static, None),
        ]
    );
}

#[test]
fn a_second_main_module_with_another_path_is_a_load_error() {
    let (again, other, main_path) = api(|runtime| {
        runtime.run_main_module(Path::new("exports.mjs"))?;
        let again = runtime
            .run_main_module(Path::new("exports.mjs"))
            .map(|module| module.url().clone());
        let other = runtime.run_main_code("other", "globalThis.other = true;");
        let main_path = support::eval_json(runtime, "process.argv[1]")?;
        Ok((again, other.map(drop).unwrap_err(), main_path))
    })
    .unwrap();
    assert_eq!(again.unwrap(), exports_url_canonical());
    // The refused main module does not take over `process.argv[1]`.
    assert_eq!(
        main_path,
        json!(support::fixture("api/exports.mjs").to_string_lossy())
    );
    let other = script_error(other);
    assert_eq!(other.kind, ScriptErrorKind::Load);
    assert!(
        other
            .message
            .contains("Trying to create \"main\" module (\"engine-main:other\")"),
        "{}",
        other.message
    );
}

fn exports_url_canonical() -> Url {
    Url::from_file_path(std::fs::canonicalize(support::fixture("api/exports.mjs")).unwrap())
        .unwrap()
}

#[test]
fn a_hook_is_called_once_per_import() {
    let (result, seen) = with_table(
        Vec::new(),
        &[("virtual", "export const value = 7;")],
        |runtime| {
            runtime
                .run_main_code(
                    "main",
                    "import 'virtual'; await import('./exports.mjs'); try { await import('nothing'); } catch {}",
                )
                .map(drop)
        },
    );
    result.unwrap();
    assert_eq!(
        seen,
        [
            (
                "virtual".to_owned(),
                ImportKind::Static,
                Some("engine".to_owned())
            ),
            (
                "./exports.mjs".to_owned(),
                ImportKind::Dynamic,
                Some("file".to_owned())
            ),
            ("nothing".to_owned(), ImportKind::Dynamic, None),
        ]
    );
}

#[test]
fn a_hook_can_supply_a_module_node_rules_cannot_find() {
    let (value, seen) = with_table(
        vec![("not-a-package", Substitution::Builtin("virtual".to_owned()))],
        &[("virtual", "export const value = 7;")],
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { value } from 'not-a-package'; globalThis.value = value;",
            )?;
            support::eval_json(runtime, "globalThis.value")
        },
    );
    assert_eq!(value.unwrap(), json!(7));
    assert_eq!(seen[0].2, None);
}

#[test]
fn a_hook_naming_an_unknown_builtin_is_module_not_found() {
    let (result, _) = with_table(
        vec![("x", Substitution::Builtin("unregistered".to_owned()))],
        &[],
        |runtime| runtime.run_main_code("main", "import 'x';").map(drop),
    );
    let error = script_error(result.unwrap_err());
    assert_eq!(error.code.as_deref(), Some("ERR_MODULE_NOT_FOUND"));
    assert!(error.message.contains("unregistered"), "{}", error.message);
}

#[test]
fn a_hook_substituting_an_ext_or_http_url_is_refused() {
    for url in ["ext:core/ops", "http://example.test/a.js"] {
        let (result, _) = with_table(
            vec![("x", Substitution::Url(Url::parse(url).unwrap()))],
            &[],
            |runtime| runtime.run_main_code("main", "import 'x';").map(drop),
        );
        let error = script_error(result.unwrap_err());
        assert_eq!(
            error.code.as_deref(),
            Some("ERR_UNSUPPORTED_ESM_URL_SCHEME"),
            "{url}"
        );
    }
}

#[test]
fn a_hook_cycle_evaluates_each_module_once() {
    let (count, _) = with_table(
        vec![
            ("to-a", Substitution::Builtin("a".to_owned())),
            ("to-b", Substitution::Builtin("b".to_owned())),
        ],
        &[
            (
                "a",
                "import 'to-b'; globalThis.a = (globalThis.a ?? 0) + 1;",
            ),
            (
                "b",
                "import 'to-a'; globalThis.b = (globalThis.b ?? 0) + 1;",
            ),
        ],
        |runtime| {
            runtime.run_main_code("main", "import 'to-a'; import 'to-b';")?;
            support::eval_json(runtime, "[globalThis.a, globalThis.b]")
        },
    );
    assert_eq!(count.unwrap(), json!([1, 1]));
}

struct Panicking;

impl ModuleHook for Panicking {
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution> {
        assert!(request.specifier != "boom", "hook panicked");
        None
    }
}

fn with_panicking_hook<T: Send + 'static>(
    f: impl FnOnce(&mut Runtime) -> Result<T, EngineError> + Send + 'static,
) -> Result<T, EngineError> {
    support::with_fixture("api", |builder| builder.module_hook(Panicking), f)
}

#[test]
fn a_panicking_module_hook_becomes_a_js_error() {
    let static_error = script_error(
        with_panicking_hook(|runtime| runtime.run_main_code("main", "import 'boom';").map(drop))
            .unwrap_err(),
    );
    assert_eq!(static_error.kind, ScriptErrorKind::Load);
    assert_eq!(
        static_error.code.as_deref(),
        Some("ERR_ENGINE_CALLBACK_PANIC")
    );
    let (dynamic, after) = with_panicking_hook(|runtime| {
        runtime.run_main_code(
            "main",
            "globalThis.message = await import('boom').then(() => 'loaded', (e) => e.message);",
        )?;
        Ok((
            support::eval_json(runtime, "globalThis.message")?,
            support::eval_json(runtime, "1 + 1")?,
        ))
    })
    .unwrap();
    // A failed dynamic import carries deno_core's code; the panic is in the message.
    let dynamic = dynamic.as_str().unwrap();
    assert!(
        dynamic.contains("compact-engine: the module hook panicked: hook panicked"),
        "{dynamic}"
    );
    assert_eq!(after, json!(2));
    let required = with_panicking_hook(|runtime| {
        runtime.run_main_code(
            "main",
            "import { load } from './requires.cjs';
             try { load('boom'); } catch (e) { globalThis.code = e.code; }",
        )?;
        support::eval_json(runtime, "globalThis.code")
    })
    .unwrap();
    assert_eq!(required, json!("ERR_ENGINE_CALLBACK_PANIC"));
}

#[test]
fn a_hook_sees_require_requests_and_can_substitute_them() {
    let (value, seen) = with_table(
        vec![("swap-url", Substitution::Url(requires_url()))],
        &[],
        |runtime| {
            runtime.run_main_code(
                "main",
                "import { load } from './requires.cjs';
                 globalThis.result = load('swap-url') === load('./requires.cjs');",
            )?;
            support::eval_json(runtime, "globalThis.result")
        },
    );
    assert_eq!(value.unwrap(), json!(true));
    let requires: Vec<_> = seen
        .iter()
        .filter(|(_, kind, _)| *kind == ImportKind::Require)
        .map(|(specifier, _, resolved)| (specifier.as_str(), resolved.as_deref()))
        .collect();
    assert_eq!(
        requires,
        [("swap-url", None), ("./requires.cjs", Some("file"))]
    );
}

fn requires_url() -> Url {
    Url::from_file_path(std::fs::canonicalize(support::fixture("api/requires.cjs")).unwrap())
        .unwrap()
}

/// Borrows the runtime's `OpState` from inside the hook, as a consumer's hook may.
struct BorrowsOpState {
    state: Rc<RefCell<Option<Rc<RefCell<OpState>>>>>,
    borrowed: Rc<Cell<u32>>,
}

impl ModuleHook for BorrowsOpState {
    fn substitute(&self, _: &Request<'_>) -> Option<Substitution> {
        if let Some(state) = self.state.borrow().as_ref() {
            drop(state.borrow_mut());
            self.borrowed.set(self.borrowed.get() + 1);
        }
        None
    }
}

#[test]
fn a_module_hook_may_borrow_op_state() {
    let borrowed = compact_engine::run(|builder| {
        let state = Rc::new(RefCell::new(None));
        let borrowed = Rc::new(Cell::new(0));
        let mut runtime = builder
            .project_root(support::fixture("api"))
            .module_hook(BorrowsOpState {
                state: Rc::clone(&state),
                borrowed: Rc::clone(&borrowed),
            })
            .build()?;
        *state.borrow_mut() = Some(runtime.op_state());
        runtime.run_main_code(
            "main",
            "import { load } from './requires.cjs';
             await import('./data.json', { with: { type: 'json' } });
             load('./data.json');",
        )?;
        Ok::<_, EngineError>(borrowed.get())
    })
    .unwrap()
    .unwrap();
    // The static import, the dynamic import and the require.
    assert_eq!(borrowed, 3);
}

#[op2(fast)]
fn op_test_sum(a: u32, b: u32) -> u32 {
    a + b
}

extension!(
    test_sum,
    ops = [op_test_sum],
    js = ["ext:test_sum/sum.js" = {
        source =
            "((ops) => { globalThis.testSum = (a, b) => ops.op_test_sum(a, b); })(Deno.core.ops);"
    }]
);

#[test]
fn a_consumer_op_is_reachable_through_its_extension_script() {
    let sum = support::with_fixture(
        "api",
        |builder| {
            builder.extension(test_sum::init()).builtin_module(
                "sum",
                "export const sum = (a, b) => globalThis.testSum(a, b);",
            )
        },
        |runtime| {
            let module = runtime.run_main_code(
                "main",
                "import { sum } from 'sum'; export const five = () => sum(2, 3);",
            )?;
            let five = runtime.call(&module, "five", &[])?;
            runtime.value_json(&five)
        },
    )
    .unwrap();
    assert_eq!(sum, json!(5));
}

#[test]
fn a_dynamic_import_from_a_script_resolves_from_the_project_root() {
    let seen = api(|runtime| {
        runtime.execute_script(
            "t.js",
            "import('./exports.mjs').then((m) => { globalThis.seen = m.add(1, 2); });",
        )?;
        runtime.run_event_loop()?;
        support::eval_json(runtime, "globalThis.seen")
    })
    .unwrap();
    assert_eq!(seen, json!(3));
}

#[test]
fn a_parse_or_link_failure_is_a_load_error() {
    for (source, message) in [
        ("let = ;", "Unexpected strict mode reserved word"),
        (
            "import { nope } from './exports.mjs';",
            "does not provide an export named 'nope'",
        ),
    ] {
        let error = main_code_error(source);
        assert_eq!(error.kind, ScriptErrorKind::Load, "{source}");
        assert_eq!(error.name.as_deref(), Some("SyntaxError"), "{source}");
        assert!(error.message.contains(message), "{}", error.message);
    }
}

/// Writes `bytes` to a new file with `suffix` in `dir`.
fn temp_file(dir: &Path, suffix: &str, bytes: &[u8]) -> tempfile::NamedTempFile {
    let mut file = tempfile::Builder::new()
        .suffix(suffix)
        .tempfile_in(dir)
        .unwrap();
    file.write_all(bytes).unwrap();
    file
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test makes the symlink the hook returns"
)]
fn a_hook_url_naming_a_symlink_to_an_imported_file_is_that_module() {
    let dir = tempfile::tempdir().unwrap();
    let real = temp_file(
        dir.path(),
        ".mjs",
        b"globalThis.evaluations = (globalThis.evaluations ?? 0) + 1;\nexport const id = {};\n",
    );
    let link = dir.path().join("link.mjs");
    std::os::unix::fs::symlink(real.path(), &link).unwrap();
    let source = format!(
        "import {{ id as direct }} from '{}';
         import {{ id as hooked }} from 'via-link';
         globalThis.out = [direct === hooked, globalThis.evaluations];",
        real.path().display()
    );
    let root = dir.path().to_owned();
    let out = compact_engine::run(move |builder| {
        let mut runtime = builder
            .project_root(root)
            .module_hook(Table {
                seen: Rc::default(),
                answers: vec![(
                    "via-link",
                    Substitution::Url(Url::from_file_path(link).unwrap()),
                )],
            })
            .build()?;
        runtime.run_main_code("main", source)?;
        support::eval_json(&mut runtime, "globalThis.out")
    })
    .unwrap()
    .unwrap();
    assert_eq!(out, json!([true, 1]));
}

/// Node 24 skips a leading UTF-8 BOM in each of these and gives
/// `["esm","cjs","ts",1,1]`.
#[test]
fn a_leading_bom_is_skipped_in_esm_commonjs_typescript_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let esm = temp_file(dir.path(), ".mjs", b"\xef\xbb\xbfexport const v = 'esm';");
    let cjs = temp_file(dir.path(), ".cjs", b"\xef\xbb\xbfexports.v = 'cjs';");
    let ts = temp_file(
        dir.path(),
        ".ts",
        b"\xef\xbb\xbfexport const v: string = 'ts';",
    );
    let json = temp_file(dir.path(), ".json", b"\xef\xbb\xbf{\"v\": 1}");
    let source = format!(
        "import {{ v as esm }} from '{}';
         import {{ v as cjs }} from '{}';
         import {{ v as ts }} from '{}';
         import json from '{}' with {{ type: 'json' }};
         import {{ load }} from '{}';
         globalThis.out = [esm, cjs, ts, json.v, load('{}').v];",
        esm.path().display(),
        cjs.path().display(),
        ts.path().display(),
        json.path().display(),
        support::fixture("api/requires.cjs").display(),
        json.path().display(),
    );
    let root = dir.path().to_owned();
    let out = compact_engine::run(move |builder| {
        let mut runtime = builder.project_root(root).build()?;
        runtime.run_main_code("main", source)?;
        support::eval_json(&mut runtime, "globalThis.out")
    })
    .unwrap()
    .unwrap();
    assert_eq!(out, json!(["esm", "cjs", "ts", 1, 1]));
}

#[test]
fn a_static_import_inside_a_dynamic_import_reports_dynamic() {
    let (result, seen) = with_table(
        Vec::new(),
        &[
            ("virtual", "export const value = 7;"),
            ("outer", "import 'virtual';"),
        ],
        |runtime| {
            runtime
                .run_main_code("main", "await import('outer');")
                .map(drop)
        },
    );
    result.unwrap();
    let kinds: Vec<_> = seen
        .iter()
        .map(|(specifier, kind, _)| (specifier.as_str(), *kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("outer", ImportKind::Dynamic),
            ("virtual", ImportKind::Dynamic)
        ]
    );
}
