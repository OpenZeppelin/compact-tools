//! [`RuntimeBuilder`]: the settings one JS thread's runtime is built from.

use std::marker::PhantomData;
use std::path::PathBuf;
use std::rc::Rc;

use deno_core::Extension;
use indexmap::IndexMap;

use crate::error::EngineError;
use crate::host::HostConfig;
use crate::runtime::Runtime;

/// Settings for the one runtime a JS thread may build. Only [`spawn`](crate::spawn) makes
/// one, and [`build`](Self::build) consumes it.
#[must_use]
pub struct RuntimeBuilder {
    project_root: Option<PathBuf>,
    env: IndexMap<String, String>,
    cwd: Option<PathBuf>,
    argv: Vec<String>,
    console: Console,
    extensions: Vec<Extension>,
    /// Built on its JS thread and never sent.
    _thread: PhantomData<Rc<()>>,
}

impl RuntimeBuilder {
    pub(crate) fn new() -> Self {
        Self {
            project_root: None,
            env: IndexMap::new(),
            cwd: None,
            argv: Vec::new(),
            console: Console::Inherit,
            extensions: Vec::new(),
            _thread: PhantomData,
        }
    }

    /// Required. An absolute path to a directory: the engine never reads the host cwd.
    pub fn project_root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.project_root = Some(dir.into());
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

    /// `process.cwd()`, an absolute path. Defaults to the project root.
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// Arguments after the main module path in `process.argv`.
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

    /// Adds a consumer extension, for its ops.
    ///
    /// JS reaches the ops only through the extension's own `js` files: they run before the
    /// engine removes `Deno` from the global scope, so they can capture `Deno.core.ops`.
    /// A panic inside an op aborts the process, every runtime with it: ops must return
    /// errors instead.
    pub fn extension(mut self, extension: Extension) -> Self {
        self.extensions.push(extension);
        self
    }

    /// Creates the runtime on this thread and runs the engine's bootstrap.
    ///
    /// # Errors
    /// `ProjectRoot` if the root is unset, relative or not a directory, or the cwd is
    /// relative; `Create` if V8 refuses; `Script` if the bootstrap throws.
    pub fn build(self) -> Result<Runtime, EngineError> {
        let project_root = absolute_dir(self.project_root)?;
        let cwd = match self.cwd {
            Some(cwd) if cwd.is_absolute() => cwd,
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
        };
        Runtime::new(config, self.console, self.extensions)
    }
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
    fn write(&mut self, stream: Stream, text: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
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
