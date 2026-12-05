//! The engine's error types and the mapping from `deno_core`'s errors onto them.

use std::any::Any;
use std::borrow::Cow;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use deno_core::error::{CoreError, CoreErrorKind, JsError, JsStackFrame};
use deno_core::url::Url;
use deno_error::{AdditionalProperties, JsErrorClass, PropertyValue};
use thiserror::Error;

/// Why an engine call failed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EngineError {
    /// The thread that initialised V8 is gone or never started.
    #[error("the V8 platform thread has stopped")]
    PlatformStopped,
    /// The OS refused a new JS thread.
    #[error("cannot start a JS thread")]
    Spawn(#[source] io::Error),
    /// The [`spawn`](crate::spawn) closure panicked. The next `spawn` still works.
    #[error("the JS thread panicked: {message}")]
    Panicked {
        /// The panic payload when it is a string.
        message: String,
    },
    /// The project root or the cwd is not an absolute path to a directory.
    #[error("{}", root_message(path))]
    ProjectRoot {
        /// Empty when no project root was set.
        path: PathBuf,
    },
    /// V8 refused to create the runtime.
    #[error("cannot create the V8 runtime")]
    Create(#[source] CoreError),
    /// A JS exception, or a module that failed to load. Boxed: a script error is large,
    /// and every engine result carries this enum.
    #[error(transparent)]
    Script(Box<ScriptError>),
    /// [`Runtime::call`](crate::Runtime::call) named an export the module lacks.
    #[error("{module} has no export named {export}")]
    NoSuchExport {
        /// The module's URL.
        module: Url,
        /// The export name as given.
        export: String,
    },
    /// [`Runtime::call`](crate::Runtime::call) named an export that is not a function.
    #[error("export {export} of {module} is not a function")]
    NotCallable {
        /// The module's URL.
        module: Url,
        /// The export name as given.
        export: String,
    },
    /// A value could not cross between Rust and JS.
    #[error("cannot convert a JS value: {reason}")]
    Convert {
        /// V8's or `serde`'s message.
        reason: String,
    },
    /// The event loop went idle while the awaited promise was still pending: nothing left
    /// could settle it.
    #[error("the promise never settled: the event loop went idle first")]
    Unsettled,
    /// An [`InterruptHandle`](crate::InterruptHandle) stopped this runtime. Every later
    /// call on it returns this too.
    #[error("the runtime was terminated")]
    Terminated,
    /// An earlier script error left `deno_core` unable to drive this runtime's event loop.
    /// Every later call that runs JS returns this; see [`Runtime`](crate::Runtime).
    #[error("the runtime failed after an earlier script error")]
    Failed,
    /// A call that drives the event loop ran with another tokio runtime's context entered:
    /// inside its `block_on`, a task or an `enter` guard. Drive the engine from synchronous
    /// code on its JS thread.
    #[error("the engine was driven from inside another tokio runtime")]
    NestedRuntime,
    /// [`strip_types`](crate::strip_types) could not erase the types of a source.
    #[error("cannot strip the types of {name}: {message}")]
    TypeScript {
        /// The name the source was given under.
        name: String,
        /// The nesting guard's message, swc's diagnostics, or the syntax that needs code.
        message: String,
    },
    /// `deno_core` failures with no JS error behind them.
    #[error("V8 engine failure")]
    Core(#[source] CoreError),
}

impl From<ScriptError> for EngineError {
    fn from(error: ScriptError) -> Self {
        Self::Script(Box::new(error))
    }
}

fn root_message(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        "no project root was set".to_owned()
    } else {
        format!(
            "the project root or cwd {} is not an absolute path to a directory",
            path.display()
        )
    }
}

/// A JS exception that reached the engine, with frames mapped to source positions.
///
/// An `AggregateError`'s inner errors are dropped: only the outer error is kept.
#[derive(Debug, Error)]
#[error("{kind}: {}", self.headline())]
#[non_exhaustive]
pub struct ScriptError {
    /// Whether loading failed or JS threw after loading.
    pub kind: ScriptErrorKind,
    /// The error class, such as `TypeError`. `None` when the thrown value is not an error.
    pub name: Option<String>,
    /// The error's message, or the thrown value as text when it is not an error.
    pub message: String,
    /// The `code` an engine error carries, such as `ERR_MODULE_NOT_FOUND`. A `code` set by
    /// plain assignment is not carried, but JS can list `code` under the shared
    /// `Symbol.for('errorAdditionalPropertyKeys')` key, as the engine does, and then it
    /// is carried. A `code` does not prove the engine raised the error.
    pub code: Option<String>,
    /// V8's stack text, frames already mapped.
    pub stack: Option<String>,
    /// The stack frames, innermost first.
    pub frames: Vec<Frame>,
    /// The error's `cause`, mapped the same way. A cause chain that loops ends early.
    #[source]
    pub cause: Option<Box<ScriptError>>,
}

impl ScriptError {
    /// `Error: boom`, or the message alone when there is no class.
    #[must_use]
    pub fn headline(&self) -> String {
        match &self.name {
            Some(name) if self.message.is_empty() => name.clone(),
            Some(name) => format!("{name}: {}", self.message),
            None => self.message.clone(),
        }
    }

    pub(crate) fn from_js(kind: ScriptErrorKind, error: &JsError) -> Self {
        Self {
            kind,
            name: error.name.clone(),
            message: error
                .message
                .clone()
                .unwrap_or_else(|| strip_uncaught(&error.exception_message).to_owned()),
            code: error
                .additional_properties
                .iter()
                .find(|(key, _)| key == "code")
                .map(|(_, value)| value.clone()),
            stack: error.stack.clone(),
            frames: error.frames.iter().map(Frame::from_js).collect(),
            cause: error
                .cause
                .as_deref()
                .map(|cause| Box::new(Self::from_js(kind, cause))),
        }
    }

    /// A failure with no JS exception behind it, described by its JS class and properties.
    pub(crate) fn from_class(kind: ScriptErrorKind, error: &impl JsErrorClass) -> Self {
        Self {
            kind,
            name: Some(error.get_class().into_owned()),
            message: error.get_message().into_owned(),
            code: error
                .get_additional_properties()
                .find(|(key, _)| key == "code")
                .map(|(_, value)| value.to_string()),
            stack: None,
            frames: Vec::new(),
            cause: None,
        }
    }
}

/// `deno_core` prefixes the text of an exception it reports with where it was caught.
pub(crate) fn strip_uncaught(text: &str) -> &str {
    text.strip_prefix("Uncaught (in promise) ")
        .or_else(|| text.strip_prefix("Uncaught "))
        .unwrap_or(text)
}

/// Where a script error surfaced, assigned by call site: `deno_core` gives no other signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptErrorKind {
    /// Resolving, reading, transforming, parsing or compiling a module failed.
    Load,
    /// JS threw or rejected after the load step: module evaluation, a callback, a `call`,
    /// a script, or an unhandled rejection.
    Uncaught,
}

impl fmt::Display for ScriptErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Load => "load error",
            Self::Uncaught => "uncaught",
        })
    }
}

/// One stack frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The file's URL, after any source map: a `file:` URL for a file on disk.
    pub url: Option<String>,
    /// 1-based line.
    pub line: Option<u32>,
    /// 1-based column.
    pub column: Option<u32>,
    /// The function name, when V8 has one.
    pub function: Option<String>,
}

impl Frame {
    fn from_js(frame: &JsStackFrame) -> Self {
        Self {
            url: frame.file_name.clone(),
            line: frame.line_number.and_then(|line| u32::try_from(line).ok()),
            column: frame
                .column_number
                .and_then(|column| u32::try_from(column).ok()),
            function: frame.function_name.clone(),
        }
    }
}

/// An error JS receives with a Node-style `code` property, such as `ERR_MODULE_NOT_FOUND`.
#[derive(Debug)]
pub(crate) struct CodedError {
    class: &'static str,
    code: &'static str,
    message: String,
}

impl CodedError {
    pub(crate) fn new(class: &'static str, code: &'static str, message: String) -> Self {
        Self {
            class,
            code,
            message,
        }
    }

    pub(crate) fn code(&self) -> &'static str {
        self.code
    }

    /// The same error under another code.
    pub(crate) fn with_code(self, code: &'static str) -> Self {
        Self { code, ..self }
    }

    /// A consumer callback panicked; the panic stops at the engine.
    pub(crate) fn callback_panic(callback: &str, payload: &(dyn Any + Send)) -> Self {
        Self::new(
            "Error",
            "ERR_ENGINE_CALLBACK_PANIC",
            format!(
                "compact-engine: the {callback} panicked: {}",
                crate::platform::panic_message(payload)
            ),
        )
    }
}

impl fmt::Display for CodedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CodedError {}

impl JsErrorClass for CodedError {
    fn get_class(&self) -> Cow<'static, str> {
        Cow::Borrowed(self.class)
    }

    fn get_message(&self) -> Cow<'static, str> {
        Cow::Owned(self.message.clone())
    }

    fn get_additional_properties(&self) -> AdditionalProperties {
        Box::new(std::iter::once((
            Cow::Borrowed("code"),
            PropertyValue::String(Cow::Borrowed(self.code)),
        )))
    }

    fn get_ref(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        self
    }
}

/// Maps a `deno_core` failure that surfaced at a site of the given kind. At a load site every
/// failure is a script error; elsewhere only a JS exception is.
pub(crate) fn from_core(kind: ScriptErrorKind, error: CoreError) -> EngineError {
    match (&*error.0, kind) {
        (CoreErrorKind::Js(js), _) => ScriptError::from_js(kind, js).into(),
        (CoreErrorKind::PendingPromiseResolution, _) => EngineError::Unsettled,
        (_, ScriptErrorKind::Load) => ScriptError::from_class(kind, &error).into(),
        (_, ScriptErrorKind::Uncaught) => EngineError::Core(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script_error(name: Option<&str>, message: &str) -> ScriptError {
        ScriptError {
            kind: ScriptErrorKind::Uncaught,
            name: name.map(str::to_owned),
            message: message.to_owned(),
            code: None,
            stack: None,
            frames: Vec::new(),
            cause: None,
        }
    }

    #[test]
    fn display_names_the_kind_then_the_class_and_message() {
        assert_eq!(
            script_error(Some("Error"), "boom").to_string(),
            "uncaught: Error: boom"
        );
        assert_eq!(script_error(None, "42").to_string(), "uncaught: 42");
        let load = ScriptError {
            kind: ScriptErrorKind::Load,
            ..script_error(Some("TypeError"), "")
        };
        assert_eq!(load.to_string(), "load error: TypeError");
    }

    #[test]
    fn the_uncaught_prefix_is_stripped_from_a_non_error_message() {
        assert_eq!(strip_uncaught("Uncaught (in promise) 42"), "42");
        assert_eq!(strip_uncaught("Uncaught null"), "null");
        assert_eq!(
            strip_uncaught("Top-level await promise never resolved"),
            "Top-level await promise never resolved"
        );
    }

    #[test]
    fn an_unset_project_root_says_so() {
        assert_eq!(
            EngineError::ProjectRoot {
                path: PathBuf::new()
            }
            .to_string(),
            "no project root was set"
        );
    }
}
