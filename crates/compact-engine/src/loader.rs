//! The `deno_core` module loader: scheme dispatch, the consumer's built-in modules and
//! hook, and source loading by format.
//!
//! Every URL the loader hands back has scheme `file:`, `node:`, `engine:` or `engine-main:`,
//! including one a [`ModuleHook`] returned: the check runs last.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use deno_core::url::Url;
use deno_core::{
    ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader, ModuleSource,
    ModuleSourceCode, ModuleSpecifier, ModuleType, RequestedModuleType, ResolutionKind, v8,
};
use deno_error::JsErrorBox;
use serde::Serialize;

use crate::builder::{ImportKind, ModuleHook, Request, Substitution};
use crate::builtins;
use crate::cjs;
use crate::error::CodedError;
use crate::files;
use crate::resolve::format::Format;
use crate::resolve::{self, Mode, Resolved, Resolver};
use crate::source_map::{self, ExternalMaps};
use crate::typescript;

/// Schemes a loaded module may have.
const ALLOWED_SCHEMES: [&str; 4] = ["file", "node", "engine", "engine-main"];

/// The scheme of a consumer built-in module.
const BUILTIN_SCHEME: &str = "engine";

/// The scheme of source text run by `Runtime::run_main_code`.
pub(crate) const MAIN_CODE_SCHEME: &str = "engine-main";

pub(crate) struct Loader {
    project_root: PathBuf,
    resolver: Resolver,
    /// Consumer built-in module sources by their `engine:` URL.
    builtins: HashMap<Url, Cow<'static, str>>,
    hook: Option<Box<dyn ModuleHook>>,
    /// Source maps of TypeScript files the Transform pass made, by module URL.
    source_maps: RefCell<HashMap<String, Vec<u8>>>,
    external_maps: ExternalMaps,
}

impl Loader {
    pub(crate) fn new(
        project_root: PathBuf,
        conditions: &[String],
        builtins: Vec<(String, Cow<'static, str>)>,
        hook: Option<Box<dyn ModuleHook>>,
        external_source_maps: bool,
    ) -> Self {
        let builtins = builtins
            .into_iter()
            .filter_map(|(specifier, source)| Some((builtin_url(&specifier)?, source)))
            .collect();
        Self {
            project_root,
            resolver: Resolver::new(conditions, builtins::is_builtin),
            builtins,
            hook,
            source_maps: RefCell::default(),
            external_maps: ExternalMaps::new(external_source_maps),
        }
    }

    pub(crate) fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Resolves `specifier` from the project root with Node rules, as `Runtime::import`
    /// does. No hook runs: this is not a JS import.
    pub(crate) fn resolve_from_root(&self, specifier: &str) -> Result<Url, CodedError> {
        if let Some(url) = builtin_url(specifier).filter(|url| self.builtins.contains_key(url)) {
            return Ok(url);
        }
        let resolved = self
            .resolver
            .resolve(specifier, &self.project_root, Mode::Import)?;
        allowed(resolved_url(resolved)?)
    }

    /// One import, dynamic import or `require`, hook included.
    pub(crate) fn resolve_request(
        &self,
        specifier: &str,
        referrer: &Url,
        kind: ImportKind,
    ) -> Result<Url, CodedError> {
        let resolved = self.resolve_node(specifier, referrer, kind);
        let Some(hook) = &self.hook else {
            return allowed(resolved?);
        };
        let request = Request {
            specifier,
            referrer,
            resolved: resolved.as_ref().ok(),
            kind,
        };
        let substitution = catch_unwind(AssertUnwindSafe(|| hook.substitute(&request)))
            .map_err(|payload| CodedError::callback_panic("module hook", payload.as_ref()))?;
        let url = match substitution {
            None => resolved?,
            Some(Substitution::Builtin(name)) => builtin_url(&name)
                .filter(|url| self.builtins.contains_key(url))
                .ok_or_else(|| {
                    CodedError::new(
                        "Error",
                        "ERR_MODULE_NOT_FOUND",
                        format!("Cannot find built-in module '{name}'"),
                    )
                })?,
            Some(Substitution::Url(url)) if url.scheme() == "file" => real_file_url(&url)?,
            Some(Substitution::Url(url)) => url,
        };
        allowed(url)
    }

    /// Engine resolution: consumer built-ins by exact specifier, then Node rules.
    fn resolve_node(
        &self,
        specifier: &str,
        referrer: &Url,
        kind: ImportKind,
    ) -> Result<Url, CodedError> {
        if let Some(url) = builtin_url(specifier).filter(|url| self.builtins.contains_key(url)) {
            return Ok(url);
        }
        if let Ok(url) = Url::parse(specifier)
            && matches!(url.scheme(), BUILTIN_SCHEME | MAIN_CODE_SCHEME)
        {
            return if url.scheme() == MAIN_CODE_SCHEME || self.builtins.contains_key(&url) {
                Ok(url)
            } else {
                Err(not_found(specifier))
            };
        }
        let base_dir = match referrer.scheme() {
            "file" => referrer
                .to_file_path()
                .ok()
                .and_then(|path| path.parent().map(Path::to_path_buf))
                .ok_or_else(|| not_found(specifier))?,
            BUILTIN_SCHEME if is_relative(specifier) => {
                return self.relative_builtin(specifier, referrer);
            }
            // `engine-main:` code resolves relative specifiers against the project root;
            // built-ins and facades resolve bare ones from it.
            _ => self.project_root.clone(),
        };
        let mode = match kind {
            ImportKind::Static | ImportKind::Dynamic => Mode::Import,
            ImportKind::Require => Mode::Require,
        };
        resolved_url(self.resolver.resolve(specifier, &base_dir, mode)?)
    }

    /// A relative import from a built-in names the registered built-in at the joined
    /// path, never a file. A `.js` path names the `.ts` built-in when no `.js` one exists.
    fn relative_builtin(&self, specifier: &str, referrer: &Url) -> Result<Url, CodedError> {
        let unsupported = |reason: &str| {
            CodedError::new(
                "TypeError",
                "ERR_UNSUPPORTED_RESOLVE_REQUEST",
                format!(
                    "Failed to resolve module specifier \"{specifier}\" from \"{referrer}\": {reason}"
                ),
            )
        };
        let joined = join_builtin(referrer.path(), specifier).map_err(unsupported)?;
        let ts = joined.strip_suffix(".js").map(|stem| format!("{stem}.ts"));
        std::iter::once(joined.as_str())
            .chain(ts.as_deref())
            .filter_map(builtin_url)
            .find(|url| self.builtins.contains_key(url))
            .ok_or_else(|| unsupported(&format!("no built-in module \"{joined}\" is registered")))
    }

    /// A module's URL, or a script's name. A script named by an absolute path is that
    /// file; any other script name is taken as a file in the project root.
    fn referrer_url(&self, referrer: &str) -> Result<Url, CodedError> {
        if let Ok(url) = Url::parse(referrer) {
            return Ok(url);
        }
        Url::from_file_path(self.project_root.join(referrer)).map_err(|()| {
            CodedError::new(
                "TypeError",
                "ERR_INVALID_URL",
                format!("Invalid referrer: {referrer}"),
            )
        })
    }

    fn load_url(
        &self,
        url: &Url,
        requested: &RequestedModuleType,
    ) -> Result<ModuleSource, CodedError> {
        match url.scheme() {
            BUILTIN_SCHEME => {
                let source = self
                    .builtins
                    .get(url)
                    .ok_or_else(|| not_found(url.as_str()))?;
                Ok(javascript(source.clone(), url))
            }
            "file" => {
                let path = url.to_file_path().map_err(|()| not_found(url.as_str()))?;
                self.load_file(&path, url, requested)
            }
            "node" => builtins::facade(url.path())
                .map(|facade| javascript(Cow::Owned(facade), url))
                .ok_or_else(|| unknown_builtin(url)),
            _ => Err(not_found(url.as_str())),
        }
    }

    fn load_file(
        &self,
        path: &Path,
        url: &Url,
        requested: &RequestedModuleType,
    ) -> Result<ModuleSource, CodedError> {
        let format = Format::of(path, || {
            resolve::is_module_scope(self.resolver.packages(), path)
        })?;
        if (format == Format::Json) != (*requested == RequestedModuleType::Json) {
            return Err(attribute_mismatch(url, format == Format::Json));
        }
        let bytes = read_bytes(path)?;
        match format {
            Format::Esm => {
                let source = lossy_utf8(bytes);
                self.external_maps.note(url, &source);
                Ok(javascript(Cow::Owned(source), url))
            }
            Format::Json => Ok(ModuleSource::new(
                ModuleType::Json,
                ModuleSourceCode::String(lossy_utf8(bytes).into()),
                url,
                None,
            )),
            Format::Wasm => Ok(ModuleSource::new(
                ModuleType::Wasm,
                ModuleSourceCode::Bytes(bytes.into_boxed_slice().into()),
                url,
                None,
            )),
            Format::CommonJs => {
                let facade = cjs::facade(path, url, &lossy_utf8(bytes), &self.resolver);
                Ok(javascript(Cow::Owned(facade), url))
            }
            Format::TypeScript => {
                let output = typescript::transpile(url, lossy_utf8(bytes))?;
                if let Some(map) = output.source_map {
                    self.source_maps.borrow_mut().insert(url.to_string(), map);
                } else {
                    self.external_maps.note(url, &output.code);
                }
                Ok(javascript(Cow::Owned(output.code), url))
            }
        }
    }

    /// Resolves a `require` from the CommonJS module at `referrer`, a `file:` URL, to the
    /// file it loads.
    ///
    /// # Errors
    /// The resolver's or the hook's error, `ERR_REQUIRE_ESM` for a target that is not
    /// CommonJS or JSON, or a format error for a file the engine never loads.
    pub(crate) fn require(
        &self,
        specifier: &str,
        referrer: &str,
    ) -> Result<RequireTarget, CodedError> {
        let referrer = Url::parse(referrer).map_err(|_| {
            CodedError::new(
                "TypeError",
                "ERR_INVALID_URL",
                format!("Invalid referrer: {referrer}"),
            )
        })?;
        let url = self.resolve_request(specifier, &referrer, ImportKind::Require)?;
        if url.scheme() == "node" {
            let name = url.path().to_owned();
            let exports = builtins::export_names(&name).ok_or_else(|| unknown_builtin(&url))?;
            return Ok(RequireTarget {
                format: RequireFormat::Builtin,
                path: name,
                url: url.into(),
                exports,
            });
        }
        let path = match url.to_file_path() {
            Ok(path) if url.scheme() == "file" => path,
            _ => return Err(require_esm(url.as_str(), &referrer)),
        };
        let format = Format::of(&path, || {
            resolve::is_module_scope(self.resolver.packages(), &path)
        })?;
        let format = match format {
            Format::CommonJs => RequireFormat::CommonJs,
            Format::Json => RequireFormat::Json,
            Format::Esm | Format::Wasm | Format::TypeScript => {
                return Err(require_esm(&path.to_string_lossy(), &referrer));
            }
        };
        Ok(RequireTarget {
            format,
            path: path.to_string_lossy().into_owned(),
            url: url.into(),
            exports: &[],
        })
    }
}

/// What a `require` loads, as `10_cjs.js` reads it.
#[derive(Debug, Serialize)]
pub(crate) struct RequireTarget {
    format: RequireFormat,
    /// The canonical path: the module's id and `__filename`. A builtin's name.
    path: String,
    /// The same file as a URL: the wrapper's script name.
    url: String,
    /// A builtin's export names.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    exports: &'static [String],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum RequireFormat {
    CommonJs,
    Json,
    Builtin,
}

fn unknown_builtin(url: &Url) -> CodedError {
    CodedError::new(
        "Error",
        "ERR_UNKNOWN_BUILTIN_MODULE",
        format!("No such built-in module: {url}"),
    )
}

/// `require` of an ES module is not supported: the error names both files.
fn require_esm(target: &str, referrer: &Url) -> CodedError {
    let referrer = referrer
        .to_file_path()
        .map_or_else(|()| referrer.to_string(), |path| path.display().to_string());
    CodedError::new(
        "Error",
        "ERR_REQUIRE_ESM",
        format!("require() of ES Module {target} from {referrer} not supported."),
    )
}

/// A module or CommonJS source as text, refused when V8 could not hold it.
///
/// # Errors
/// `ERR_MODULE_NOT_FOUND` when the file cannot be read, `ERR_STRING_TOO_LONG` when it is
/// too large.
pub(crate) fn read_text(path: &Path) -> Result<String, CodedError> {
    read_bytes(path).map(lossy_utf8)
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, CodedError> {
    let unreadable = |error: std::io::Error| {
        CodedError::new(
            "Error",
            "ERR_MODULE_NOT_FOUND",
            format!("Cannot read module '{}': {error}", path.display()),
        )
    };
    let (file, length) = files::open_regular(path).map_err(unreadable)?;
    check_size(path, length, v8::String::MAX_LENGTH)?;
    let bytes = files::read_all(file).map_err(unreadable)?;
    check_size(path, bytes.len(), v8::String::MAX_LENGTH)?;
    Ok(bytes)
}

impl ModuleLoader for Loader {
    fn resolve(
        &self,
        specifier: &str,
        referrer: &str,
        kind: ResolutionKind,
    ) -> Result<ModuleSpecifier, JsErrorBox> {
        let kind = match kind {
            ResolutionKind::Import => ImportKind::Static,
            ResolutionKind::DynamicImport => ImportKind::Dynamic,
            ResolutionKind::MainModule => {
                return root_url(specifier).map_err(JsErrorBox::from_err);
            }
        };
        // The engine's own entry points (main module, side import) arrive as absolute
        // URLs with no referrer, already resolved.
        if referrer == "." {
            return root_url(specifier).map_err(JsErrorBox::from_err);
        }
        let referrer = self.referrer_url(referrer).map_err(JsErrorBox::from_err)?;
        self.resolve_request(specifier, &referrer, kind)
            .map_err(JsErrorBox::from_err)
    }

    fn load(
        &self,
        specifier: &ModuleSpecifier,
        _referrer: Option<&ModuleLoadReferrer>,
        options: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        ModuleLoadResponse::Sync(
            self.load_url(specifier, &options.requested_module_type)
                .map_err(JsErrorBox::from_err),
        )
    }

    fn get_source_map(&self, file_name: &str) -> Option<Cow<'_, [u8]>> {
        self.source_maps
            .borrow()
            .get(file_name)
            .map(|map| Cow::Owned(map.clone()))
    }

    fn load_external_source_map(&self, source_map_url: &str) -> Option<Cow<'_, [u8]>> {
        self.external_maps.load(source_map_url).map(Cow::Owned)
    }

    /// Lets `deno_core` name the mapped file in a frame; without an answer it keeps the
    /// generated file's name.
    fn source_map_source_exists(&self, source_url: &str) -> Option<bool> {
        Url::parse(source_url)
            .ok()
            .map(|url| source_map::is_file(&url))
    }
}

fn builtin_url(specifier: &str) -> Option<Url> {
    Url::parse(&format!("{BUILTIN_SCHEME}:{specifier}")).ok()
}

fn resolved_url(resolved: Resolved) -> Result<Url, CodedError> {
    match resolved {
        Resolved::File(path) => {
            Url::from_file_path(&path).map_err(|()| not_found(&path.to_string_lossy()))
        }
        Resolved::NodeBuiltin(name) => {
            Url::parse(&format!("node:{name}")).map_err(|_| not_found(&name))
        }
    }
}

/// An absolute URL the engine built: only the scheme check applies.
fn root_url(specifier: &str) -> Result<Url, CodedError> {
    allowed(Url::parse(specifier).map_err(|_| not_found(specifier))?)
}

fn allowed(url: Url) -> Result<Url, CodedError> {
    if ALLOWED_SCHEMES.contains(&url.scheme()) {
        Ok(url)
    } else {
        Err(CodedError::new(
            "Error",
            "ERR_UNSUPPORTED_ESM_URL_SCHEME",
            format!(
                "Only URLs with a scheme in: file, node, engine and engine-main are supported. Received protocol '{}:'",
                url.scheme()
            ),
        ))
    }
}

/// A `file:` URL from a hook, canonicalised so one real file stays one module.
fn real_file_url(url: &Url) -> Result<Url, CodedError> {
    url.to_file_path()
        .ok()
        .and_then(|path| std::fs::canonicalize(path).ok())
        .filter(|path| path.is_file())
        .and_then(|path| Url::from_file_path(path).ok())
        .ok_or_else(|| not_found(url.as_str()))
}

/// `specifier` joined to the directory of the built-in name `base`. The join keeps the
/// first segment of `base`, so a built-in reaches only names in its own namespace; a
/// name with no `/` has no directory.
///
/// # Errors
/// Why the specifier names no built-in.
fn join_builtin(base: &str, specifier: &str) -> Result<String, &'static str> {
    const NO_DIRECTORY: &str = "a built-in module has no directory";
    if !(specifier.starts_with("./") || specifier.starts_with("../")) {
        return Err(NO_DIRECTORY);
    }
    if specifier.contains(['?', '#', '%']) {
        return Err("a relative import from a built-in module cannot hold '?', '#' or '%'");
    }
    // An empty segment or a final `.` or `..` names a directory, as Node reads it.
    let last = specifier.rsplit('/').next();
    if specifier.contains("//") || matches!(last, Some("" | "." | "..")) {
        return Err("a relative import from a built-in module must name a file");
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    if parts.is_empty() {
        return Err(NO_DIRECTORY);
    }
    for segment in specifier.split('/') {
        match segment {
            "." => {}
            ".." => {
                parts.pop();
                if parts.is_empty() {
                    return Err("it climbs out of the built-in module's namespace");
                }
            }
            other => parts.push(other),
        }
    }
    Ok(parts.join("/"))
}

fn is_relative(specifier: &str) -> bool {
    specifier == "."
        || specifier == ".."
        || specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier.starts_with('/')
}

fn javascript(source: Cow<'static, str>, url: &Url) -> ModuleSource {
    let code = match source {
        Cow::Borrowed(text) => deno_core::ModuleCodeString::from_static(text),
        Cow::Owned(text) => text.into(),
    };
    ModuleSource::new(
        ModuleType::JavaScript,
        ModuleSourceCode::String(code),
        url,
        None,
    )
}

/// Invalid UTF-8 becomes U+FFFD, as Node decodes it.
pub(crate) fn lossy_utf8(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

/// A source V8 cannot hold as one string is refused here: `deno_core` would panic on it.
/// UTF-8 bytes are never fewer than UTF-16 units, so a source that passes always fits.
pub(crate) fn check_size(path: &Path, bytes: usize, limit: usize) -> Result<(), CodedError> {
    if bytes > limit {
        return Err(CodedError::new(
            "Error",
            "ERR_STRING_TOO_LONG",
            format!(
                "Cannot load {}: {bytes} bytes is over V8's string limit of {limit}",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn attribute_mismatch(url: &Url, is_json: bool) -> CodedError {
    if is_json {
        CodedError::new(
            "TypeError",
            "ERR_IMPORT_ATTRIBUTE_MISSING",
            format!("Module \"{url}\" needs an import attribute of \"type: json\""),
        )
    } else {
        CodedError::new(
            "TypeError",
            "ERR_IMPORT_ATTRIBUTE_TYPE_INCOMPATIBLE",
            format!("Module \"{url}\" is not of type \"json\""),
        )
    }
}

fn not_found(specifier: &str) -> CodedError {
    CodedError::new(
        "Error",
        "ERR_MODULE_NOT_FOUND",
        format!("Cannot find module '{specifier}'"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_oversized_source_is_refused_before_v8() {
        let error = check_size(Path::new("/big.js"), 11, 10).unwrap_err();
        assert_eq!(error.code(), "ERR_STRING_TOO_LONG");
        assert!(check_size(Path::new("/ok.js"), 10, 10).is_ok());
    }

    #[test]
    fn invalid_utf8_decodes_to_replacement_characters() {
        assert_eq!(lossy_utf8(b"a\xffb".to_vec()), "a\u{fffd}b");
    }

    #[test]
    fn a_builtin_join_removes_dot_segments_inside_its_namespace() {
        assert_eq!(
            join_builtin("ns/lib/a.ts", "../util/b.js"),
            Ok("ns/util/b.js".to_owned())
        );
        assert_eq!(
            join_builtin("ns/a.ts", "./b/./c/../d.ts"),
            Ok("ns/b/d.ts".to_owned())
        );
    }

    #[test]
    fn a_builtin_join_that_pops_the_first_segment_is_refused() {
        for (base, specifier) in [
            ("ns/a.ts", "../b.ts"),
            ("ns/lib/a.ts", "../../vitest"),
            ("ns/lib/a.ts", "../../ns/b.ts"),
            ("ns/lib/a.ts", "../../../compact-test/internal/runner"),
            ("ns/lib/a.ts", "./x/../../../b.ts"),
        ] {
            assert!(
                join_builtin(base, specifier)
                    .unwrap_err()
                    .contains("climbs out"),
                "{base} {specifier}"
            );
        }
    }

    #[test]
    fn a_builtin_join_refuses_an_empty_segment_and_a_directory() {
        for specifier in [
            "../util/b.ts/",
            "../util//b.ts",
            ".//b.ts",
            "./",
            "../util/b.ts/.",
            "./b/..",
        ] {
            assert!(
                join_builtin("ns/lib/a.ts", specifier)
                    .unwrap_err()
                    .contains("must name a file"),
                "{specifier}"
            );
        }
        assert_eq!(
            join_builtin("ns/lib/a.ts", "./x/../c.ts"),
            Ok("ns/lib/c.ts".to_owned())
        );
    }

    #[test]
    fn a_builtin_join_refuses_queries_absolute_paths_and_a_flat_referrer() {
        for (base, specifier) in [
            ("ns/a.ts", "./b.ts?v=1"),
            ("ns/a.ts", "./b.ts#x"),
            ("ns/a.ts", "./b%2Ets"),
            ("ns/a.ts", "/ns/b.ts"),
            ("ns/a.ts", ".."),
            ("ns/a.ts", "."),
            ("virtual", "./b.ts"),
        ] {
            assert!(join_builtin(base, specifier).is_err(), "{base} {specifier}");
        }
    }

    #[test]
    fn only_the_four_engine_schemes_are_allowed() {
        for url in ["file:///a.js", "node:fs", "engine:x", "engine-main:y"] {
            assert!(allowed(Url::parse(url).unwrap()).is_ok(), "{url}");
        }
        for url in [
            "ext:core/ops",
            "http://x.test/a.js",
            "data:text/javascript,1",
        ] {
            assert_eq!(
                allowed(Url::parse(url).unwrap()).unwrap_err().code(),
                "ERR_UNSUPPORTED_ESM_URL_SCHEME",
                "{url}"
            );
        }
    }
}
