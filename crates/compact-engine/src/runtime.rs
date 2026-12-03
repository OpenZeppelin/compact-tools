//! [`Runtime`]: a synchronous facade over one `JsRuntime` and its tokio runtime.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deno_core::{
    Extension, JsRuntime, ModuleCodeString, OpState, PollEventLoopOptions, RuntimeOptions,
    error::CoreErrorKind, serde_v8, v8,
};

use crate::builder::Console;
use crate::error::{self, EngineError, ScriptError, ScriptErrorKind};
use crate::host::{self, ConsoleTarget, HostConfig, HostState};

/// One V8 runtime on its JS thread. Every method runs to completion: it drives the event
/// loop itself where it needs to.
///
/// Not `Send`: it lives and dies on the thread that built it.
pub struct Runtime {
    /// `None` only inside `drop`.
    js: Option<JsRuntime>,
    /// Declared after `js`: `deno_core` needs this context while the `JsRuntime` drops.
    tokio: tokio::runtime::Runtime,
    interrupt: InterruptHandle,
    console: Rc<RefCell<ConsoleTarget>>,
}

impl Runtime {
    pub(crate) fn new(
        config: HostConfig,
        console: Console,
        extensions: Vec<Extension>,
    ) -> Result<Self, EngineError> {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| EngineError::Create(CoreErrorKind::Io(error).into_box()))?;
        let console = Rc::new(RefCell::new(ConsoleTarget::from(console)));
        let host = HostState {
            config,
            console: Rc::clone(&console),
        };
        let mut js = {
            let _context = tokio.enter();
            create(RuntimeOptions {
                extensions: std::iter::once(host::extension(host))
                    .chain(extensions)
                    .collect(),
                ..RuntimeOptions::default()
            })
            .map_err(EngineError::Create)?
        };
        let interrupt = InterruptHandle {
            isolate: js.v8_isolate().thread_safe_handle(),
            terminated: Arc::default(),
        };
        let mut runtime = Self {
            js: Some(js),
            tokio,
            interrupt,
            console,
        };
        for (name, source) in host::BOOTSTRAP {
            runtime.execute_script(name, *source)?;
        }
        Ok(runtime)
    }

    /// Runs a classic script and returns its completion value.
    ///
    /// # Errors
    /// `Script` with kind `Uncaught` if it throws, `Terminated` after an interrupt.
    pub fn execute_script(
        &mut self,
        name: &str,
        source: impl Into<Cow<'static, str>>,
    ) -> Result<JsValue, EngineError> {
        let source = module_code(source.into());
        let result = self.enter(|js| js.execute_script(name.to_owned(), source))?;
        result
            .map(JsValue)
            .map_err(|js_error| self.script_error(&js_error))
    }

    /// Drives the event loop until no timer, op or dynamic import is pending.
    ///
    /// # Errors
    /// `Script` with kind `Uncaught` for an exception in a callback or an unhandled
    /// rejection; `Terminated` after an interrupt.
    pub fn run_event_loop(&mut self) -> Result<(), EngineError> {
        let result = self.block_on(|js| {
            Box::pin(async move { js.run_event_loop(PollEventLoopOptions::default()).await })
        })?;
        result.map_err(|core| self.core_error(ScriptErrorKind::Uncaught, core))
    }

    /// The value as JSON, through `JSON.stringify`: `undefined` gives `null`.
    ///
    /// # Errors
    /// `Convert` if `JSON.stringify` throws, as it does on a `BigInt` or a cycle.
    pub fn value_json(&mut self, value: &JsValue) -> Result<serde_json::Value, EngineError> {
        let text = self.with_value(value, |scope, local| {
            v8::tc_scope!(let scope, scope);
            match v8::json::stringify(scope, local) {
                Some(text) if !scope.has_caught() => Ok(text.to_rust_string_lossy(scope)),
                _ => Err(EngineError::Convert {
                    reason: scope.exception().map_or_else(
                        || "JSON.stringify failed".to_owned(),
                        |exception| exception.to_rust_string_lossy(scope),
                    ),
                }),
            }
        })??;
        if text == "undefined" {
            return Ok(serde_json::Value::Null);
        }
        serde_json::from_str(&text).map_err(|error| EngineError::Convert {
            reason: error.to_string(),
        })
    }

    /// The bytes of an `ArrayBuffer` or of any view on one (`Uint8Array`, `Buffer`,
    /// `DataView`, ...), copied.
    ///
    /// # Errors
    /// `Convert` for any other value.
    pub fn value_bytes(&mut self, value: &JsValue) -> Result<Vec<u8>, EngineError> {
        self.with_value(value, |scope, local| {
            let view = if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(local) {
                let length = buffer.byte_length();
                v8::Uint8Array::new(scope, buffer, 0, length).map(Into::into)
            } else {
                v8::Local::<v8::ArrayBufferView>::try_from(local).ok()
            };
            let view = view.ok_or_else(|| EngineError::Convert {
                reason: "the value is not an ArrayBuffer or a view on one".to_owned(),
            })?;
            let mut bytes = vec![0; view.byte_length()];
            view.copy_contents(&mut bytes);
            Ok(bytes)
        })?
    }

    /// The value, which must be a JS string.
    ///
    /// # Errors
    /// `Convert` for any other value.
    pub fn value_string(&mut self, value: &JsValue) -> Result<String, EngineError> {
        self.with_value(value, |scope, local| {
            if local.is_string() {
                Ok(local.to_rust_string_lossy(scope))
            } else {
                Err(EngineError::Convert {
                    reason: "the value is not a string".to_owned(),
                })
            }
        })?
    }

    /// The value as `T`, through `serde_v8`.
    ///
    /// # Errors
    /// `Convert` if the value does not fit `T` or a getter throws.
    pub fn deserialize<T: serde::de::DeserializeOwned>(
        &mut self,
        value: &JsValue,
    ) -> Result<T, EngineError> {
        self.with_value(value, |scope, local| {
            v8::tc_scope!(let scope, scope);
            let result = serde_v8::from_v8::<T>(scope, local);
            if let Some(exception) = scope.exception() {
                return Err(EngineError::Convert {
                    reason: exception.to_rust_string_lossy(scope),
                });
            }
            result.map_err(|error| EngineError::Convert {
                reason: error.to_string(),
            })
        })?
    }

    /// Console output captured since the last call. Empty unless the console is
    /// [`Console::Capture`].
    pub fn take_output(&mut self) -> Output {
        match self.console.try_borrow_mut().as_deref_mut() {
            Ok(ConsoleTarget::Capture(output)) => std::mem::take(output),
            _ => Output::default(),
        }
    }

    /// Per-runtime state that ops read; consumer extensions put theirs here.
    #[must_use]
    pub fn op_state(&self) -> Rc<RefCell<OpState>> {
        self.js_ref().op_state()
    }

    /// A handle that stops this runtime from any thread.
    #[must_use]
    pub fn interrupt_handle(&self) -> InterruptHandle {
        self.interrupt.clone()
    }

    /// The underlying `JsRuntime`. Never create a second `JsRuntime` on this thread and
    /// never set V8 flags: both break every runtime in the process.
    pub fn js_runtime(&mut self) -> &mut JsRuntime {
        self.js_mut()
    }

    fn js_ref(&self) -> &JsRuntime {
        self.js.as_ref().expect("the JsRuntime lives until drop")
    }

    fn js_mut(&mut self) -> &mut JsRuntime {
        self.js.as_mut().expect("the JsRuntime lives until drop")
    }

    fn terminated(&self) -> bool {
        self.interrupt.terminated.load(Ordering::SeqCst)
    }

    /// Runs `f` inside the tokio context, unless the runtime was terminated.
    fn enter<R>(&mut self, f: impl FnOnce(&mut JsRuntime) -> R) -> Result<R, EngineError> {
        if self.terminated() {
            return Err(EngineError::Terminated);
        }
        let js = self.js.as_mut().expect("the JsRuntime lives until drop");
        let _context = self.tokio.enter();
        Ok(f(js))
    }

    /// Drives the future `f` builds to completion, unless the runtime was terminated.
    fn block_on<R>(
        &mut self,
        f: impl for<'js> FnOnce(&'js mut JsRuntime) -> std::pin::Pin<Box<dyn Future<Output = R> + 'js>>,
    ) -> Result<R, EngineError> {
        if self.terminated() {
            return Err(EngineError::Terminated);
        }
        let js = self.js.as_mut().expect("the JsRuntime lives until drop");
        Ok(self.tokio.block_on(f(js)))
    }

    fn with_value<R>(
        &mut self,
        value: &JsValue,
        f: impl for<'s, 'i> FnOnce(&mut v8::PinScope<'s, 'i>, v8::Local<'s, v8::Value>) -> R,
    ) -> Result<R, EngineError> {
        self.enter(|js| {
            deno_core::scope!(scope, js);
            let local = v8::Local::new(scope, &value.0);
            f(scope, local)
        })
    }

    /// The flag decides, never the error text: a terminated isolate reports a plain JS
    /// error.
    fn script_error(&self, js_error: &deno_core::error::JsError) -> EngineError {
        if self.terminated() {
            return EngineError::Terminated;
        }
        ScriptError::from_js(ScriptErrorKind::Uncaught, js_error).into()
    }

    fn core_error(&self, kind: ScriptErrorKind, core: deno_core::error::CoreError) -> EngineError {
        if self.terminated() {
            return EngineError::Terminated;
        }
        error::from_core(kind, core)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _context = self.tokio.enter();
        drop(self.js.take());
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place that creates a JsRuntime, on a JS thread"
)]
fn create(options: RuntimeOptions) -> Result<JsRuntime, deno_core::error::CoreError> {
    JsRuntime::try_new(options)
}

fn module_code(source: Cow<'static, str>) -> ModuleCodeString {
    match source {
        Cow::Borrowed(text) => ModuleCodeString::from_static(text),
        Cow::Owned(text) => text.into(),
    }
}

/// Stops a runtime from any thread: the JS running now ends within one V8 interrupt check,
/// and every later call on that runtime returns [`EngineError::Terminated`].
#[derive(Clone)]
pub struct InterruptHandle {
    isolate: v8::IsolateHandle,
    terminated: Arc<AtomicBool>,
}

impl InterruptHandle {
    pub fn terminate(&self) {
        self.terminated.store(true, Ordering::SeqCst);
        self.isolate.terminate_execution();
    }
}

/// Console text captured by [`Console::Capture`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

/// A JS value held for the runtime that made it. It cannot leave its JS thread, and one
/// dropped after its runtime is harmless.
pub struct JsValue(pub(crate) v8::Global<v8::Value>);

impl std::fmt::Debug for JsValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JsValue(..)")
    }
}
