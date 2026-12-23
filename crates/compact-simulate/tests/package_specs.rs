//! The drift guard: the simulator package's own spec files, unedited, run under
//! `compact-test` against the built-in modules, on committed contract artifacts and the
//! `package-specs` fixture install.
//!
//! The built-in is the package's `src` text, so what this guards is the embedding: the
//! file list, the strip, the relative joins, the redirect and the registration. Unix
//! only: the tree links `node_modules` to the fixture install, and CI's Rust job runs on
//! Linux.

#![cfg(unix)]

mod support;

use std::borrow::Cow;

use compact_engine::{EngineError, RuntimeBuilder};
use compact_test::TestStatus;
use sha2::{Digest, Sha256};

use support::{Src, Tree};

/// Every test of every package spec passes: a skip or a todo fails the guard too, since
/// a mutated `isLiveBackend` turns a describe into skips without failing anything.
#[test]
fn the_package_specs_all_pass_on_the_builtin() {
    let tree = Tree::new(Src::Package);
    let report = tree.run(true, Vec::new());
    assert_eq!(report.files.len(), support::spec_count());
    let not_passed = support::not_passed(&report);
    assert!(
        not_passed.is_empty(),
        "the package's specs must all pass on the built-in simulator. A failure means the \
         embedding differs from packages/simulator/src; a new skip in the specs needs this \
         guard changed in the same commit:\n{not_passed:#?}"
    );
    assert!(support::test_count(&report) > 0);
}

/// With every `src` file throwing on load, the redirected run still passes: no source
/// loads from disk. Without the redirect the same tree fails.
#[test]
fn a_throwing_src_copy_passes_only_through_the_redirect() {
    let tree = Tree::new(Src::Throwing);
    let redirected = tree.run(true, Vec::new());
    assert_eq!(support::not_passed(&redirected), Vec::<String>::new());
    let from_disk = tree.run(false, Vec::new());
    let errors: Vec<String> = from_disk
        .files
        .iter()
        .flat_map(|file| &file.errors)
        .map(|error| error.failure.headline())
        .collect();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("src loaded from disk")),
        "{errors:#?}"
    );
}

/// A built-in whose body throws fails every file that imports it, and the run.
#[test]
fn a_throwing_builtin_body_fails_the_run() {
    let tree = Tree::new(Src::Package);
    let entry = format!("{}index.ts", compact_simulate::INTERNAL_PREFIX);
    let index = compact_simulate::builtins()
        .unwrap()
        .iter()
        .find(|builtin| builtin.specifier == entry)
        .unwrap();
    // The exports stay, so importers link and then evaluate the throw.
    let throwing = format!("throw new Error('built-in body throws');\n{}", index.source);
    let report = tree.run(true, vec![(entry, Cow::Owned(throwing))]);
    assert_eq!(report.exit_code(false), 1);
    let failed: Vec<_> = report
        .files
        .iter()
        .filter(|file| !file.errors.is_empty())
        .collect();
    assert!(!failed.is_empty());
    for file in failed {
        assert_eq!(
            file.errors[0].failure.headline(),
            "Error: built-in body throws",
            "{}",
            file.relative
        );
    }
}

/// The tests vitest 5.1.1 failed on `packages/simulator` with the same replacement in
/// `src/core/ContractSimulator.ts`; every other test passed.
const PERSISTENT_CALLER_IGNORED: [(&str, &str); 2] = [
    (
        "test/integration/Caller.test.ts",
        "the as() caller on the dry backend > runs an as(null) call as the default caller while a persistent caller is set",
    ),
    (
        "test/integration/FlatCircuits.test.ts",
        "flat circuit methods > calls > takes the caller from as() and setPersistentCaller()",
    ),
];

/// A behaviour change in the embedded code fails the tests it fails under vitest.
#[test]
fn a_mutated_builtin_fails_what_vitest_fails() {
    let source = compact_simulate::sources()
        .iter()
        .find(|source| source.path == "core/ContractSimulator.ts")
        .unwrap();
    let original = "        : this.persistentCallerOverride;\n";
    assert_eq!(source.text.matches(original).count(), 1);
    let mutated = source.text.replacen(original, "        : null;\n", 1);
    let specifier = format!("{}{}", compact_simulate::INTERNAL_PREFIX, source.path);
    let stripped = compact_engine::strip_types(&specifier, &mutated).unwrap();
    let tree = Tree::new(Src::Package);
    let report = tree.run(true, vec![(specifier, Cow::Owned(stripped))]);
    let mut failed = Vec::new();
    for file in &report.files {
        assert!(
            file.errors.is_empty(),
            "{}: {:?}",
            file.relative,
            file.errors
        );
        for test in &file.tests {
            match test.status {
                TestStatus::Passed => {}
                TestStatus::Failed => failed.push((file.relative.clone(), test.full_name())),
                other => panic!("{} > {}: {other:?}", file.relative, test.full_name()),
            }
        }
    }
    let expected: Vec<(String, String)> = PERSISTENT_CALLER_IGNORED
        .iter()
        .map(|(file, name)| ((*file).to_owned(), (*name).to_owned()))
        .collect();
    assert_eq!(failed, expected);
}

/// The built-in for `path` with one text replacement, which must match exactly once.
fn mutated(path: &str, original: &str, replacement: &str) -> (String, Cow<'static, str>) {
    let source = compact_simulate::sources()
        .iter()
        .find(|source| source.path == path)
        .unwrap();
    assert_eq!(source.text.matches(original).count(), 1, "{path}");
    let text = source.text.replacen(original, replacement, 1);
    let specifier = format!("{}{path}", compact_simulate::INTERNAL_PREFIX);
    let stripped = compact_engine::strip_types(&specifier, &text).unwrap();
    (specifier, Cow::Owned(stripped))
}

/// With `isLiveBackend` returning true, vitest 5.1.1 skips the 21 tests of the
/// `FlatCircuits.test.ts` describe `flat circuit methods` and fails none, so only the all-passed rule sees the change.
#[test]
fn a_skip_only_mutant_fails_the_all_passed_rule() {
    let builtin = mutated(
        "live/registry.ts",
        "  return process.env.MIDNIGHT_BACKEND === 'live';\n",
        "  return true;\n",
    );
    let report = Tree::new(Src::Package).run(true, vec![builtin]);
    let not_passed = support::not_passed(&report);
    assert!(!not_passed.is_empty());
    for line in &not_passed {
        assert!(
            line.starts_with("test/integration/FlatCircuits.test.ts > flat circuit methods > ")
                && line.contains(": Skipped"),
            "{line}"
        );
    }
}

/// A probe at `factory/` makes the dynamic import `createSimulator.ts` makes of
/// `../live/LiveBackend.js`.
const PROBE: &str = "export const loadLive = () => import('../live/LiveBackend.js');\n";

const IDENTITY_SPEC: &str = "import * as entry from '@openzeppelin/compact-simulator';
import { expect, it } from 'vitest';
import * as dryJs from '../../src/backend/DryBackend.js';
import * as createJs from '../../src/factory/createSimulator.js';
import * as createTs from '../../src/factory/createSimulator.ts';
import { loadLive } from '../../src/factory/probe.js';
import * as indexJs from '../../src/index.js';
import * as indexTs from '../../src/index.ts';
import * as liveJs from '../../src/live/LiveBackend.js';
import * as liveTs from '../../src/live/LiveBackend.ts';
import { DryBackend as fromHelper } from './helper.ts';

it('every spelling of a source is one module', async () => {
  expect(indexTs).toBe(indexJs);
  expect(createTs).toBe(createJs);
  expect(liveTs).toBe(liveJs);
  expect(entry).not.toBe(indexJs);
  expect(Object.keys(entry)).toStrictEqual(Object.keys(indexJs));
  for (const key of Object.keys(indexJs)) {
    expect(entry[key]).toBe(indexJs[key]);
  }
  expect(dryJs.DryBackend).toBe(entry.DryBackend);
  expect(fromHelper).toBe(entry.DryBackend);
  expect(await loadLive()).toBe(liveJs);
});
";

/// Each source is one module however it is spelled: `.js` or `.ts` from a spec or a
/// helper, the package name, or a built-in's own relative import.
#[test]
fn every_spelling_of_a_source_gets_one_module() {
    let tree = Tree::new(Src::Package);
    tree.write("src/factory/probe.ts", PROBE);
    tree.write("test/identity/identity.test.ts", IDENTITY_SPEC);
    tree.write(
        "test/identity/helper.ts",
        "export { DryBackend } from '../../src/index.js';\n",
    );
    let probe = (
        format!("{}factory/probe.ts", compact_simulate::INTERNAL_PREFIX),
        Cow::Borrowed(PROBE),
    );
    let report = tree.run_only(&["test/identity/"], true, vec![probe]);
    assert_eq!(report.files.len(), 1);
    assert_eq!(support::test_count(&report), 1);
    assert_eq!(support::not_passed(&report), Vec::<String>::new());
}

/// Imports every built-in in an engine runtime over the fixture install, the sources no
/// spec imports included.
#[test]
fn every_builtin_links() {
    let tree = Tree::new(Src::Package);
    let root = tree.root().to_owned();
    let failed = compact_engine::run(move |builder: RuntimeBuilder| {
        let builtins = compact_simulate::builtins().unwrap();
        let mut builder = builder.project_root(root);
        for builtin in builtins {
            let source: &'static str = &builtin.source;
            builder = builder.builtin_module(builtin.specifier.clone(), source);
        }
        let mut runtime = builder.build()?;
        let mut failed = Vec::new();
        for builtin in builtins {
            if let Err(error) = runtime.import(&builtin.specifier) {
                failed.push(format!("{}: {error}", builtin.specifier));
            }
        }
        Ok::<_, EngineError>(failed)
    })
    .unwrap()
    .unwrap();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The entry's exports are `src/index.ts`'s, loaded from disk, with no `default`.
#[test]
fn the_entry_exports_what_src_index_exports() {
    let tree = Tree::new(Src::Package);
    let root = tree.root().to_owned();
    let keys = compact_engine::run(move |builder: RuntimeBuilder| {
        let mut builder = builder.project_root(root);
        for builtin in compact_simulate::builtins().unwrap() {
            let source: &'static str = &builtin.source;
            builder = builder.builtin_module(builtin.specifier.clone(), source);
        }
        let mut runtime = builder.build()?;
        runtime.run_main_code(
            "main",
            "import * as entry from '@openzeppelin/compact-simulator';
             import * as disk from './src/index.ts';
             globalThis.keys = JSON.stringify([
               Object.keys(entry).sort(), Object.keys(disk).sort(), 'default' in entry,
             ]);",
        )?;
        let keys = runtime.execute_script("keys.js", "globalThis.keys")?;
        runtime.value_string(&keys)
    })
    .unwrap()
    .unwrap();
    let (entry, disk, has_default): (Vec<String>, Vec<String>, bool) =
        serde_json::from_str(&keys).unwrap();
    assert!(!entry.is_empty());
    assert_eq!(entry, disk);
    assert!(!has_default);
}

/// The committed artifacts were compiled from these sample contracts.
#[test]
fn committed_artifacts_match_the_sample_contracts() {
    let manifest =
        std::fs::read_to_string(support::fixtures().join("sample-contracts.sha256")).unwrap();
    let samples = support::package_dir().join("test/fixtures/sample-contracts");
    let mut actual = String::new();
    for path in support::files(&samples) {
        if path.parent() == Some(samples.as_path())
            && path.extension().is_some_and(|ext| ext == "compact")
        {
            let hash = hex::encode(Sha256::digest(std::fs::read(&path).unwrap()));
            let name = path.file_name().unwrap().to_string_lossy();
            for part in [hash.as_str(), "  ", &name, "\n"] {
                actual.push_str(part);
            }
        }
    }
    assert!(
        manifest == actual,
        "a sample contract changed since the committed artifacts were compiled. From the \
         repo root, run `cargo run -p compact-build --bin compact-compiler -- +0.38.0 \
         --src packages/simulator/test/fixtures/sample-contracts --out \
         crates/compact-simulate/tests/fixtures/artifacts --skip-zk`, check that each \
         `contract/index.js` exists, and write the `sha256sum` of each sample contract, \
         by file name, to crates/compact-simulate/tests/fixtures/sample-contracts.sha256.\n\
         committed:\n{manifest}\nnow:\n{actual}"
    );
}

fn json(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The fixture installs the runtime the package's own tests run on.
#[test]
fn the_guard_fixture_pins_the_package_runtime() {
    let fixture = json(&support::fixtures().join("package-specs/package.json"));
    let package = json(&support::package_dir().join("package.json"));
    let name = "@midnightntwrk/compact-runtime-v1";
    assert!(
        fixture["dependencies"][name].is_string(),
        "package-specs/package.json has no {name}"
    );
    assert_eq!(
        fixture["dependencies"][name], package["devDependencies"][name],
        "update package-specs/package.json and its lock with the package's pin"
    );
}

/// No midnight-js package is installed, so a dry-path import of one fails the guard.
#[test]
fn the_guard_fixture_holds_no_midnight_js() {
    let fixture = json(&support::fixtures().join("package-specs/package.json"));
    let names: Vec<&String> = fixture["dependencies"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert!(!names.is_empty());
    assert!(
        names.iter().all(|name| !name.contains("midnight-js")),
        "{names:?}"
    );
}

#[test]
fn the_guard_tree_links_only_node_modules() {
    let tree = Tree::new(Src::Package);
    for dir in ["test", "src"] {
        let top = std::fs::symlink_metadata(tree.root().join(dir)).unwrap();
        assert!(top.is_dir(), "{dir} is not a directory of its own");
        for path in support::files(&tree.root().join(dir)) {
            let kind = std::fs::symlink_metadata(&path).unwrap().file_type();
            assert!(!kind.is_symlink(), "{}", path.display());
        }
    }
    assert_eq!(
        std::fs::read(tree.root().join("package.json")).unwrap(),
        std::fs::read(support::package_dir().join("package.json")).unwrap()
    );
    let modules = std::fs::symlink_metadata(tree.root().join("node_modules")).unwrap();
    assert!(modules.file_type().is_symlink());
}

#[test]
#[should_panic(
    expected = "npm ci --ignore-scripts --no-audit --no-fund --prefix crates/compact-simulate/tests/fixtures/package-specs"
)]
fn the_guard_fails_without_its_fixture_install() {
    let empty = tempfile::tempdir().unwrap();
    support::require_install(empty.path());
}
