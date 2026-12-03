//! External source maps: off by default, applied only outside `node_modules` and only when
//! every source the map names exists.

mod support;

use compact_engine::deno_core::url::Url;
use compact_engine::{EngineError, Frame, ScriptError};

/// Calls `fail` from `module` and returns the first frame's file, line and column.
fn top_frame(module: &'static str, external_source_maps: bool) -> (String, u32, u32) {
    let error = support::with_fixture(
        "source-maps",
        move |builder| builder.external_source_maps(external_source_maps),
        move |runtime| {
            let main =
                runtime.run_main_code("main", format!("export {{ fail }} from '{module}';"))?;
            runtime.call(&main, "fail", &[]).map(drop)
        },
    )
    .unwrap_err();
    let EngineError::Script(error) = error else {
        panic!("not a script error: {error:?}");
    };
    let ScriptError { frames, .. } = *error;
    let Frame {
        url, line, column, ..
    } = frames.into_iter().next().expect("a frame");
    (
        url.expect("a file"),
        line.expect("a line"),
        column.expect("a column"),
    )
}

fn fixture_url(name: &str) -> String {
    let path = std::fs::canonicalize(support::fixture("source-maps").join(name)).unwrap();
    Url::from_file_path(path).unwrap().into()
}

#[test]
fn an_external_map_is_not_applied_by_default() {
    assert_eq!(
        top_frame("./with/gen.js", false),
        (fixture_url("with/gen.js"), 2, 9)
    );
}

#[test]
fn an_enabled_external_map_maps_the_frame_to_its_source() {
    assert_eq!(
        top_frame("./with/gen.js", true),
        (fixture_url("with/Gen.compact"), 10, 5)
    );
}

#[test]
fn a_map_naming_a_missing_source_is_refused() {
    assert_eq!(
        top_frame("./without/gen.js", true),
        (fixture_url("without/gen.js"), 2, 9)
    );
}

#[test]
fn node_modules_maps_are_never_applied() {
    assert_eq!(
        top_frame("mapped/gen.js", true),
        (fixture_url("node_modules/mapped/gen.js"), 2, 9)
    );
}

#[test]
fn an_inline_data_map_applies_whatever_the_setting() {
    assert_eq!(
        top_frame("./inline/gen.js", false),
        (fixture_url("with/Gen.compact"), 10, 5)
    );
}
