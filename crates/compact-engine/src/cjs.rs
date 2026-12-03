//! CommonJS export names, and the ES module facade the loader serves for a CommonJS file.
//!
//! The facade's default export is `module.exports`, as in Node, and so is its
//! `"module.exports"` export. Named exports come from a static analysis like Node's
//! cjs-module-lexer: `deno_ast`'s `analyze_cjs`, plus the `module.exports = require('x')`
//! re-export, with re-exports followed through every file they name.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

use deno_core::url::Url;

use crate::nesting;
use crate::resolve::format::Format;
use crate::resolve::{self, Mode, Resolved, Resolver};

/// The facade source for the CommonJS file at `path`, whose text is `source`. Names are
/// sorted, so the facade does not depend on hash order.
pub(crate) fn facade(path: &Path, url: &Url, source: &str, resolver: &Resolver) -> String {
    let path_literal = json_string(&path.to_string_lossy());
    let url_literal = json_string(url.as_str());
    let mut code = format!(
        "const m = globalThis[Symbol.for('compact-engine.internal')].loadCjs({path_literal}, {url_literal});\nexport default m;\n"
    );
    if nesting::exceeds(source, nesting::LIMIT) {
        return code;
    }
    code.push_str("export { m as \"module.exports\" };\n");
    let names = export_names(path, source, resolver);
    for (index, name) in names
        .iter()
        .filter(|name| !matches!(name.as_str(), "default" | "module.exports"))
        .enumerate()
    {
        let name = json_string(name);
        let _ = writeln!(
            code,
            "const e{index} = m?.[{name}];\nexport {{ e{index} as {name} }};"
        );
    }
    code
}

/// The names `path` exports, its re-exports followed. Each real path is read once, so a
/// re-export cycle ends, and the names are the union over the cycle.
pub(crate) fn export_names(path: &Path, source: &str, resolver: &Resolver) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut visited = HashSet::from([path.to_owned()]);
    let mut pending = vec![(path.to_owned(), source.to_owned())];
    while let Some((file, text)) = pending.pop() {
        let Some((exports, reexports)) = analyze(&file, &text) else {
            continue;
        };
        names.extend(exports);
        let dir = file.parent().unwrap_or(&file);
        for specifier in reexports {
            if let Some(target) = reexport_target(&specifier, dir, resolver)
                && visited.insert(target.clone())
                && crate::files::regular_file_len(&target).is_ok()
                && let Ok(bytes) = std::fs::read(&target)
            {
                pending.push((target, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    names
}

/// A CommonJS file a re-export names. JSON, ES modules and builtins add no names.
fn reexport_target(specifier: &str, dir: &Path, resolver: &Resolver) -> Option<PathBuf> {
    let Ok(Resolved::File(target)) = resolver.resolve(specifier, dir, Mode::Require) else {
        return None;
    };
    let format = Format::of(&target, || {
        resolve::is_module_scope(resolver.packages(), &target)
    });
    (format.ok()? == Format::CommonJs).then_some(target)
}

/// Exports and re-export specifiers of one file. `None` for a file nested past the guard
/// or one that does not parse; the file's own evaluation reports the syntax error.
fn analyze(path: &Path, source: &str) -> Option<(Vec<String>, BTreeSet<String>)> {
    if nesting::exceeds(source, nesting::LIMIT) {
        return None;
    }
    // A debug build of `deno_ast` panics on a leading BOM; Node skips it.
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let parsed = deno_ast::parse_program(deno_ast::ParseParams {
        specifier: Url::from_file_path(path).ok()?,
        text: source.into(),
        media_type: deno_ast::MediaType::Cjs,
        capture_tokens: false,
        scope_analysis: false,
        maybe_syntax: None,
    })
    .ok()?;
    let analysis = parsed.analyze_cjs();
    let mut reexports: BTreeSet<String> = analysis.reexports.into_iter().collect();
    reexports.extend(assigned_requires(source));
    Some((analysis.exports, reexports))
}

/// Specifiers in `module.exports = require('x')`, which cjs-module-lexer reads as a
/// re-export whatever follows the call.
fn assigned_requires(source: &str) -> Vec<String> {
    let mut specifiers = Vec::new();
    for pattern in ["module.exports = require(", "module.exports=require("] {
        for (start, _) in source.match_indices(pattern) {
            let rest = &source[start + pattern.len()..];
            let Some(quote) = rest.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
                continue;
            };
            if let Some(end) = rest[1..].find(quote) {
                specifiers.push(rest[1..=end].to_owned());
            }
        }
    }
    specifiers
}

fn json_string(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::tests::write;

    fn resolver() -> Resolver {
        Resolver::new(&[], |_| false)
    }

    fn names_of(root: &Path, file: &str) -> Vec<String> {
        let path = std::fs::canonicalize(root.join(file)).unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        export_names(&path, &source, &resolver())
            .into_iter()
            .collect()
    }

    #[test]
    fn exports_and_followed_reexports_are_collected() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "a.cjs",
            "exports.a = 1;\nmodule.exports = { ...require('./b.cjs') };",
        );
        write(dir.path(), "b.cjs", "exports.b = 2; exports.c = 3;");
        assert_eq!(names_of(dir.path(), "a.cjs"), ["a", "b", "c"]);
    }

    #[test]
    fn a_cjs_reexport_cycle_ends_with_the_union_of_names() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "a.cjs",
            "module.exports = require('./b.cjs');\nmodule.exports.a = 1;",
        );
        write(
            dir.path(),
            "b.cjs",
            "module.exports = require('./a.cjs');\nmodule.exports.b = 2;",
        );
        assert_eq!(names_of(dir.path(), "a.cjs"), ["a", "b"]);
    }

    #[test]
    fn an_assigned_require_is_a_reexport_whatever_follows_it() {
        assert_eq!(
            assigned_requires(
                "module.exports = require('./x').default;\nmodule.exports=require(\"y\")"
            ),
            ["./x", "y"]
        );
    }

    #[test]
    fn facade_export_names_are_sorted() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "m.cjs",
            "exports.z = 1; exports.a = 2; exports.m = 3;",
        );
        let path = std::fs::canonicalize(dir.path().join("m.cjs")).unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        let url = Url::from_file_path(&path).unwrap();
        let code = facade(&path, &url, &source, &resolver());
        let order: Vec<_> = ["\"a\"", "\"m\"", "\"z\""]
            .iter()
            .map(|name| code.find(&format!("as {name}")).unwrap())
            .collect();
        assert!(order.is_sorted(), "{code}");
    }

    #[test]
    fn a_cjs_file_nested_past_the_limit_exports_only_default() {
        let path = Path::new("/deep.cjs");
        let source = format!(
            "exports.a = {}1{};",
            "(".repeat(nesting::LIMIT + 1),
            ")".repeat(nesting::LIMIT + 1)
        );
        let url = Url::from_file_path(path).unwrap();
        let code = facade(path, &url, &source, &resolver());
        assert!(code.ends_with("export default m;\n"), "{code}");
        assert!(!code.contains("module.exports\" }"), "{code}");
    }

    /// On a thread with the JS thread's stack, where the loader runs the analysis.
    #[test]
    fn a_cjs_file_nested_under_the_limit_keeps_its_named_exports() {
        std::thread::Builder::new()
            .stack_size(crate::platform::JS_THREAD_STACK)
            .spawn(|| {
                let depth = nesting::LIMIT;
                let source = format!("exports.a = {}1{};", "(".repeat(depth), ")".repeat(depth));
                let path = Path::new("/deep.cjs");
                assert_eq!(
                    export_names(path, &source, &resolver())
                        .into_iter()
                        .collect::<Vec<_>>(),
                    ["a"]
                );
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
