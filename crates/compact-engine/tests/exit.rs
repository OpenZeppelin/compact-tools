//! The exit test: one compiled contract, unmodified, run on three pinned runtimes, prints
//! what Node prints. The references in `node.out` come from Node, never from the engine;
//! `tests/fixtures/README.md` has the compile, install and bless commands.

mod support;

use std::io::{Seek, Write};
use std::path::{Path, PathBuf};

use compact_engine::deno_core::url::Url;
use compact_engine::{Console, EngineError, Frame, JsThread, Output, ScriptError};

/// Starts `main.mjs` in `dir` on its own JS thread, as every pin runs: empty env, captured
/// console.
fn spawn_main(dir: PathBuf) -> JsThread<Result<Output, EngineError>> {
    compact_engine::spawn("pin", move |builder| {
        let mut runtime = builder
            .project_root(dir)
            .console(Console::Capture)
            .build()?;
        runtime.run_main_module(Path::new("main.mjs"))?;
        Ok(runtime.take_output())
    })
    .unwrap()
}

/// Runs `main.mjs` of the fixture `case`, whose packages are installed in `pin`. A missing
/// install fails here, never skips.
fn run_case(pin: &str, case: &str) -> Output {
    support::require_installed(&support::fixture(pin)).unwrap_or_else(|error| panic!("{error}"));
    spawn_main(support::fixture(case))
        .join()
        .unwrap()
        .unwrap_or_else(|error| panic!("{error}"))
}

fn node_out(case: &str) -> String {
    std::fs::read_to_string(support::fixture(case).join("node.out")).unwrap()
}

/// The case prints its `node.out` byte for byte with empty stderr, and the pin's fixture
/// tree is the same before and after.
fn assert_matches_node(pin: &str, case: &str) {
    let tree = support::fixture(pin);
    let before = support::tree_hash(&tree);
    let output = run_case(pin, case);
    assert_eq!(output.stderr, "");
    assert_eq!(
        support::compare(&output.stdout, &node_out(case)),
        Ok(()),
        "engine stdout:\n{}",
        output.stdout
    );
    assert_eq!(output.stdout, node_out(case));
    assert_eq!(support::tree_hash(&tree), before, "{pin} changed");
}

#[test]
fn pin_0_21_matches_node() {
    assert_matches_node("pin-0.21", "pin-0.21");
}

#[test]
fn pin_0_19_matches_node() {
    assert_matches_node("pin-0.19", "pin-0.19");
}

#[test]
fn pin_0_16_matches_node() {
    assert_matches_node("pin-0.16", "pin-0.16");
}

#[test]
fn pin_0_16_rejects_a_0_21_contract() {
    assert_matches_node("pin-0.16", "pin-0.16/mismatch");
}

#[test]
fn a_changed_byte_fails_the_comparison() {
    let output = run_case("pin-0.21", "pin-0.21");
    let expected = node_out("pin-0.21");
    assert_eq!(support::compare(&output.stdout, &expected), Ok(()));
    let marker = r#""constructor.state","value":""#;
    let state = expected.find(marker).unwrap() + marker.len();
    let digit = expected.as_bytes()[state];
    let flipped = if digit == b'0' { "1" } else { "0" };
    let mut changed = expected.clone();
    changed.replace_range(state..=state, flipped);
    assert_eq!(support::compare(&output.stdout, &changed), Err(vec![3]));
}

#[test]
fn another_pins_transcript_does_not_match() {
    let output = run_case("pin-0.21", "pin-0.21");
    assert_eq!(
        support::compare(&output.stdout, &node_out("pin-0.19")),
        Err(vec![1, 8])
    );
}

#[test]
fn missing_install_fails_with_the_command() {
    let empty = tempfile::tempdir().unwrap();
    let error = support::require_installed(empty.path()).unwrap_err();
    assert!(
        error.contains(&format!(
            "run: npm ci --ignore-scripts --prefix {}",
            empty.path().display()
        )),
        "{error}"
    );
}

#[test]
fn the_tree_hash_changes_with_one_byte_of_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    file.write_all(b"a").unwrap();
    let before = support::tree_hash(dir.path());
    assert_eq!(support::tree_hash(dir.path()), before);
    file.rewind().unwrap();
    file.write_all(b"b").unwrap();
    assert_ne!(support::tree_hash(dir.path()), before);
}

#[test]
fn four_concurrent_runs_of_one_pin_print_the_same_bytes() {
    let dir = support::fixture("pin-0.21");
    support::require_installed(&dir).unwrap_or_else(|error| panic!("{error}"));
    let threads: Vec<_> = (0..4).map(|_| spawn_main(dir.clone())).collect();
    let expected = node_out("pin-0.21");
    for thread in threads {
        assert_eq!(thread.join().unwrap().unwrap().stdout, expected);
    }
}

/// The frames of the contract's uncaught failed assert, as file, line and column.
fn failed_assert_frames(external_source_maps: bool) -> Vec<(String, u32, u32)> {
    let dir = support::fixture("pin-0.21");
    support::require_installed(&dir).unwrap_or_else(|error| panic!("{error}"));
    let error = compact_engine::run(move |builder| {
        let mut runtime = builder
            .project_root(dir)
            .console(Console::Capture)
            .external_source_maps(external_source_maps)
            .build()?;
        runtime.run_main_module(Path::new("fails-assert.mjs"))?;
        Ok::<_, EngineError>(())
    })
    .unwrap()
    .unwrap_err();
    let EngineError::Script(error) = error else {
        panic!("not a script error: {error:?}");
    };
    let ScriptError {
        name,
        message,
        frames,
        ..
    } = *error;
    assert_eq!(name.as_deref(), Some("CompactError"));
    assert_eq!(message, "failed assert: already incremented");
    frames
        .into_iter()
        .take(3)
        .map(
            |Frame {
                 url, line, column, ..
             }| (url.unwrap(), line.unwrap(), column.unwrap()),
        )
        .collect()
}

fn fixture_url(name: &str) -> String {
    let path = std::fs::canonicalize(support::fixture(name)).unwrap();
    Url::from_file_path(path).unwrap().into()
}

#[test]
fn contract_frames_stay_in_index_js_without_source_maps() {
    let contract = fixture_url("pin-0.21/contract/index.js");
    assert_eq!(
        failed_assert_frames(false),
        [
            (
                fixture_url("pin-0.21/node_modules/@midnight-ntwrk/compact-runtime/dist/error.js"),
                41,
                15
            ),
            (contract.clone(), 238, 22),
            (contract, 158, 37),
        ]
    );
}

#[test]
fn the_compilers_map_sends_contract_frames_to_counter_compact() {
    let source = fixture_url("Counter.compact");
    assert_eq!(
        failed_assert_frames(true),
        [
            (
                fixture_url("pin-0.21/node_modules/@midnight-ntwrk/compact-runtime/dist/error.js"),
                41,
                15
            ),
            (source.clone(), 10, 22),
            (source, 12, 2),
        ]
    );
}
