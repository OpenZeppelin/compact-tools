//! `package.json`: the fields resolution reads, a per-runtime cache, and Node's `exports`
//! and `imports` target selection.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::error::CodedError;

/// An `exports` or `imports` target. Conditions keep their file order: the first key in
/// the active condition set wins.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub(crate) enum Target {
    Path(String),
    Null,
    Array(Vec<Target>),
    Conditions(IndexMap<String, Target>),
    /// Numbers and booleans: an invalid target, reported only if resolution reaches it.
    Invalid(serde_json::Value),
}

/// The `package.json` fields resolution reads. Others are ignored, as are fields of the
/// wrong JSON type.
#[derive(Debug, Default)]
pub(crate) struct PackageJson {
    /// The directory holding the file.
    pub dir: PathBuf,
    pub main: Option<String>,
    /// `"type": "module"`.
    pub is_module: bool,
    pub exports: Option<Target>,
    pub imports: Option<IndexMap<String, Target>>,
}

#[derive(Deserialize)]
struct RawPackageJson {
    #[serde(default)]
    main: serde_json::Value,
    #[serde(default, rename = "type")]
    kind: serde_json::Value,
    #[serde(default)]
    exports: Option<Target>,
    #[serde(default)]
    imports: Option<Target>,
}

impl PackageJson {
    /// # Errors
    /// The parse failure's text.
    pub(crate) fn parse(dir: PathBuf, text: &str) -> Result<Self, String> {
        let raw: RawPackageJson = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            dir,
            main: raw.main.as_str().map(str::to_owned),
            is_module: raw.kind.as_str() == Some("module"),
            exports: raw.exports,
            imports: match raw.imports {
                Some(Target::Conditions(map)) => Some(map),
                _ => None,
            },
        })
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.dir.join("package.json")
    }
}

#[derive(Clone)]
enum Entry {
    Missing,
    Invalid(String),
    Package(Rc<PackageJson>),
}

/// Parsed `package.json` files by directory, for one runtime. Never shared between
/// runtimes, so each keeps its own view.
#[derive(Default)]
pub(crate) struct PackageCache {
    entries: RefCell<HashMap<PathBuf, Entry>>,
}

impl PackageCache {
    /// The `package.json` in `dir`, if there is one.
    ///
    /// # Errors
    /// `ERR_INVALID_PACKAGE_CONFIG` when it does not parse.
    pub(crate) fn at(&self, dir: &Path) -> Result<Option<Rc<PackageJson>>, CodedError> {
        let cached = self.entries.borrow().get(dir).cloned();
        let entry = cached.unwrap_or_else(|| {
            let entry = read(dir);
            self.entries
                .borrow_mut()
                .insert(dir.to_owned(), entry.clone());
            entry
        });
        match entry {
            Entry::Missing => Ok(None),
            Entry::Package(package) => Ok(Some(package)),
            Entry::Invalid(reason) => Err(CodedError::new(
                "Error",
                "ERR_INVALID_PACKAGE_CONFIG",
                format!(
                    "Invalid package config {}: {reason}",
                    dir.join("package.json").display()
                ),
            )),
        }
    }

    /// The nearest `package.json` at or above `dir`: Node's package scope.
    ///
    /// # Errors
    /// `ERR_INVALID_PACKAGE_CONFIG` when the nearest one does not parse.
    pub(crate) fn scope(&self, dir: &Path) -> Result<Option<Rc<PackageJson>>, CodedError> {
        for dir in dir.ancestors() {
            if let Some(package) = self.at(dir)? {
                return Ok(Some(package));
            }
        }
        Ok(None)
    }
}

fn read(dir: &Path) -> Entry {
    let path = dir.join("package.json");
    if !path.is_file() {
        return Entry::Missing;
    }
    match crate::files::read_regular(&path) {
        Ok(bytes) => match PackageJson::parse(dir.to_owned(), &String::from_utf8_lossy(&bytes)) {
            Ok(package) => Entry::Package(Rc::new(package)),
            Err(reason) => Entry::Invalid(reason),
        },
        Err(error) => Entry::Invalid(error.to_string()),
    }
}

/// Where a target led.
#[derive(Debug, PartialEq)]
pub(crate) enum Selected {
    /// A file path inside the package.
    Path(PathBuf),
    /// A bare package specifier (`imports` only), to resolve from the package directory.
    Package(String),
    /// An explicit `null`: the subpath is not exported.
    Null,
    /// No condition matched.
    NoMatch,
}

/// One `exports` or `imports` lookup.
pub(crate) struct Lookup<'a> {
    pub package: &'a PackageJson,
    pub conditions: &'a [String],
    pub is_imports: bool,
}

impl Lookup<'_> {
    /// Node's `PACKAGE_EXPORTS_RESOLVE`: `subpath` is `.` or starts with `./`.
    ///
    /// # Errors
    /// `ERR_PACKAGE_PATH_NOT_EXPORTED`, `ERR_INVALID_PACKAGE_TARGET`,
    /// `ERR_INVALID_MODULE_SPECIFIER` or `ERR_INVALID_PACKAGE_CONFIG`.
    pub(crate) fn exports(&self, exports: &Target, subpath: &str) -> Result<Selected, CodedError> {
        let dotted = match exports {
            Target::Conditions(map) => {
                let dots = map.keys().filter(|key| key.starts_with('.')).count();
                if dots != 0 && dots != map.len() {
                    return Err(CodedError::new(
                        "Error",
                        "ERR_INVALID_PACKAGE_CONFIG",
                        format!(
                            "Invalid package config {}: \"exports\" cannot contain some keys starting with '.' and some not",
                            self.package.path().display()
                        ),
                    ));
                }
                (dots != 0).then_some(map)
            }
            _ => None,
        };
        let selected = match dotted {
            // A conditions object with no `.` key is the `.` target.
            None if subpath == "." => self.target(exports, None)?,
            None => Selected::NoMatch,
            Some(map) => self.map(map, subpath)?,
        };
        match selected {
            Selected::Null | Selected::NoMatch => Err(self.not_exported(subpath)),
            found => Ok(found),
        }
    }

    /// Node's `PACKAGE_IMPORTS_RESOLVE` for a `#` specifier.
    ///
    /// # Errors
    /// `ERR_PACKAGE_IMPORT_NOT_DEFINED`, `ERR_INVALID_PACKAGE_TARGET` or
    /// `ERR_INVALID_MODULE_SPECIFIER`.
    pub(crate) fn imports(
        &self,
        imports: &IndexMap<String, Target>,
        specifier: &str,
    ) -> Result<Selected, CodedError> {
        match self.map(imports, specifier)? {
            Selected::Null | Selected::NoMatch => Err(CodedError::new(
                "TypeError",
                "ERR_PACKAGE_IMPORT_NOT_DEFINED",
                format!(
                    "Package import specifier \"{specifier}\" is not defined in package {}",
                    self.package.path().display()
                ),
            )),
            found => Ok(found),
        }
    }

    /// Node's `PACKAGE_IMPORTS_EXPORTS_RESOLVE`.
    fn map(&self, map: &IndexMap<String, Target>, key: &str) -> Result<Selected, CodedError> {
        if !key.contains('*')
            && let Some(target) = map.get(key)
        {
            return self.target(target, None);
        }
        let mut patterns: Vec<&String> = map
            .keys()
            .filter(|pattern| pattern.matches('*').count() == 1)
            .collect();
        patterns.sort_by(|a, b| pattern_key_compare(a, b));
        for pattern in patterns {
            let Some((base, trailer)) = pattern.split_once('*') else {
                continue;
            };
            if key.starts_with(base)
                && key != base
                && (trailer.is_empty() || (key.ends_with(trailer) && key.len() >= pattern.len()))
                && let Some(target) = map.get(pattern)
            {
                let matched = &key[base.len()..key.len() - trailer.len()];
                return self.target(target, Some(matched));
            }
        }
        Ok(Selected::NoMatch)
    }

    /// Node's `PACKAGE_TARGET_RESOLVE`.
    fn target(&self, target: &Target, matched: Option<&str>) -> Result<Selected, CodedError> {
        match target {
            Target::Path(path) => self.path_target(path, matched),
            Target::Null => Ok(Selected::Null),
            Target::Conditions(map) => {
                for (condition, value) in map {
                    if condition == "default" || self.conditions.contains(condition) {
                        match self.target(value, matched)? {
                            Selected::NoMatch => {}
                            found => return Ok(found),
                        }
                    }
                }
                Ok(Selected::NoMatch)
            }
            Target::Array(items) => {
                let mut last = Ok(Selected::Null);
                for item in items {
                    last = self.target(item, matched);
                    match &last {
                        Err(error) if error.code() == INVALID_TARGET => {}
                        Ok(Selected::NoMatch | Selected::Null) => {}
                        _ => return last,
                    }
                }
                last
            }
            Target::Invalid(value) => Err(self.invalid_target(&value.to_string())),
        }
    }

    fn path_target(&self, target: &str, matched: Option<&str>) -> Result<Selected, CodedError> {
        let Some(rest) = target.strip_prefix("./") else {
            let is_package = self.is_imports
                && !target.starts_with("../")
                && !target.starts_with('/')
                && deno_core::url::Url::parse(target).is_err();
            if !is_package {
                return Err(self.invalid_target(target));
            }
            return Ok(Selected::Package(match matched {
                Some(matched) => target.replace('*', matched),
                None => target.to_owned(),
            }));
        };
        if has_invalid_segment(rest) {
            return Err(self.invalid_target(target));
        }
        let rest = match matched {
            Some(matched) if has_invalid_segment(matched) => {
                return Err(CodedError::new(
                    "TypeError",
                    "ERR_INVALID_MODULE_SPECIFIER",
                    format!(
                        "Invalid module \"{}\" request is not a valid match in pattern \"{target}\" for the \"{}\" resolution of {}",
                        target.replace('*', matched),
                        if self.is_imports {
                            "imports"
                        } else {
                            "exports"
                        },
                        self.package.path().display()
                    ),
                ));
            }
            Some(matched) => rest.replace('*', matched),
            None => rest.to_owned(),
        };
        Ok(Selected::Path(self.package.dir.join(rest)))
    }

    fn invalid_target(&self, target: &str) -> CodedError {
        CodedError::new(
            "Error",
            INVALID_TARGET,
            format!(
                "Invalid \"{}\" target \"{target}\" defined in the package config {}",
                if self.is_imports {
                    "imports"
                } else {
                    "exports"
                },
                self.package.path().display()
            ),
        )
    }

    fn not_exported(&self, subpath: &str) -> CodedError {
        let message = if subpath == "." {
            format!(
                "No \"exports\" main defined in {}",
                self.package.path().display()
            )
        } else {
            format!(
                "Package subpath '{subpath}' is not defined by \"exports\" in {}",
                self.package.path().display()
            )
        };
        CodedError::new("Error", "ERR_PACKAGE_PATH_NOT_EXPORTED", message)
    }
}

const INVALID_TARGET: &str = "ERR_INVALID_PACKAGE_TARGET";

/// A segment that would leave the package or reach another one: empty, `.`, `..` or
/// `node_modules`, in any case and percent-encoded.
fn has_invalid_segment(path: &str) -> bool {
    path.split(['/', '\\']).any(|segment| {
        let decoded = segment
            .to_ascii_lowercase()
            .replace("%2e", ".")
            .replace("%2f", "/")
            .replace("%5c", "\\");
        decoded.is_empty() || decoded == "." || decoded == ".." || decoded == "node_modules"
    })
}

/// Node's `PATTERN_KEY_COMPARE`: the longer prefix before `*` first, then the longer key.
pub(crate) fn pattern_key_compare(a: &str, b: &str) -> Ordering {
    let base = |key: &str| key.find('*').map(|index| index + 1);
    match (base(a), base(b)) {
        (Some(a_base), Some(b_base)) if a_base != b_base => b_base.cmp(&a_base),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        _ => b.len().cmp(&a.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(exports: &str) -> PackageJson {
        PackageJson::parse(
            PathBuf::from("/p"),
            &format!(r#"{{"exports": {exports}, "imports": {exports}}}"#),
        )
        .unwrap()
    }

    fn conditions(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn export(exports: &str, subpath: &str, active: &[&str]) -> Result<Selected, String> {
        let package = package(exports);
        let conditions = conditions(active);
        let lookup = Lookup {
            package: &package,
            conditions: &conditions,
            is_imports: false,
        };
        lookup
            .exports(package.exports.as_ref().unwrap(), subpath)
            .map_err(|error| error.code().to_owned())
    }

    fn import(imports: &str, specifier: &str) -> Result<Selected, String> {
        let package = package(imports);
        let conditions = conditions(&["node", "import"]);
        let lookup = Lookup {
            package: &package,
            conditions: &conditions,
            is_imports: true,
        };
        lookup
            .imports(package.imports.as_ref().unwrap(), specifier)
            .map_err(|error| error.code().to_owned())
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the expected side of a Result comparison"
    )]
    fn path(relative: &str) -> Result<Selected, String> {
        Ok(Selected::Path(Path::new("/p").join(relative)))
    }

    #[test]
    fn a_string_export_is_the_root_target() {
        assert_eq!(export(r#""./main.js""#, ".", &[]), path("main.js"));
    }

    #[test]
    fn a_conditions_object_picks_the_first_matching_key_in_file_order() {
        let default_first = r#"{"default": "./d.js", "import": "./i.js"}"#;
        assert_eq!(export(default_first, ".", &["import"]), path("d.js"));
        let import_first = r#"{"import": "./i.js", "default": "./d.js"}"#;
        assert_eq!(export(import_first, ".", &["import"]), path("i.js"));
        assert_eq!(export(import_first, ".", &["require"]), path("d.js"));
    }

    #[test]
    fn a_conditions_object_without_dot_keys_is_the_root_target() {
        let exports = r#"{"node": {"import": "./n.mjs"}, "browser": "./b.js"}"#;
        assert_eq!(export(exports, ".", &["node", "import"]), path("n.mjs"));
    }

    #[test]
    fn nested_conditions_fall_through_to_the_next_key() {
        let exports = r#"{".": {"node": {"require": "./r.cjs"}, "default": "./d.js"}}"#;
        assert_eq!(export(exports, ".", &["node", "import"]), path("d.js"));
    }

    #[test]
    fn an_array_target_falls_back_past_an_invalid_entry() {
        let exports = r#"{".": ["../outside.js", "./inside.js"]}"#;
        assert_eq!(export(exports, ".", &[]), path("inside.js"));
    }

    #[test]
    fn an_array_target_moves_past_a_null_entry() {
        assert_eq!(export(r#"{".": [null, "./x.js"]}"#, ".", &[]), path("x.js"));
        assert_eq!(
            export(r#"{".": [null, null]}"#, ".", &[]),
            Err("ERR_PACKAGE_PATH_NOT_EXPORTED".to_owned())
        );
    }

    #[test]
    fn a_subpath_map_resolves_exact_keys_and_patterns() {
        let exports = r#"{".": "./main.js", "./feature": "./f.js", "./lib/*": "./dist/*.js"}"#;
        assert_eq!(export(exports, "./feature", &[]), path("f.js"));
        assert_eq!(export(exports, "./lib/a/b", &[]), path("dist/a/b.js"));
        assert_eq!(
            export(exports, "./missing", &[]),
            Err("ERR_PACKAGE_PATH_NOT_EXPORTED".to_owned())
        );
    }

    #[test]
    fn the_longer_pattern_key_wins_on_an_equal_prefix() {
        let exports = r#"{"./p/*": "./one/*", "./p/*.js": "./two/*.js"}"#;
        assert_eq!(export(exports, "./p/x.js", &[]), path("two/x.js"));
        let exports = r#"{"./p/*.js": "./two/*.js", "./p/*": "./one/*"}"#;
        assert_eq!(export(exports, "./p/x.js", &[]), path("two/x.js"));
    }

    #[test]
    fn the_longer_prefix_before_the_star_wins() {
        let exports = r#"{"./*": "./any/*", "./sub/*": "./sub-dir/*"}"#;
        assert_eq!(export(exports, "./sub/x.js", &[]), path("sub-dir/x.js"));
    }

    #[test]
    fn a_null_target_is_not_exported() {
        let exports = r#"{"./*": "./*", "./private/*": null}"#;
        assert_eq!(
            export(exports, "./private/x.js", &[]),
            Err("ERR_PACKAGE_PATH_NOT_EXPORTED".to_owned())
        );
    }

    #[test]
    fn an_exports_target_leaving_its_package_is_invalid() {
        for target in [
            r#""../x.js""#,
            r#""./a/../../x.js""#,
            r#""./node_modules/x/y.js""#,
            r#""./a/%2E%2E/x.js""#,
            r#""x.js""#,
            r#""/abs.js""#,
            "1",
        ] {
            assert_eq!(
                export(&format!(r#"{{".": {target}}}"#), ".", &[]),
                Err("ERR_INVALID_PACKAGE_TARGET".to_owned()),
                "{target}"
            );
        }
    }

    #[test]
    fn a_pattern_match_climbing_out_is_an_invalid_specifier() {
        let exports = r#"{"./*": "./lib/*"}"#;
        assert_eq!(
            export(exports, "./../secret.js", &[]),
            Err("ERR_INVALID_MODULE_SPECIFIER".to_owned())
        );
        assert_eq!(
            export(exports, "./a/node_modules/b.js", &[]),
            Err("ERR_INVALID_MODULE_SPECIFIER".to_owned())
        );
    }

    #[test]
    fn mixed_dot_and_condition_keys_are_an_invalid_config() {
        assert_eq!(
            export(r#"{".": "./a.js", "import": "./b.js"}"#, ".", &[]),
            Err("ERR_INVALID_PACKAGE_CONFIG".to_owned())
        );
    }

    #[test]
    fn imports_resolve_relative_bare_and_pattern_targets() {
        let imports = r##"{"#self": "./self.js", "#dep": "dep/sub", "#lib/*": {"import": "./lib/*.js"}, "#dep/*": "dep/*"}"##;
        assert_eq!(import(imports, "#self"), path("self.js"));
        assert_eq!(
            import(imports, "#dep"),
            Ok(Selected::Package("dep/sub".to_owned()))
        );
        assert_eq!(import(imports, "#lib/a"), path("lib/a.js"));
        assert_eq!(
            import(imports, "#dep/x"),
            Ok(Selected::Package("dep/x".to_owned()))
        );
        assert_eq!(
            import(imports, "#nothing"),
            Err("ERR_PACKAGE_IMPORT_NOT_DEFINED".to_owned())
        );
    }

    #[test]
    fn an_imports_target_climbing_out_is_invalid() {
        assert_eq!(
            import(r##"{"#up": "../up.js"}"##, "#up"),
            Err("ERR_INVALID_PACKAGE_TARGET".to_owned())
        );
    }

    #[test]
    fn invalid_json_is_an_invalid_package_config() {
        let dir = tempfile::tempdir().unwrap();
        crate::resolve::tests::write(dir.path(), "package.json", "{ not json");
        let error = PackageCache::default().at(dir.path()).unwrap_err();
        assert_eq!(error.code(), "ERR_INVALID_PACKAGE_CONFIG");
    }

    #[test]
    fn exports_nested_past_the_parser_depth_limit_are_an_invalid_package_config() {
        let dir = tempfile::tempdir().unwrap();
        let depth = 1_000;
        let exports = format!(
            "{}\"./x.js\"{}",
            "{\"node\": ".repeat(depth),
            "}".repeat(depth)
        );
        crate::resolve::tests::write(
            dir.path(),
            "package.json",
            &format!("{{\"exports\": {exports}}}"),
        );
        let error = PackageCache::default().at(dir.path()).unwrap_err();
        assert_eq!(error.code(), "ERR_INVALID_PACKAGE_CONFIG");
    }

    #[test]
    fn fields_of_the_wrong_type_are_ignored() {
        let package =
            PackageJson::parse(PathBuf::from("/p"), r#"{"main": 1, "type": ["module"]}"#).unwrap();
        assert_eq!(package.main, None);
        assert!(!package.is_module);
    }
}
