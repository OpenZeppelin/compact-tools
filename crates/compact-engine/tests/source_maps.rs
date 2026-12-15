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
#[expect(
    clippy::disallowed_methods,
    reason = "mkfifo makes the FIFO; the test writes nothing else"
)]
fn a_map_that_is_a_fifo_is_refused_without_blocking() {
    use std::io::Write;
    use std::sync::mpsc;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("mkfifo")
        .arg(dir.path().join("gen.js.map"))
        .status()
        .unwrap();
    assert!(status.success());
    let mut module = tempfile::Builder::new()
        .suffix(".mjs")
        .tempfile_in(dir.path())
        .unwrap();
    module
        .write_all(b"export function fail() {\n  throw new Error('boom');\n}\n//# sourceMappingURL=gen.js.map\n")
        .unwrap();
    let module_path = module.path().to_owned();
    let root = dir.path().to_owned();
    let (done, result) = mpsc::channel();
    // A blocked read would never return: the receiver gives up instead of the suite.
    let thread = compact_engine::spawn("fifo-map", move |builder| {
        let outcome = builder
            .project_root(root)
            .external_source_maps(true)
            .build()
            .and_then(|mut runtime| {
                let main = runtime.run_main_code(
                    "main",
                    format!("export {{ fail }} from '{}';", module_path.display()),
                )?;
                runtime.call(&main, "fail", &[]).map(drop)
            });
        let _ = done.send(outcome);
    })
    .unwrap();
    let outcome = result.recv_timeout(Duration::from_secs(30)).unwrap();
    thread.join().unwrap();
    let EngineError::Script(error) = outcome.unwrap_err() else {
        panic!("not a script error");
    };
    let top = error.frames.first().and_then(|frame| frame.url.clone());
    assert_eq!(
        top,
        Some(Url::from_file_path(module.path()).unwrap().into())
    );
}

#[test]
fn an_inline_data_map_applies_whatever_the_setting() {
    assert_eq!(
        top_frame("./inline/gen.js", false),
        (fixture_url("with/Gen.compact"), 10, 5)
    );
}
