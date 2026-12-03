//! The gate for external source maps: a map file a module names in its
//! `sourceMappingURL` comment, such as the compiler's `index.js.map`.
//!
//! A map is served only when it is enabled, the module that names it is outside
//! `node_modules`, and every source the map names is an existing file. Otherwise
//! `deno_core` would rewrite a frame's line and column but keep the generated file's
//! name, a position in no file.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Component, Path};

use deno_core::sourcemap::SourceMap;
use deno_core::url::Url;

/// The external maps the loader may serve, each with the module that named it.
pub(crate) struct ExternalMaps {
    enabled: bool,
    /// Map URL to the URL of the module whose comment named it.
    named_by: RefCell<HashMap<String, Url>>,
}

impl ExternalMaps {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            named_by: RefCell::default(),
        }
    }

    /// Records the map that `source`, the text of the module at `module`, names. A module
    /// under `node_modules` is never recorded, so its map is never served.
    pub(crate) fn note(&self, module: &Url, source: &str) {
        if !self.enabled {
            return;
        }
        let Ok(path) = module.to_file_path() else {
            return;
        };
        if under_node_modules(&path) {
            return;
        }
        let Some(reference) = source_mapping_url(source) else {
            return;
        };
        if let Ok(map) = module.join(reference) {
            self.named_by
                .borrow_mut()
                .insert(map.into(), module.clone());
        }
    }

    /// The map at `map_url` when a recorded module named it and every source it names is
    /// an existing file. Never panics: it runs while `deno_core` builds a JS error.
    pub(crate) fn load(&self, map_url: &str) -> Option<Vec<u8>> {
        let module = self.named_by.borrow().get(map_url)?.clone();
        let path = Url::parse(map_url).ok()?.to_file_path().ok()?;
        crate::files::regular_file_len(&path).ok()?;
        let bytes = std::fs::read(path).ok()?;
        let map = SourceMap::from_slice(&bytes).ok()?;
        let count = map.get_source_count();
        let every_source_exists = count > 0
            && (0..count).all(|index| {
                map.get_source(index)
                    .and_then(|source| source_url(&module, source))
                    .is_some_and(|url| is_file(&url))
            });
        every_source_exists.then_some(bytes)
    }
}

/// The file a mapped frame names, as `deno_core` derives it: a source (with `sourceRoot`
/// already prefixed by the `sourcemap` crate) that parses as a URL is used as is, any
/// other is joined to the module's URL.
fn source_url(module: &Url, source: &str) -> Option<Url> {
    Url::parse(source).or_else(|_| module.join(source)).ok()
}

/// Whether `url` is a `file:` URL naming an existing file.
pub(crate) fn is_file(url: &Url) -> bool {
    url.scheme() == "file" && url.to_file_path().is_ok_and(|path| path.is_file())
}

fn under_node_modules(path: &Path) -> bool {
    path.components()
        .any(|component| component == Component::Normal("node_modules".as_ref()))
}

/// The value of the last `//# sourceMappingURL=` (or `//@`) line comment, as V8 reads it.
/// A comment V8 would not read only leaves a map unserved.
fn source_mapping_url(source: &str) -> Option<&str> {
    source.lines().rev().find_map(|line| {
        let comment = line.trim().strip_prefix("//")?;
        let value = comment
            .strip_prefix("# sourceMappingURL=")
            .or_else(|| comment.strip_prefix("@ sourceMappingURL="))?;
        value.split_whitespace().next()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_source_mapping_comment_wins() {
        let source = "x();\n//# sourceMappingURL=old.map\ny();\n  //# sourceMappingURL=new.map \n";
        assert_eq!(source_mapping_url(source), Some("new.map"));
        assert_eq!(
            source_mapping_url("//@ sourceMappingURL=a.map"),
            Some("a.map")
        );
        assert_eq!(source_mapping_url("const s = 1;"), None);
    }

    #[test]
    fn a_module_under_node_modules_is_never_recorded() {
        let maps = ExternalMaps::new(true);
        let source = "//# sourceMappingURL=gen.js.map";
        maps.note(
            &Url::parse("file:///p/node_modules/x/gen.js").unwrap(),
            source,
        );
        maps.note(&Url::parse("file:///p/src/gen.js").unwrap(), source);
        let named_by = maps.named_by.borrow();
        assert_eq!(named_by.len(), 1);
        assert!(named_by.contains_key("file:///p/src/gen.js.map"));
    }

    #[test]
    fn nothing_is_recorded_while_disabled() {
        let maps = ExternalMaps::new(false);
        maps.note(
            &Url::parse("file:///p/gen.js").unwrap(),
            "//# sourceMappingURL=gen.js.map",
        );
        assert!(maps.named_by.borrow().is_empty());
    }

    #[test]
    fn a_source_url_follows_deno_core() {
        let module = Url::parse("file:///p/pin/contract/index.js").unwrap();
        assert_eq!(
            source_url(&module, "../../Counter.compact")
                .unwrap()
                .as_str(),
            "file:///p/Counter.compact"
        );
        assert_eq!(
            source_url(&module, "webpack://x/a.ts").unwrap().scheme(),
            "webpack"
        );
    }
}
