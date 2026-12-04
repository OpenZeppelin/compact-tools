//! `vi.mock`: the module hook that swaps a mocked specifier for a generated facade, and
//! the table it shares with `op_ct_mock`.
//!
//! Nothing is hoisted. The hook records every specifier it sees, and mocking one that was
//! already requested, in any form and resolved or not, is refused with the first importer
//! named. Facades live in a temp directory per file, removed with the file's state.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::rc::Rc;

use compact_engine::{ModuleHook, Request, Substitution, Url};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use serde_json::Value;
use tempfile::TempDir;

/// The mock table, shared by the hook and the op on the file's JS thread.
pub(crate) type SharedMocks = Rc<RefCell<MockTable>>;

/// One file's mocks.
pub(crate) struct MockTable {
    /// Each specifier requested so far, with its first referrer.
    seen: HashMap<String, Url>,
    /// Each mocked specifier's facade file.
    facades: HashMap<String, PathBuf>,
    /// Created on the first `vi.mock` of the file.
    dir: Option<TempDir>,
    /// Facades written so far, for unique file names.
    written: usize,
    temp_root: PathBuf,
    /// The test root as a `file:` URL with a trailing slash, for messages.
    root_url: String,
}

impl MockTable {
    pub fn new(temp_root: PathBuf, root_url: String) -> Self {
        Self {
            seen: HashMap::new(),
            facades: HashMap::new(),
            dir: None,
            written: 0,
            temp_root,
            root_url,
        }
    }

    /// Writes the facade for `specifier` exporting `names`, replacing an earlier one that
    /// was never imported.
    fn register(&mut self, specifier: &str, names: &[String]) -> Result<(), String> {
        if let Some(referrer) = self.seen.get(specifier) {
            let importer = referrer
                .as_str()
                .strip_prefix(&self.root_url)
                .unwrap_or(referrer.as_str());
            return Err(format!(
                "compact-test: '{specifier}' was imported by {importer} before vi.mock('{specifier}') ran; compact-test does not hoist vi.mock. Import the code under test with a dynamic import() after vi.mock"
            ));
        }
        let dir = if let Some(dir) = &self.dir {
            dir.path().to_owned()
        } else {
            let dir = tempfile::Builder::new()
                .prefix("compact-test-mocks-")
                .tempdir_in(&self.temp_root)
                .map_err(|error| {
                    format!("compact-test: cannot create a mock directory: {error}")
                })?;
            let path = dir.path().to_owned();
            self.dir = Some(dir);
            path
        };
        self.written += 1;
        let path = dir.join(format!("{}.mjs", self.written));
        std::fs::write(&path, facade_source(specifier, names))
            .map_err(|error| format!("compact-test: cannot write a mock facade: {error}"))?;
        self.facades.insert(specifier.to_owned(), path);
        Ok(())
    }
}

/// A module that re-exports each name of the registered value. Names and the specifier are
/// JSON string literals, so any key works.
fn facade_source(specifier: &str, names: &[String]) -> String {
    let mut source = format!(
        "const m = globalThis[Symbol.for('compact-test.internal')].mockValue({});\n",
        Value::from(specifier)
    );
    let mut exports = Vec::with_capacity(names.len());
    for (index, name) in names.iter().enumerate() {
        let literal = Value::from(name.as_str());
        let _ = writeln!(source, "const e{index} = m[{literal}];");
        exports.push(format!("e{index} as {literal}"));
    }
    let _ = writeln!(source, "export {{ {} }};", exports.join(", "));
    source
}

/// The runner's own modules, which only the built-in modules and the main code import.
const INTERNAL_PREFIX: &str = "compact-test/internal/";

/// The engine's URL schemes for built-in modules and for main code.
const RUNNER_SCHEMES: [&str; 2] = ["engine", "engine-main"];

/// Whether `request` names a runner module, bare or by its `engine:` URL.
fn names_runner_module(request: &Request<'_>) -> bool {
    request.specifier.starts_with(INTERNAL_PREFIX)
        || request
            .resolved
            .is_some_and(|url| url.scheme() == "engine" && url.path().starts_with(INTERNAL_PREFIX))
}

/// Substitutes a mocked specifier's facade, and records every specifier it is asked
/// about, the substituted ones included. A spec's import of a runner module fails.
pub(crate) struct MockHook(pub SharedMocks);

impl ModuleHook for MockHook {
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution> {
        if names_runner_module(request) && !RUNNER_SCHEMES.contains(&request.referrer.scheme()) {
            // An unregistered built-in name fails the import, naming the specifier.
            let refused = format!("{} (runner modules only)", request.specifier);
            return Some(Substitution::Builtin(refused));
        }
        // A busy table cannot tell whether the specifier is mocked: fail the import.
        let Ok(mut table) = self.0.try_borrow_mut() else {
            let refused = format!("{} (mock table busy)", request.specifier);
            return Some(Substitution::Builtin(refused));
        };
        table
            .seen
            .entry(request.specifier.to_owned())
            .or_insert_with(|| request.referrer.clone());
        let facade = table.facades.get(request.specifier)?;
        Url::from_file_path(facade).ok().map(Substitution::Url)
    }
}

#[op2]
#[allow(
    clippy::needless_pass_by_value,
    reason = "op2 deserialises a serde argument into an owned value"
)]
pub(crate) fn op_ct_mock(
    state: &mut OpState,
    #[string] specifier: &str,
    #[serde] names: Vec<String>,
) -> Result<(), JsErrorBox> {
    let shared = state
        .try_borrow::<SharedMocks>()
        .ok_or_else(|| JsErrorBox::generic("compact-test: vi.mock is unavailable here"))?;
    let mut table = shared
        .try_borrow_mut()
        .map_err(|_| JsErrorBox::generic("compact-test: vi.mock is unavailable here"))?;
    table
        .register(specifier, &names)
        .map_err(JsErrorBox::generic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(dir: &std::path::Path) -> MockTable {
        MockTable::new(dir.to_owned(), "file:///root/".to_owned())
    }

    #[test]
    fn a_facade_exports_every_name_as_a_string_literal() {
        let names = ["value".to_owned(), "odd-name".to_owned()];
        assert_eq!(
            facade_source("fake-pkg", &names),
            "const m = globalThis[Symbol.for('compact-test.internal')].mockValue(\"fake-pkg\");\n\
             const e0 = m[\"value\"];\n\
             const e1 = m[\"odd-name\"];\n\
             export { e0 as \"value\", e1 as \"odd-name\" };\n"
        );
    }

    #[test]
    fn mocking_a_seen_specifier_names_the_first_importer() {
        let temp = tempfile::tempdir().unwrap();
        let mut mocks = table(temp.path());
        let referrer = Url::parse("file:///root/src/users.ts").unwrap();
        mocks.seen.insert("fake-pkg".to_owned(), referrer);
        let error = mocks.register("fake-pkg", &[]).unwrap_err();
        assert!(
            error.starts_with("compact-test: 'fake-pkg' was imported by src/users.ts before"),
            "{error}"
        );
    }

    #[test]
    fn a_table_that_cannot_be_borrowed_fails_the_import() {
        let temp = tempfile::tempdir().unwrap();
        let mocks: SharedMocks = Rc::new(RefCell::new(table(temp.path())));
        let hook = MockHook(Rc::clone(&mocks));
        let referrer = Url::parse("file:///root/a.test.ts").unwrap();
        let request = Request {
            specifier: "fake-pkg",
            referrer: &referrer,
            resolved: None,
            kind: compact_engine::ImportKind::Static,
        };
        let held = mocks.borrow_mut();
        let substitution = hook.substitute(&request);
        drop(held);
        assert!(
            matches!(&substitution, Some(Substitution::Builtin(name)) if name.starts_with("fake-pkg")),
            "{substitution:?}"
        );
    }

    #[test]
    fn facades_live_in_one_directory_removed_with_the_table() {
        let temp = tempfile::tempdir().unwrap();
        let mut mocks = table(temp.path());
        mocks.register("a", &["x".to_owned()]).unwrap();
        mocks.register("b", &[]).unwrap();
        let dir = mocks.dir.as_ref().unwrap().path().to_owned();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        drop(mocks);
        assert!(!dir.exists());
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
    }
}
