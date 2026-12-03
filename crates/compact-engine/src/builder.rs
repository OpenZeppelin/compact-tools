//! [`RuntimeBuilder`]: the settings one JS thread's runtime is built from.

use std::marker::PhantomData;
use std::path::PathBuf;
use std::rc::Rc;

use deno_core::Extension;

use crate::error::EngineError;
use crate::runtime::Runtime;

/// Settings for the one runtime a JS thread may build. Only [`spawn`](crate::spawn) makes
/// one, and [`build`](Self::build) consumes it.
#[must_use]
pub struct RuntimeBuilder {
    project_root: Option<PathBuf>,
    extensions: Vec<Extension>,
    /// Built on its JS thread and never sent.
    _thread: PhantomData<Rc<()>>,
}

impl RuntimeBuilder {
    pub(crate) fn new() -> Self {
        Self {
            project_root: None,
            extensions: Vec::new(),
            _thread: PhantomData,
        }
    }

    /// Required. An absolute path to a directory: the engine never reads the host cwd.
    pub fn project_root(mut self, dir: impl Into<PathBuf>) -> Self {
        self.project_root = Some(dir.into());
        self
    }

    /// Adds a consumer extension, for its ops.
    ///
    /// A panic inside an op aborts the process, every runtime with it: ops must return
    /// errors instead.
    pub fn extension(mut self, extension: Extension) -> Self {
        self.extensions.push(extension);
        self
    }

    /// Creates the runtime on this thread.
    ///
    /// # Errors
    /// `ProjectRoot` if the root is unset, relative or not a directory; `Create` if V8
    /// refuses.
    pub fn build(self) -> Result<Runtime, EngineError> {
        absolute_dir(self.project_root)?;
        Runtime::new(self.extensions)
    }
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
