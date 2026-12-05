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
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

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
    /// was never imported. Only a bare package specifier is taken, whoever calls.
    fn register(&mut self, specifier: &str, names: &[String]) -> Result<(), String> {
        if !is_mockable(specifier) {
            return Err(format!(
                "compact-test: vi.mock supports bare package specifiers only; got '{specifier}'"
            ));
        }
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

/// Prefixes of the built-in modules only other built-ins and the main code import: the
/// runner's own and the embedded simulator's per-file sources.
pub(crate) const INTERNAL_PREFIXES: [&str; 2] =
    ["compact-test/internal/", compact_simulate::INTERNAL_PREFIX];

/// Whether `vi.mock` takes `specifier`: a bare package specifier, never relative,
/// absolute, a URL, a Node builtin or an internal module.
fn is_mockable(specifier: &str) -> bool {
    !specifier.is_empty()
        && !specifier.starts_with(['.', '/'])
        && Url::parse(specifier).is_err()
        && !compact_engine::is_node_builtin(specifier)
        && !INTERNAL_PREFIXES
            .iter()
            .any(|prefix| specifier.starts_with(prefix))
}

/// The engine's URL schemes for built-in modules and for main code.
const RUNNER_SCHEMES: [&str; 2] = ["engine", "engine-main"];

/// The scheme of the runner's boot module, which imports the spec.
const MAIN_SCHEME: &str = "engine-main";

/// Whether `request` names an internal module, bare or by its `engine:` URL. The
/// spelling decides, never the hook's own substitution.
fn names_internal_module(request: &Request<'_>) -> bool {
    let internal = |path: &str| {
        INTERNAL_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
    };
    internal(request.specifier)
        || request
            .resolved
            .is_some_and(|url| url.scheme() == "engine" && internal(url.path()))
}

/// The first installed `@openzeppelin/compact-simulator` that the built-in shadowed in a
/// run: its directory and version. Shared by every file's hook.
pub(crate) type Shadowed = Arc<OnceLock<(PathBuf, String)>>;

/// The one module hook, in three steps; the first that applies decides:
///
/// 1. A spec's import of an internal module fails.
/// 2. A mocked specifier gets its facade. Every specifier asked about is recorded,
///    whatever the referrer, so a later `vi.mock` of it is refused.
/// 3. A file under a redirect directory is served by the built-in at its prefix plus
///    its path there, or fails when there is none: nothing there loads from disk. The
///    spec itself, imported by the boot module, is never redirected.
pub(crate) struct MockHook {
    pub mocks: SharedMocks,
    /// Canonical directories and their built-in prefixes.
    pub redirects: Vec<(PathBuf, String)>,
    /// Set when a project module gets the built-in simulator while a copy is installed
    /// where Node would find it; `None` when `[test] simulator` is set.
    pub shadowed: Option<Shadowed>,
}

/// Records the installed simulator that `request` would have loaded, when it is a project
/// module's request for the package name and the built-in serves it.
fn note_shadowed(shadowed: &Shadowed, request: &Request<'_>) {
    let serves_builtin = request.specifier == compact_simulate::SPECIFIER
        && request
            .resolved
            .is_some_and(|url| url.scheme() == "engine" && url.path() == request.specifier);
    if shadowed.get().is_some() || !serves_builtin || request.referrer.scheme() != "file" {
        return;
    }
    let Ok(importer) = request.referrer.to_file_path() else {
        return;
    };
    if let Some(found) = importer.parent().and_then(installed_simulator) {
        let _ = shadowed.set(found);
    }
}

/// The most characters of an installed version that the notice shows.
const SHOWN_VERSION_CHARS: usize = 32;

/// The nearest installed `@openzeppelin/compact-simulator` at or above `dir`, as Node
/// would find it, with its version (`unknown` when its `package.json` cannot be read).
/// The version comes from `node_modules`, so only ASCII graphic characters are kept and
/// it is cut to 32 characters before it reaches a terminal; nothing left reads as
/// `unknown`.
fn installed_simulator(dir: &Path) -> Option<(PathBuf, String)> {
    let dir = dir
        .ancestors()
        .map(|dir| dir.join("node_modules").join(compact_simulate::SPECIFIER))
        .find(|dir| dir.is_dir())?;
    let version = std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|package| {
            let version: String = package
                .get("version")?
                .as_str()?
                .chars()
                .filter(char::is_ascii_graphic)
                .take(SHOWN_VERSION_CHARS)
                .collect();
            (!version.is_empty()).then_some(version)
        })
        .unwrap_or_else(|| "unknown".to_owned());
    Some((dir, version))
}

impl ModuleHook for MockHook {
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution> {
        if names_internal_module(request) && !RUNNER_SCHEMES.contains(&request.referrer.scheme()) {
            // An unregistered built-in name fails the import, naming the specifier.
            let refused = format!("{} (runner modules only)", request.specifier);
            return Some(Substitution::Builtin(refused));
        }
        // A busy table cannot tell whether the specifier is mocked: fail the import.
        let Ok(mut table) = self.mocks.try_borrow_mut() else {
            let refused = format!("{} (mock table busy)", request.specifier);
            return Some(Substitution::Builtin(refused));
        };
        table
            .seen
            .entry(request.specifier.to_owned())
            .or_insert_with(|| request.referrer.clone());
        if let Some(facade) = table.facades.get(request.specifier) {
            return Url::from_file_path(facade).ok().map(Substitution::Url);
        }
        if let Some(shadowed) = &self.shadowed {
            note_shadowed(shadowed, request);
        }
        if request.referrer.scheme() == MAIN_SCHEME {
            return None;
        }
        redirected(&self.redirects, request.resolved?).map(Substitution::Builtin)
    }
}

/// The built-in serving `resolved` when it is a file under a redirect directory.
fn redirected(redirects: &[(PathBuf, String)], resolved: &Url) -> Option<String> {
    if resolved.scheme() != "file" {
        return None;
    }
    let path = resolved.to_file_path().ok()?;
    redirects.iter().find_map(|(dir, prefix)| {
        let relative = path.strip_prefix(dir).ok()?;
        let parts: Vec<_> = relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        Some(format!("{prefix}{}", parts.join("/")))
    })
}

#[op2]
#[allow(
    clippy::needless_pass_by_value,
    reason = "op2 deserialises a serde argument into an owned value"
)]
pub(crate) fn op_ct_mock(
    state: &mut OpState,
    #[serde] specifier: serde_json::Value,
    #[serde] names: Vec<String>,
) -> Result<(), JsErrorBox> {
    // Taken as a value: a `#[string]` argument would coerce a non-string to text.
    let Value::String(specifier) = specifier else {
        return Err(JsErrorBox::generic(format!(
            "compact-test: vi.mock supports bare package specifiers only; got {specifier}"
        )));
    };
    let shared = state
        .try_borrow::<SharedMocks>()
        .ok_or_else(|| JsErrorBox::generic("compact-test: vi.mock is unavailable here"))?;
    let mut table = shared
        .try_borrow_mut()
        .map_err(|_| JsErrorBox::generic("compact-test: vi.mock is unavailable here"))?;
    table
        .register(&specifier, &names)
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
    fn register_takes_bare_package_specifiers_only() {
        let temp = tempfile::tempdir().unwrap();
        let mut mocks = table(temp.path());
        for specifier in [
            "",
            "./backend/DryBackend.js",
            "../x.ts",
            "/x.ts",
            "file:///x.ts",
            "node:fs",
            "fs",
            "fs/promises",
            "engine:@openzeppelin/compact-simulator",
            "engine-main:compact-test",
            "compact-test/internal/runner",
            "compact-simulate/internal/index.ts",
        ] {
            let error = mocks.register(specifier, &[]).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "compact-test: vi.mock supports bare package specifiers only; got '{specifier}'"
                )
            );
        }
        assert!(mocks.facades.is_empty());
        for specifier in ["fake-pkg", "@scope/pkg", "pkg/sub/path.js", "fs-extra"] {
            mocks.register(specifier, &[]).unwrap();
        }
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
        let hook = MockHook {
            mocks: Rc::clone(&mocks),
            redirects: Vec::new(),
            shadowed: None,
        };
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

    fn request<'a>(specifier: &'a str, referrer: &'a Url, resolved: &'a Url) -> Request<'a> {
        Request {
            specifier,
            referrer,
            resolved: Some(resolved),
            kind: compact_engine::ImportKind::Static,
        }
    }

    #[test]
    fn a_file_under_a_redirect_dir_names_its_builtin_and_the_spec_does_not() {
        let temp = tempfile::tempdir().unwrap();
        let hook = MockHook {
            mocks: Rc::new(RefCell::new(table(temp.path()))),
            redirects: vec![(PathBuf::from("/root/src"), "sim/".to_owned())],
            shadowed: None,
        };
        let spec = Url::parse("file:///root/test/a.test.ts").unwrap();
        let nested = Url::parse("file:///root/src/live/x.ts").unwrap();
        let outside = Url::parse("file:///root/srcx/y.ts").unwrap();
        let boot = Url::parse("engine-main:compact-test").unwrap();
        let builtin = |name: &str| Some(Substitution::Builtin(name.to_owned()));
        assert_eq!(
            hook.substitute(&request("../src/live/x.js", &spec, &nested)),
            builtin("sim/live/x.ts")
        );
        assert_eq!(
            hook.substitute(&request("../srcx/y.ts", &spec, &outside)),
            None
        );
        assert_eq!(
            hook.substitute(&request("./src/live/x.ts", &boot, &nested)),
            None
        );
    }

    #[test]
    fn a_spec_import_of_a_simulator_internal_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let hook = MockHook {
            mocks: Rc::new(RefCell::new(table(temp.path()))),
            redirects: Vec::new(),
            shadowed: None,
        };
        let spec = Url::parse("file:///root/a.test.ts").unwrap();
        let internal = Url::parse("engine:compact-simulate/internal/index.ts").unwrap();
        let entry = Url::parse("engine:@openzeppelin/compact-simulator").unwrap();
        for specifier in [
            "compact-simulate/internal/index.ts",
            "engine:compact-simulate/internal/index.ts",
        ] {
            assert!(
                matches!(
                    hook.substitute(&request(specifier, &spec, &internal)),
                    Some(Substitution::Builtin(name)) if name.ends_with("(runner modules only)")
                ),
                "{specifier}"
            );
        }
        let from_entry = request("compact-simulate/internal/index.ts", &entry, &internal);
        assert_eq!(hook.substitute(&from_entry), None);
    }

    #[test]
    fn the_refusal_comes_before_a_mock_and_a_mock_before_a_redirect() {
        let temp = tempfile::tempdir().unwrap();
        let mut mocks = table(temp.path());
        mocks.register("fake-pkg", &[]).unwrap();
        // Inserted directly: `register` itself refuses internal specifiers.
        let facade_path = mocks.facades["fake-pkg"].clone();
        mocks
            .facades
            .insert("compact-simulate/internal/index.ts".to_owned(), facade_path);
        let facade = Url::from_file_path(&mocks.facades["fake-pkg"]).unwrap();
        let hook = MockHook {
            mocks: Rc::new(RefCell::new(mocks)),
            redirects: vec![(PathBuf::from("/root/src"), "sim/".to_owned())],
            shadowed: None,
        };
        let spec = Url::parse("file:///root/a.test.ts").unwrap();
        let under = Url::parse("file:///root/src/index.ts").unwrap();
        assert!(
            matches!(
                hook.substitute(&request("compact-simulate/internal/index.ts", &spec, &under)),
                Some(Substitution::Builtin(name)) if name.ends_with("(runner modules only)")
            ),
            "the refusal must decide first"
        );
        assert_eq!(
            hook.substitute(&request("fake-pkg", &spec, &under)),
            Some(Substitution::Url(facade))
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
