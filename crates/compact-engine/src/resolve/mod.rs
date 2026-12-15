//! Node's module resolution, in Rust: builtins, `file:` URLs, `#` imports, relative and
//! absolute paths, and bare packages through `node_modules`, `exports` and `main`.
//!
//! Every resolved file is canonicalised, so one real file is one module. Resolution always
//! terminates: the only recursion is an `imports` target naming a bare package, one level
//! deep, and a symlink loop is `ERR_MODULE_NOT_FOUND`.

pub(crate) mod format;
pub(crate) mod package;

use std::path::{Component, Path, PathBuf};

use deno_core::url::Url;

use crate::error::CodedError;
use package::{Lookup, PackageCache, PackageJson, Selected};

/// Whether a request comes from `import` or from `require`: they differ in conditions,
/// extension probing and specifier syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Import,
    Require,
}

/// What a specifier names.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Resolved {
    /// A canonical file path.
    File(PathBuf),
    /// A Node builtin, by its name without `node:`.
    NodeBuiltin(String),
}

/// One runtime's resolver: its conditions and its `package.json` cache.
pub(crate) struct Resolver {
    import_conditions: Vec<String>,
    require_conditions: Vec<String>,
    is_node_builtin: fn(&str) -> bool,
    packages: PackageCache,
}

impl Resolver {
    /// `extra` conditions are added to Node's own. `is_node_builtin` decides which
    /// specifiers, bare or with `node:`, are builtins: some exist only with the prefix.
    pub(crate) fn new(extra: &[String], is_node_builtin: fn(&str) -> bool) -> Self {
        let conditions = |own: &[&str]| -> Vec<String> {
            own.iter()
                .map(|name| (*name).to_owned())
                .chain(extra.iter().cloned())
                .collect()
        };
        Self {
            // `module-sync` is offered to `import` only: `require` of an ES module is not
            // supported.
            import_conditions: conditions(&["node", "import", "module-sync"]),
            require_conditions: conditions(&["node", "require"]),
            is_node_builtin,
            packages: PackageCache::default(),
        }
    }

    pub(crate) fn packages(&self) -> &PackageCache {
        &self.packages
    }

    /// Resolves `specifier` from a referrer in `base_dir`: the directory of the importing
    /// file, or the project root for code with no file.
    ///
    /// # Errors
    /// A `CodedError` with Node's code: `ERR_MODULE_NOT_FOUND` (`MODULE_NOT_FOUND` for
    /// `require`), `ERR_UNKNOWN_BUILTIN_MODULE`, `ERR_UNSUPPORTED_DIR_IMPORT`,
    /// `ERR_UNSUPPORTED_ESM_URL_SCHEME`, `ERR_INVALID_MODULE_SPECIFIER`, or a `package.json`
    /// error.
    pub(crate) fn resolve(
        &self,
        specifier: &str,
        base_dir: &Path,
        mode: Mode,
    ) -> Result<Resolved, CodedError> {
        let resolved = self.resolve_in(specifier, base_dir, mode);
        match resolved {
            Err(error) if mode == Mode::Require && error.code() == "ERR_MODULE_NOT_FOUND" => {
                Err(error.with_code("MODULE_NOT_FOUND"))
            }
            other => other,
        }
    }

    fn resolve_in(
        &self,
        specifier: &str,
        base_dir: &Path,
        mode: Mode,
    ) -> Result<Resolved, CodedError> {
        if let Some(name) = specifier.strip_prefix("node:") {
            return if (self.is_node_builtin)(specifier) {
                Ok(Resolved::NodeBuiltin(name.to_owned()))
            } else {
                Err(CodedError::new(
                    "Error",
                    "ERR_UNKNOWN_BUILTIN_MODULE",
                    format!("No such built-in module: {specifier}"),
                ))
            };
        }
        if (self.is_node_builtin)(specifier) {
            return Ok(Resolved::NodeBuiltin(specifier.to_owned()));
        }
        if specifier.starts_with('#') {
            return self.hash_import(specifier, base_dir, mode);
        }
        if is_relative_or_absolute(specifier) {
            return self.path(specifier, base_dir, mode);
        }
        if let Ok(url) = Url::parse(specifier) {
            return match url.scheme() {
                "file" if mode == Mode::Import => {
                    let path = url.to_file_path().map_err(|()| not_found(specifier))?;
                    esm_file(&path, specifier)
                }
                scheme => Err(CodedError::new(
                    "Error",
                    "ERR_UNSUPPORTED_ESM_URL_SCHEME",
                    format!(
                        "Only URLs with a scheme in: file, node are supported by the default ESM loader. Received protocol '{scheme}:'"
                    ),
                )),
            };
        }
        self.package(specifier, base_dir, mode)
    }

    fn conditions(&self, mode: Mode) -> &[String] {
        match mode {
            Mode::Import => &self.import_conditions,
            Mode::Require => &self.require_conditions,
        }
    }

    fn path(&self, specifier: &str, base_dir: &Path, mode: Mode) -> Result<Resolved, CodedError> {
        match mode {
            Mode::Import => {
                // ES module specifiers are URLs: `%20` is a space.
                let base = Url::from_directory_path(base_dir).map_err(|()| not_found(specifier))?;
                let path = base
                    .join(specifier)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .ok_or_else(|| not_found(specifier))?;
                esm_file(&ts_fallback(path), specifier)
            }
            Mode::Require => {
                let path = normalize(&base_dir.join(specifier));
                self.require_target(&path)?
                    .map(Resolved::File)
                    .ok_or_else(|| not_found(specifier))
            }
        }
    }

    fn hash_import(
        &self,
        specifier: &str,
        base_dir: &Path,
        mode: Mode,
    ) -> Result<Resolved, CodedError> {
        if specifier == "#" || specifier.starts_with("#/") {
            return Err(invalid_specifier(
                specifier,
                "is not a valid internal imports specifier name",
            ));
        }
        let package = self.packages.scope(base_dir)?;
        let Some((package, imports)) = package
            .as_ref()
            .and_then(|package| package.imports.as_ref().map(|imports| (package, imports)))
        else {
            // Node's `require` reads a scope without `imports` as no match at all.
            return Err(match mode {
                Mode::Import => CodedError::new(
                    "TypeError",
                    "ERR_PACKAGE_IMPORT_NOT_DEFINED",
                    format!("Package import specifier \"{specifier}\" is not defined"),
                ),
                Mode::Require => not_found(specifier),
            });
        };
        let lookup = Lookup {
            package,
            conditions: self.conditions(mode),
            is_imports: true,
        };
        match lookup.imports(imports, specifier)? {
            Selected::Path(path) => match mode {
                Mode::Import => esm_file(&ts_fallback(path), specifier),
                Mode::Require => exact_file(&path, specifier),
            },
            // One level only: an `exports` target never names another package.
            Selected::Package(bare) => self.package(&bare, &package.dir, mode),
            Selected::Null | Selected::NoMatch => Err(not_found(specifier)),
        }
    }

    fn package(
        &self,
        specifier: &str,
        base_dir: &Path,
        mode: Mode,
    ) -> Result<Resolved, CodedError> {
        let (name, subpath) = split_package_name(specifier)?;
        for dir in base_dir.ancestors() {
            if dir.file_name().is_some_and(|name| name == "node_modules") {
                continue;
            }
            let package_dir = dir.join("node_modules").join(name);
            if !package_dir.is_dir() {
                continue;
            }
            let package = self.packages.at(&package_dir)?;
            return self.in_package(specifier, &package_dir, package.as_deref(), &subpath, mode);
        }
        Err(CodedError::new(
            "Error",
            "ERR_MODULE_NOT_FOUND",
            format!("Cannot find package '{name}' from {}", base_dir.display()),
        ))
    }

    fn in_package(
        &self,
        specifier: &str,
        package_dir: &Path,
        package: Option<&PackageJson>,
        subpath: &str,
        mode: Mode,
    ) -> Result<Resolved, CodedError> {
        if let Some(package) = package
            && let Some(exports) = &package.exports
        {
            let lookup = Lookup {
                package,
                conditions: self.conditions(mode),
                is_imports: false,
            };
            return match lookup.exports(exports, subpath)? {
                Selected::Path(path) => exact_file(&path, specifier),
                _ => Err(not_found(specifier)),
            };
        }
        if subpath == "." {
            let main = package.and_then(|package| package.main.as_deref());
            return legacy_main(package_dir, main)
                .map(Resolved::File)
                .ok_or_else(|| not_found(specifier));
        }
        let path = package_dir.join(subpath);
        match mode {
            Mode::Import => esm_file(&path, specifier),
            Mode::Require => self
                .require_target(&path)?
                .map(Resolved::File)
                .ok_or_else(|| not_found(specifier)),
        }
    }

    /// CommonJS `LOAD_AS_FILE`, then `LOAD_AS_DIRECTORY` (`main`, then `index`).
    fn require_target(&self, path: &Path) -> Result<Option<PathBuf>, CodedError> {
        if let Some(file) = require_file(path) {
            return Ok(Some(file));
        }
        if !path.is_dir() {
            return Ok(None);
        }
        let package = self.packages.at(path)?;
        Ok(legacy_main(
            path,
            package
                .as_deref()
                .and_then(|package| package.main.as_deref()),
        ))
    }
}

/// Node's `LEGACY_MAIN_RESOLVE`, which CommonJS `LOAD_AS_DIRECTORY` shares: `main` with each
/// extension, then `main/index`, then `index`.
fn legacy_main(dir: &Path, main: Option<&str>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(main) = main {
        let main = normalize(&dir.join(main));
        candidates.push(main.clone());
        for extension in ["js", "json", "node"] {
            candidates.push(with_suffix(&main, extension));
        }
        for extension in ["js", "json", "node"] {
            candidates.push(main.join(format!("index.{extension}")));
        }
    }
    for extension in ["js", "json", "node"] {
        candidates.push(dir.join(format!("index.{extension}")));
    }
    candidates.iter().find_map(|path| real_file(path))
}

/// CommonJS `LOAD_AS_FILE`: the path, then with `.js`, `.json` and `.node` appended.
fn require_file(path: &Path) -> Option<PathBuf> {
    std::iter::once(path.to_owned())
        .chain(["js", "json", "node"].map(|extension| with_suffix(path, extension)))
        .find_map(|candidate| real_file(&candidate))
}

/// An ES module target: the exact file, else `ERR_UNSUPPORTED_DIR_IMPORT` for a directory
/// or `ERR_MODULE_NOT_FOUND`.
fn esm_file(path: &Path, specifier: &str) -> Result<Resolved, CodedError> {
    match std::fs::canonicalize(path) {
        Ok(real) if real.is_file() => Ok(Resolved::File(real)),
        Ok(real) if real.is_dir() => Err(CodedError::new(
            "Error",
            "ERR_UNSUPPORTED_DIR_IMPORT",
            format!(
                "Directory import '{}' is not supported resolving ES modules, imported as '{specifier}'",
                real.display()
            ),
        )),
        _ => Err(not_found_path(path)),
    }
}

/// An `exports` or `require` `imports` target: the exact file only.
fn exact_file(path: &Path, specifier: &str) -> Result<Resolved, CodedError> {
    match std::fs::canonicalize(path) {
        Ok(real) if real.is_file() => Ok(Resolved::File(real)),
        Ok(_) => Err(not_found(specifier)),
        Err(_) => Err(not_found_path(path)),
    }
}

/// The vitest rule for relative and `imports` targets: `x.js` (`.mjs`, `.cjs`) that does not
/// exist names `x.ts` (`.mts`, `.cts`).
fn ts_fallback(path: PathBuf) -> PathBuf {
    if path.exists() {
        return path;
    }
    let typescript = match path.extension().and_then(|extension| extension.to_str()) {
        Some("js") => "ts",
        Some("mjs") => "mts",
        Some("cjs") => "cts",
        _ => return path,
    };
    let candidate = path.with_extension(typescript);
    if candidate.is_file() { candidate } else { path }
}

/// The canonical path of `path` when it is a file. A symlink loop is no file.
fn real_file(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path)
        .ok()
        .filter(|real| real.is_file())
}

fn with_suffix(path: &Path, extension: &str) -> PathBuf {
    let mut text = path.as_os_str().to_owned();
    text.push(".");
    text.push(extension);
    PathBuf::from(text)
}

/// Removes `.` and `..` without touching the file system, as Node's `path.resolve` does.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn is_relative_or_absolute(specifier: &str) -> bool {
    specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier.starts_with('/')
}

/// Node's package name parse: `name` or `@scope/name`, then the subpath as `.` or `./x`.
fn split_package_name(specifier: &str) -> Result<(&str, String), CodedError> {
    let name_end = if specifier.starts_with('@') {
        let scope_end = specifier
            .find('/')
            .ok_or_else(|| invalid_specifier(specifier, "is not a valid package name"))?;
        specifier[scope_end + 1..]
            .find('/')
            .map_or(specifier.len(), |end| scope_end + 1 + end)
    } else {
        specifier.find('/').unwrap_or(specifier.len())
    };
    let name = &specifier[..name_end];
    if name.is_empty() || name.starts_with('.') || name.contains(['\\', '%']) {
        return Err(invalid_specifier(specifier, "is not a valid package name"));
    }
    let rest = &specifier[name_end..];
    if rest.ends_with('/') {
        return Err(invalid_specifier(specifier, "is not a valid package name"));
    }
    Ok((name, format!(".{rest}")))
}

fn not_found(specifier: &str) -> CodedError {
    CodedError::new(
        "Error",
        "ERR_MODULE_NOT_FOUND",
        format!("Cannot find module '{specifier}'"),
    )
}

fn not_found_path(path: &Path) -> CodedError {
    CodedError::new(
        "Error",
        "ERR_MODULE_NOT_FOUND",
        format!("Cannot find module '{}'", path.display()),
    )
}

fn invalid_specifier(specifier: &str, reason: &str) -> CodedError {
    CodedError::new(
        "TypeError",
        "ERR_INVALID_MODULE_SPECIFIER",
        format!("Invalid module \"{specifier}\" {reason}"),
    )
}

/// The `package.json` scope of `file`, as `format::Format::of` asks it.
pub(crate) fn is_module_scope(packages: &PackageCache, file: &Path) -> Result<bool, CodedError> {
    let dir = file.parent().unwrap_or(file);
    Ok(packages
        .scope(dir)?
        .is_some_and(|package| package.is_module))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Writes a fixture file, creating its directories.
    #[expect(
        clippy::disallowed_methods,
        reason = "resolver tests build their file trees in a tempdir"
    )]
    pub(crate) fn write(root: &Path, relative: &str, text: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "resolver tests build their file trees in a tempdir"
    )]
    fn symlink(root: &Path, target: &str, link: &str) {
        let link = root.join(link);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    struct Tree {
        dir: tempfile::TempDir,
        resolver: Resolver,
    }

    impl Tree {
        fn new(files: &[(&str, &str)]) -> Self {
            Self::with_conditions(files, &[])
        }

        fn with_conditions(files: &[(&str, &str)], extra: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            for (path, text) in files {
                write(dir.path(), path, text);
            }
            let extra: Vec<String> = extra.iter().map(|name| (*name).to_owned()).collect();
            Self {
                dir,
                resolver: Resolver::new(&extra, |specifier| {
                    let name = specifier.strip_prefix("node:").unwrap_or(specifier);
                    ["fs", "fs/promises"].contains(&name)
                }),
            }
        }

        fn root(&self) -> PathBuf {
            std::fs::canonicalize(self.dir.path()).unwrap()
        }

        fn resolve_from(&self, from: &str, specifier: &str, mode: Mode) -> Result<String, String> {
            let root = self.root();
            self.resolver
                .resolve(specifier, &root.join(from), mode)
                .map(|resolved| match resolved {
                    Resolved::File(path) => path
                        .strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    Resolved::NodeBuiltin(name) => format!("node:{name}"),
                })
                .map_err(|error| error.code().to_owned())
        }

        fn import(&self, specifier: &str) -> Result<String, String> {
            self.resolve_from("", specifier, Mode::Import)
        }

        fn require(&self, specifier: &str) -> Result<String, String> {
            self.resolve_from("", specifier, Mode::Require)
        }
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "the expected side of a Result comparison"
    )]
    fn ok(path: &str) -> Result<String, String> {
        Ok(path.to_owned())
    }

    fn err(code: &str) -> Result<String, String> {
        Err(code.to_owned())
    }

    #[test]
    fn builtins_resolve_with_or_without_the_node_prefix() {
        let tree = Tree::new(&[]);
        assert_eq!(tree.import("fs"), ok("node:fs"));
        assert_eq!(tree.import("node:fs/promises"), ok("node:fs/promises"));
        assert_eq!(tree.import("node:nope"), err("ERR_UNKNOWN_BUILTIN_MODULE"));
        assert_eq!(tree.import("nope"), err("ERR_MODULE_NOT_FOUND"));
    }

    #[test]
    fn a_relative_import_names_an_exact_file() {
        let tree = Tree::new(&[("a.js", ""), ("dir/index.js", "")]);
        assert_eq!(tree.import("./a.js"), ok("a.js"));
        assert_eq!(tree.import("./a"), err("ERR_MODULE_NOT_FOUND"));
        assert_eq!(tree.import("./dir"), err("ERR_UNSUPPORTED_DIR_IMPORT"));
    }

    #[test]
    fn an_import_specifier_is_a_url() {
        let tree = Tree::new(&[("a b.js", "")]);
        assert_eq!(tree.import("./a%20b.js"), ok("a b.js"));
        let url = Url::from_file_path(tree.root().join("a b.js")).unwrap();
        assert_eq!(tree.import(url.as_str()), ok("a b.js"));
    }

    #[test]
    fn a_js_specifier_loads_the_ts_file_only_when_no_js_exists() {
        let tree = Tree::new(&[
            ("only.ts", ""),
            ("both.js", ""),
            ("both.ts", ""),
            ("m.mts", ""),
        ]);
        assert_eq!(tree.import("./only.js"), ok("only.ts"));
        assert_eq!(tree.import("./both.js"), ok("both.js"));
        assert_eq!(tree.import("./m.mjs"), ok("m.mts"));
    }

    #[test]
    fn require_probes_extensions_then_the_directory() {
        let tree = Tree::new(&[
            ("a.js", ""),
            ("data.json", "{}"),
            ("dir/index.js", ""),
            ("pkgdir/package.json", r#"{"main": "lib/entry"}"#),
            ("pkgdir/lib/entry.js", ""),
        ]);
        assert_eq!(tree.require("./a"), ok("a.js"));
        assert_eq!(tree.require("./data"), ok("data.json"));
        assert_eq!(tree.require("./dir"), ok("dir/index.js"));
        assert_eq!(tree.require("./pkgdir"), ok("pkgdir/lib/entry.js"));
        assert_eq!(tree.require("./missing"), err("MODULE_NOT_FOUND"));
    }

    #[test]
    fn a_require_specifier_is_a_path() {
        let tree = Tree::new(&[("a%20b.js", "")]);
        assert_eq!(tree.require("./a%20b.js"), ok("a%20b.js"));
    }

    #[test]
    fn a_nested_package_wins_over_a_hoisted_one() {
        let tree = Tree::new(&[
            ("node_modules/dep/package.json", r#"{"main": "hoisted.js"}"#),
            ("node_modules/dep/hoisted.js", ""),
            (
                "node_modules/user/node_modules/dep/package.json",
                r#"{"main": "nested.js"}"#,
            ),
            ("node_modules/user/node_modules/dep/nested.js", ""),
            ("node_modules/user/index.js", ""),
        ]);
        assert_eq!(
            tree.resolve_from("node_modules/user", "dep", Mode::Import),
            ok("node_modules/user/node_modules/dep/nested.js")
        );
        assert_eq!(tree.import("dep"), ok("node_modules/dep/hoisted.js"));
    }

    #[test]
    fn a_scoped_package_resolves_with_a_subpath() {
        let tree = Tree::new(&[
            (
                "node_modules/@scope/pkg/package.json",
                r#"{"exports": {".": "./main.js", "./sub": "./lib/sub.js"}}"#,
            ),
            ("node_modules/@scope/pkg/main.js", ""),
            ("node_modules/@scope/pkg/lib/sub.js", ""),
        ]);
        assert_eq!(
            tree.import("@scope/pkg"),
            ok("node_modules/@scope/pkg/main.js")
        );
        assert_eq!(
            tree.import("@scope/pkg/sub"),
            ok("node_modules/@scope/pkg/lib/sub.js")
        );
        assert_eq!(tree.import("@scope"), err("ERR_INVALID_MODULE_SPECIFIER"));
    }

    #[test]
    fn import_and_require_pick_their_own_condition() {
        let tree = Tree::new(&[
            (
                "node_modules/dual/package.json",
                r#"{"exports": {"require": "./r.cjs", "import": "./i.mjs"}}"#,
            ),
            ("node_modules/dual/r.cjs", ""),
            ("node_modules/dual/i.mjs", ""),
        ]);
        assert_eq!(tree.import("dual"), ok("node_modules/dual/i.mjs"));
        assert_eq!(tree.require("dual"), ok("node_modules/dual/r.cjs"));
    }

    #[test]
    fn extra_conditions_are_matched() {
        let files = [
            (
                "node_modules/cond/package.json",
                r#"{"exports": {"browser": "./b.js", "default": "./d.js"}}"#,
            ),
            ("node_modules/cond/b.js", ""),
            ("node_modules/cond/d.js", ""),
        ];
        assert_eq!(
            Tree::new(&files).import("cond"),
            ok("node_modules/cond/d.js")
        );
        assert_eq!(
            Tree::with_conditions(&files, &["browser"]).import("cond"),
            ok("node_modules/cond/b.js")
        );
    }

    #[test]
    fn an_exports_target_is_not_extension_probed() {
        let tree = Tree::new(&[
            ("node_modules/x/package.json", r#"{"exports": "./main"}"#),
            ("node_modules/x/main.js", ""),
        ]);
        assert_eq!(tree.import("x"), err("ERR_MODULE_NOT_FOUND"));
    }

    #[test]
    fn legacy_main_probes_in_node_order() {
        let tree = Tree::new(&[
            ("node_modules/a/package.json", r#"{"main": "lib/main"}"#),
            ("node_modules/a/lib/main.json", "{}"),
            ("node_modules/a/lib/main/index.js", ""),
            ("node_modules/b/package.json", r#"{"main": "lib"}"#),
            ("node_modules/b/lib/index.js", ""),
            ("node_modules/c/package.json", r#"{"main": "missing.js"}"#),
            ("node_modules/c/index.json", "{}"),
            ("node_modules/d/index.js", ""),
            ("node_modules/e/package.json", "{}"),
        ]);
        assert_eq!(tree.import("a"), ok("node_modules/a/lib/main.json"));
        assert_eq!(tree.import("b"), ok("node_modules/b/lib/index.js"));
        assert_eq!(tree.import("c"), ok("node_modules/c/index.json"));
        assert_eq!(tree.import("d"), ok("node_modules/d/index.js"));
        assert_eq!(tree.import("e"), err("ERR_MODULE_NOT_FOUND"));
    }

    #[test]
    fn a_package_subpath_without_exports_is_exact_for_import_and_probed_for_require() {
        let tree = Tree::new(&[("node_modules/p/lib/x.js", "")]);
        assert_eq!(tree.import("p/lib/x.js"), ok("node_modules/p/lib/x.js"));
        assert_eq!(tree.import("p/lib/x"), err("ERR_MODULE_NOT_FOUND"));
        assert_eq!(tree.require("p/lib/x"), ok("node_modules/p/lib/x.js"));
    }

    #[test]
    fn a_hash_import_resolves_relative_pattern_and_bare_targets() {
        let tree = Tree::new(&[
            (
                "package.json",
                r##"{"imports": {"#self": "./src/self.js", "#utils/*": "./src/utils/*.js", "#dep": "dep"}}"##,
            ),
            ("src/self.ts", ""),
            ("src/utils/u.js", ""),
            ("node_modules/dep/index.js", ""),
        ]);
        assert_eq!(
            tree.resolve_from("src", "#self", Mode::Import),
            ok("src/self.ts")
        );
        assert_eq!(tree.import("#utils/u"), ok("src/utils/u.js"));
        assert_eq!(tree.import("#dep"), ok("node_modules/dep/index.js"));
        assert_eq!(tree.import("#none"), err("ERR_PACKAGE_IMPORT_NOT_DEFINED"));
        assert_eq!(tree.import("#/x"), err("ERR_INVALID_MODULE_SPECIFIER"));
    }

    /// Node 24 gives the same code: `#b` is looked up as a package name, once.
    #[test]
    fn an_imports_target_naming_another_hash_import_is_module_not_found() {
        let tree = Tree::new(&[("package.json", r##"{"imports": {"#a": "#b", "#b": "#a"}}"##)]);
        assert_eq!(tree.import("#a"), err("ERR_MODULE_NOT_FOUND"));
    }

    #[test]
    fn a_symlinked_package_resolves_to_its_real_path() {
        let tree = Tree::new(&[("real-pkg/index.js", "")]);
        symlink(tree.dir.path(), "../real-pkg", "node_modules/link-pkg");
        assert_eq!(tree.import("link-pkg"), ok("real-pkg/index.js"));
    }

    #[test]
    fn a_symlink_loop_is_module_not_found() {
        let tree = Tree::new(&[]);
        symlink(tree.dir.path(), "loop.js", "loop.js");
        assert_eq!(tree.import("./loop.js"), err("ERR_MODULE_NOT_FOUND"));
        assert_eq!(tree.require("./loop.js"), err("MODULE_NOT_FOUND"));
    }

    #[test]
    fn a_url_scheme_other_than_file_is_unsupported() {
        let tree = Tree::new(&[]);
        for specifier in [
            "ext:core/ops",
            "data:text/javascript,1",
            "https://x.test/a.js",
        ] {
            assert_eq!(
                tree.import(specifier),
                err("ERR_UNSUPPORTED_ESM_URL_SCHEME"),
                "{specifier}"
            );
        }
    }

    #[test]
    fn an_invalid_package_json_fails_the_package_lookup() {
        let tree = Tree::new(&[("node_modules/bad/package.json", "{")]);
        assert_eq!(tree.import("bad"), err("ERR_INVALID_PACKAGE_CONFIG"));
    }

    #[test]
    fn the_module_scope_comes_from_the_nearest_package_json() {
        let tree = Tree::new(&[
            ("package.json", r#"{"type": "module"}"#),
            ("cjs/package.json", "{}"),
        ]);
        let packages = &tree.resolver.packages;
        assert!(is_module_scope(packages, &tree.root().join("a.js")).unwrap());
        assert!(!is_module_scope(packages, &tree.root().join("cjs/a.js")).unwrap());
    }
}
