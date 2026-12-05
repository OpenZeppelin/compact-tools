//! [`RuntimeBuilder`]: the settings one JS thread's runtime is built from.

use std::borrow::Cow;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::rc::Rc;

use deno_core::Extension;
use deno_core::url::Url;
use indexmap::IndexMap;

use crate::error::EngineError;
use crate::host::HostConfig;
use crate::loader::Loader;
use crate::runtime::Runtime;

/// Settings for the one runtime a JS thread may build. Only [`spawn`](crate::spawn) makes
/// one, and [`build`](Self::build) consumes it.
#[must_use]
pub struct RuntimeBuilder {
    project_root: Option<PathBuf>,
    conditions: Vec<String>,
    env: IndexMap<String, String>,
    cwd: Option<PathBuf>,
    argv: Vec<String>,
    console: Console,
    builtins: Vec<(String, Cow<'static, str>)>,
    hook: Option<Box<dyn ModuleHook>>,
    extensions: Vec<Extension>,
    external_source_maps: bool,
    trace: bool,
    /// Built on its JS thread and never sent.
    _thread: PhantomData<Rc<()>>,
}

impl RuntimeBuilder {
    pub(crate) fn new() -> Self {
        Self {
            project_root: None,
            conditions: Vec::new(),
            env: IndexMap::new(),
            cwd: None,
            argv: Vec::new(),
            console: Console::Inherit,
            builtins: Vec::new(),
            hook: None,
            extensions: Vec::new(),
            external_source_maps: false,
            trace: false,
            _thread: PhantomData,
        }
    }

    /// Required. An absolute path to a directory: the engine never reads the host cwd.
    /// Relative main paths, bare imports from built-in modules and `import()` from scripts
    /// resolve from it.
    pub fn project_root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.project_root = Some(dir.into());
        self
    }

    /// Conditions matched in `exports` and `imports` besides Node's own: `node`, `import` or
    /// `require`, `module-sync` (import only) and `default`.
    pub fn conditions<I, S>(mut self, extra: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.conditions.extend(extra.into_iter().map(Into::into));
        self
    }

    /// Adds variables to `process.env`, which is otherwise empty: the host environment is
    /// never read. A later value for a name replaces an earlier one.
    pub fn env<I, K, V>(mut self, vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        self.env.extend(
            vars.into_iter()
                .map(|(name, value)| (name.into(), value.into())),
        );
        self
    }

    /// `process.cwd()`, an absolute path, and the base of relative `node:fs` paths.
    /// Defaults to the project root.
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// Arguments after the main module in `process.argv`, which starts with `node` and
    /// the main module's path (`run_main_module`) or URL (`run_main_code`).
    pub fn argv<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.argv.extend(args.into_iter().map(Into::into));
        self
    }

    /// Where `console.*` writes. Defaults to [`Console::Inherit`].
    pub fn console(mut self, console: Console) -> Self {
        self.console = console;
        self
    }

    /// Serves `source`, an ES module, for imports of exactly `specifier`, under the URL
    /// `engine:<specifier>`. Its bare imports resolve from the project root. A `./` or
    /// `../` import from it names the registered built-in at the joined path (`.js` names
    /// the `.ts` one when no `.js` one exists), never a file; a join that leaves the
    /// first `/` segment of `specifier`, holds `?`, `#` or `%`, or names no built-in
    /// fails.
    pub fn builtin_module(
        mut self,
        specifier: impl Into<String>,
        source: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.builtins.push((specifier.into(), source.into()));
        self
    }

    /// Consulted on every import, dynamic import and `require`, after the engine's own
    /// resolution. Not consulted for the main module or [`Runtime::import`]. Replaces an
    /// earlier hook.
    pub fn module_hook(mut self, hook: impl ModuleHook) -> Self {
        self.hook = Some(Box::new(hook));
        self
    }

    /// Adds a consumer extension, for its ops. `#[op2]` and `extension!` expand to
    /// `::deno_core` paths, so the consumer depends on `deno_core` directly, at the exact
    /// version this crate re-exports.
    ///
    /// JS reaches the ops only through the extension's own `js` files. They run before the
    /// engine's bootstrap, so they can capture `Deno.core.ops`, and `Buffer`, `process`
    /// and the timers do not exist yet.
    ///
    /// Two op mistakes abort the process, every runtime with it:
    /// - a panic: return an error instead;
    /// - blocking on the thread's tokio runtime (`Handle::block_on`) while the engine
    ///   drives it, as it does inside `run_main_*`, `import`, `call` and
    ///   `run_event_loop`: write an async op instead.
    pub fn extension(mut self, extension: Extension) -> Self {
        self.extensions.push(extension);
        self
    }

    /// Maps error frames through the map file an ES module names in its `sourceMappingURL`
    /// comment, such as the compiler's `index.js.map`. Off by default, as in Node without
    /// `--enable-source-maps`.
    ///
    /// A map applies only to a module outside `node_modules`, and only when every source it
    /// names, joined with its `sourceRoot`, is an existing file. A map inlined as a `data:`
    /// URL is applied by `deno_core` itself, whatever this setting.
    pub fn external_source_maps(mut self, enabled: bool) -> Self {
        self.external_source_maps = enabled;
        self
    }

    /// Records each use of a Node builtin, each touch of an inert stand-in and each read
    /// of an absent web global, for [`Runtime::trace`]. Off by default. While it is on,
    /// `name in globalThis` is `true` for the absent globals it watches.
    pub fn trace(mut self, enabled: bool) -> Self {
        self.trace = enabled;
        self
    }

    /// Creates the runtime on this thread and runs the engine's bootstrap.
    ///
    /// # Errors
    /// `ProjectRoot` if the root is unset, or the root or the cwd is relative or not a
    /// directory; `Create` if V8 refuses; `Script` if the bootstrap throws.
    pub fn build(self) -> Result<Runtime, EngineError> {
        let project_root = absolute_dir(self.project_root)?;
        let cwd = match self.cwd {
            Some(cwd) if cwd.is_absolute() && cwd.is_dir() => cwd,
            Some(cwd) => return Err(EngineError::ProjectRoot { path: cwd }),
            None => project_root.clone(),
        };
        let config = HostConfig {
            env: self.env,
            cwd: cwd.to_string_lossy().into_owned(),
            argv: self.argv,
            project_root: project_root.to_string_lossy().into_owned(),
            platform: HostConfig::node_platform(),
            arch: HostConfig::node_arch(),
            trace: self.trace,
        };
        let loader = Loader::new(
            project_root,
            &self.conditions,
            self.builtins,
            self.hook,
            self.external_source_maps,
        );
        Runtime::new(config, self.console, loader, self.extensions)
    }
}

/// Swaps what an import resolves to. Runs on the JS thread, so it may hold `Rc` state
/// shared with the consumer's ops.
///
/// Its result is used as is: never resolved again and never passed to the hook again.
/// A panic inside it fails the import with a JS error whose `code` is
/// `ERR_ENGINE_CALLBACK_PANIC`, or `ERR_MODULE_NOT_FOUND` for a dynamic import.
pub trait ModuleHook: 'static {
    /// `None` keeps the engine's result, including its error.
    fn substitute(&self, request: &Request<'_>) -> Option<Substitution>;
}

/// One import as the hook sees it.
#[derive(Debug)]
pub struct Request<'a> {
    /// The specifier as written in the import or `require`.
    pub specifier: &'a str,
    /// The URL of the importing module.
    pub referrer: &'a Url,
    /// `None` when Node rules found nothing.
    pub resolved: Option<&'a Url>,
    /// How the request was made.
    pub kind: ImportKind,
}

/// How a request was made. The static imports of a module that a dynamic import loads
/// are reported as `Dynamic`: `deno_core` does not tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// An `import` declaration.
    Static,
    /// An `import()` expression.
    Dynamic,
    /// A `require` call in a CommonJS module.
    Require,
}

/// What a hook resolves a request to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Substitution {
    /// A module registered with [`RuntimeBuilder::builtin_module`], by its specifier. An
    /// unregistered name fails the import with `ERR_MODULE_NOT_FOUND`.
    Builtin(String),
    /// A `file:` URL, or another of the engine's schemes. Any other scheme fails the import
    /// with `ERR_UNSUPPORTED_ESM_URL_SCHEME`.
    Url(Url),
}

/// Where `console.*` output goes.
pub enum Console {
    /// The process's own stdout and stderr. A write that fails is dropped.
    Inherit,
    /// Kept in memory for [`Runtime::take_output`].
    Capture,
    /// Handed to a consumer sink. A panic in the sink becomes a JS error with `code`
    /// `ERR_ENGINE_CALLBACK_PANIC` in the calling JS.
    Custom(Box<dyn ConsoleSink>),
}

/// Receives console output on the JS thread. Writing to the console from inside `write`
/// fails with a JS error.
pub trait ConsoleSink: 'static {
    /// One `console.*` call, its trailing newline included, or one
    /// `process.stdout.write` or `process.stderr.write` chunk as given.
    fn write(&mut self, stream: Stream, text: &str);
}

/// The stream a console write targets: `log`, `info`, `debug` and `process.stdout` go to
/// `Stdout`; `warn`, `error`, `trace`, `process.stderr` and process warnings to `Stderr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// The real path of `dir`, which must be absolute: resolving a relative path reads the host
/// cwd.
fn absolute_dir(dir: Option<PathBuf>) -> Result<PathBuf, EngineError> {
    let dir = dir.unwrap_or_default();
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(EngineError::ProjectRoot { path: dir });
    }
    std::fs::canonicalize(&dir).map_err(|_| EngineError::ProjectRoot { path: dir })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_relative_project_root_is_refused() {
        let error = absolute_dir(Some(PathBuf::from("."))).unwrap_err();
        assert!(matches!(error, EngineError::ProjectRoot { path } if path == Path::new(".")));
    }

    #[test]
    fn a_missing_project_root_is_refused() {
        assert!(matches!(
            absolute_dir(None),
            Err(EngineError::ProjectRoot { path }) if path.as_os_str().is_empty()
        ));
    }

    #[test]
    fn a_project_root_that_is_a_file_is_refused() {
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(matches!(
            absolute_dir(Some(file.path().to_owned())),
            Err(EngineError::ProjectRoot { .. })
        ));
    }
}
