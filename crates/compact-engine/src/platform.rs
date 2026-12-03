//! The V8 platform thread and the JS threads it spawns.
//!
//! V8 requires every isolate thread to descend from the thread that initialised the
//! platform. One process-wide thread initialises it, then spawns every JS thread on
//! request, so the rule holds for any caller, `cargo test` included.

use std::any::Any;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use deno_core::JsRuntime;

use crate::builder::RuntimeBuilder;
use crate::error::EngineError;

/// Stack of every JS thread. swc's recursion, not V8's, sets the size: a deeply nested
/// source overflows 8 MiB in swc and aborts the process. The memory is reserved, not
/// committed.
pub(crate) const JS_THREAD_STACK: usize = 64 << 20;

const PLATFORM_THREAD: &str = "compact-engine-v8";
const DEFAULT_JS_THREAD: &str = "compact-engine-js";

type Job = Box<dyn FnOnce() + Send>;

/// `None` when the platform thread could not start.
static PLATFORM: OnceLock<Option<Sender<Job>>> = OnceLock::new();

fn platform() -> Option<&'static Sender<Job>> {
    PLATFORM
        .get_or_init(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            thread::Builder::new()
                .name(PLATFORM_THREAD.to_owned())
                .spawn(move || {
                    init_v8();
                    for job in queue {
                        // A panicking job must not end the loop: every later spawn
                        // would fail. Its caller sees the reply channel close.
                        let _ = panic::catch_unwind(AssertUnwindSafe(job));
                    }
                })
                .ok()
                .map(|_| jobs)
        })
        .as_ref()
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place that initialises V8, on the platform thread"
)]
fn init_v8() {
    JsRuntime::init_platform(None);
}

/// Runs `f` on a new JS thread descended from the V8 platform thread. `f` receives the
/// thread's only [`RuntimeBuilder`], so the thread can hold at most one runtime.
///
/// Do not block a JS thread on another JS thread's result from inside an op. Drive the
/// runtime from synchronous code in `f`, never inside another tokio runtime's `block_on`.
///
/// # Errors
/// `PlatformStopped` if the platform thread is gone; `Spawn` if the OS refuses a thread, or
/// with `InvalidInput` if `name` holds a NUL byte.
pub fn spawn<F, T>(name: &str, f: F) -> Result<JsThread<T>, EngineError>
where
    F: FnOnce(RuntimeBuilder) -> T + Send + 'static,
    T: Send + 'static,
{
    if name.contains('\0') {
        return Err(EngineError::Spawn(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a thread name cannot contain a NUL byte",
        )));
    }
    let jobs = platform().ok_or(EngineError::PlatformStopped)?;
    let (reply, handle) = mpsc::channel::<io::Result<JoinHandle<T>>>();
    let builder = thread::Builder::new()
        .name(name.to_owned())
        .stack_size(JS_THREAD_STACK);
    jobs.send(Box::new(move || {
        // The caller may have stopped waiting; then the thread runs unobserved.
        let _ = reply.send(builder.spawn(move || f(RuntimeBuilder::new())));
    }))
    .map_err(|_| EngineError::PlatformStopped)?;
    handle
        .recv()
        .map_err(|_| EngineError::PlatformStopped)?
        .map(JsThread)
        .map_err(EngineError::Spawn)
}

/// [`spawn`] on a thread named `compact-engine-js`, then [`JsThread::join`].
///
/// # Errors
/// As [`spawn`] and [`JsThread::join`].
pub fn run<F, T>(f: F) -> Result<T, EngineError>
where
    F: FnOnce(RuntimeBuilder) -> T + Send + 'static,
    T: Send + 'static,
{
    spawn(DEFAULT_JS_THREAD, f)?.join()
}

/// A running JS thread.
#[must_use]
pub struct JsThread<T>(JoinHandle<T>);

impl<T> JsThread<T> {
    /// Waits for the thread's closure to return.
    ///
    /// # Errors
    /// `Panicked` with the panic payload text if the closure panicked.
    pub fn join(self) -> Result<T, EngineError> {
        self.0.join().map_err(|payload| EngineError::Panicked {
            message: panic_message(payload.as_ref()),
        })
    }

    /// Whether the closure has returned or panicked. Never blocks.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }
}

pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic payload that is not a string".to_owned())
}
