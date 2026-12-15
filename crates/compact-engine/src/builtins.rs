//! Node's builtin modules: which names exist, and the ES module facade served for each
//! under `node:<name>`.
//!
//! `js/node_builtins.json` maps every Node 24 builtin to its export names, read from Node
//! itself. A facade exports every one of them: the engine's shim where `09_node.js` has
//! one, an inert stand-in otherwise. Names listed with their `node:` prefix (`node:test`,
//! `node:sqlite`, ...) are builtins only with the prefix; bare, they are packages.
//!
//! Regenerate the table with Node 24 from a script file, with no Node flags: `-e` and
//! the warning flags each add an export name to `node:process`. Save this as
//! `builtins.mjs` outside the repo:
//!
//! ```js
//! import { builtinModules } from 'node:module';
//! const table = {};
//! for (const name of [...builtinModules].sort()) {
//!   const namespace = await import(name.startsWith('node:') ? name : `node:${name}`);
//!   table[name] = Object.keys(namespace).filter((key) => key !== 'default').sort();
//! }
//! console.log(JSON.stringify(table, null, 2));
//! ```
//!
//! then, from the repo root:
//!
//! ```sh
//! node builtins.mjs > crates/compact-engine/src/js/node_builtins.json
//! npx @biomejs/biome format --write crates/compact-engine/src/js/node_builtins.json
//! ```

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::OnceLock;

const TABLE: &str = include_str!("js/node_builtins.json");

fn table() -> &'static BTreeMap<String, Vec<String>> {
    static PARSED: OnceLock<BTreeMap<String, Vec<String>>> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_json::from_str(TABLE).expect("the embedded builtin table is valid JSON")
    })
}

/// Whether `specifier`, as written in an import, names a Node builtin.
pub(crate) fn is_builtin(specifier: &str) -> bool {
    match specifier.strip_prefix("node:") {
        Some(name) => table().contains_key(name) || table().contains_key(specifier),
        None => table().contains_key(specifier),
    }
}

/// Node's export names of builtin `name` (without `node:`).
pub(crate) fn export_names(name: &str) -> Option<&'static [String]> {
    let table = table();
    table
        .get(name)
        .or_else(|| table.get(&format!("node:{name}")))
        .map(Vec::as_slice)
}

/// The facade source for `node:<name>`, or `None` for an unknown name.
pub(crate) fn facade(name: &str) -> Option<String> {
    let exports = export_names(name)?;
    let name_literal = json_string(name);
    let exports_literal = serde_json::Value::from(exports.to_vec()).to_string();
    let mut code = format!(
        "const internal = globalThis[Symbol.for('compact-engine.internal')];\nconst m = internal.builtin({name_literal}, {exports_literal});\nexport default m;\n"
    );
    for (index, export) in exports.iter().enumerate() {
        let export = json_string(export);
        let _ = writeln!(
            code,
            "const e{index} = internal.builtinExport({name_literal}, {export});\nexport {{ e{index} as {export} }};"
        );
    }
    Some(code)
}

fn json_string(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_table_parses_and_lists_the_shimmed_modules() {
        for name in ["fs", "path", "url", "crypto", "os", "util", "buffer", "tty"] {
            assert!(
                export_names(name).is_some_and(|names| !names.is_empty()),
                "{name}"
            );
        }
    }

    #[test]
    fn prefix_only_builtins_need_the_prefix() {
        assert!(is_builtin("node:test"));
        assert!(!is_builtin("test"));
        assert!(is_builtin("fs"));
        assert!(is_builtin("node:fs/promises"));
        assert!(!is_builtin("node:nope"));
        assert!(!is_builtin("nope"));
    }

    #[test]
    fn a_facade_exports_every_node_export_name() {
        let code = facade("tty").unwrap();
        for name in ["ReadStream", "WriteStream", "isatty"] {
            assert!(code.contains(&format!("as \"{name}\"")), "{code}");
        }
        assert!(facade("nope").is_none());
    }
}
