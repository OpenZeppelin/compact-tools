//! The README's Compact-to-output example. Its Rust block is `no_run` because it needs the
//! pin-0.21 install; this test makes the same calls and keeps the README's blocks equal to
//! the fixture files and Node's `example.out`.

mod support;

use std::path::Path;

use compact_engine::{Console, EngineError};

const README: &str = include_str!("../README.md");

/// The README's first code block fenced as `lang`.
fn readme_block(lang: &str) -> Option<&'static str> {
    README
        .split_once(&format!("```{lang}\n"))
        .and_then(|(_, rest)| rest.split_once("```"))
        .map(|(block, _)| block)
}

#[test]
fn the_readme_compact_block_is_the_contract() {
    assert_eq!(
        readme_block("compact"),
        Some(include_str!("fixtures/Counter.compact"))
    );
}

#[test]
fn the_readme_typescript_block_is_the_driver() {
    assert_eq!(
        readme_block("ts"),
        Some(include_str!("fixtures/pin-0.21/example.ts"))
    );
}

#[test]
fn the_readme_states_nodes_output() {
    let expected = include_str!("fixtures/pin-0.21/example.out");
    let block = readme_block("rust,no_run").unwrap();
    let assertion = format!("assert_eq!(output.stdout, {expected:?});");
    assert!(block.contains(&assertion), "missing: {assertion}");
}

#[test]
fn the_driver_prints_nodes_output() {
    let dir = support::fixture("pin-0.21");
    support::require_installed(&dir).unwrap_or_else(|error| panic!("{error}"));
    let output = compact_engine::run(move |builder| {
        let mut runtime = builder
            .project_root(dir)
            .console(Console::Capture)
            .build()?;
        runtime.run_main_module(Path::new("example.ts"))?;
        Ok::<_, EngineError>(runtime.take_output())
    })
    .unwrap()
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(output.stderr, "");
    assert_eq!(output.stdout, include_str!("fixtures/pin-0.21/example.out"));
}
