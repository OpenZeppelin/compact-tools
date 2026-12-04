//! Parallel files: worker threads pull spec files from a shared queue, run each with the
//! given file runner, and send each report to the calling thread as it finishes.

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};

use crate::discover::SpecFile;
use crate::result::FileReport;

/// Runs every file on at most `jobs` workers, never more than there are files, and calls
/// `done` on this thread for each report, in completion order.
///
/// A panic in `run_one` ends its worker and reaches the caller once every other worker
/// has drained the queue: the remaining files still run, and the panic is never turned
/// into a report.
pub(crate) fn schedule<F>(
    files: Vec<SpecFile>,
    jobs: NonZeroUsize,
    run_one: F,
    mut done: impl FnMut(FileReport),
) where
    F: Fn(&SpecFile) -> FileReport + Sync,
{
    let workers = jobs.get().min(files.len());
    let queue = Mutex::new(VecDeque::from(files));
    let (sender, receiver) = mpsc::channel();
    let queue = &queue;
    let run_one = &run_one;
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let sender = sender.clone();
            scope.spawn(move || {
                loop {
                    // The lock is never held across a file, so a panicking file cannot
                    // poison it; take it back anyway rather than stop the other workers.
                    let next = queue
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front();
                    let Some(spec) = next else { break };
                    if sender.send(run_one(&spec)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for report in receiver {
            done(report);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn spec(name: &str) -> SpecFile {
        SpecFile {
            path: PathBuf::from(format!("/root/{name}")),
            relative: name.to_owned(),
        }
    }

    fn report(spec: &SpecFile) -> FileReport {
        FileReport {
            path: spec.path.clone(),
            relative: spec.relative.clone(),
            tests: Vec::new(),
            errors: Vec::new(),
            unhandled: Vec::new(),
            console: Vec::new(),
            describes: 0,
            start: SystemTime::UNIX_EPOCH,
            duration: Duration::ZERO,
        }
    }

    fn files(count: usize) -> Vec<SpecFile> {
        (0..count).map(|n| spec(&format!("{n}.test.ts"))).collect()
    }

    #[test]
    fn every_file_is_reported_once_on_any_number_of_workers() {
        for jobs in [1, 3, 8, 64] {
            let mut seen = Vec::new();
            let jobs = NonZeroUsize::new(jobs).unwrap();
            schedule(files(10), jobs, report, |done| seen.push(done.relative));
            seen.sort();
            let mut expected: Vec<String> = files(10).into_iter().map(|s| s.relative).collect();
            expected.sort();
            assert_eq!(seen, expected);
        }
    }

    #[test]
    fn a_panicking_worker_ends_the_run_with_a_failure() {
        let mut seen = Vec::new();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            schedule(
                files(6),
                NonZeroUsize::new(3).unwrap(),
                |spec| {
                    assert_ne!(spec.relative, "2.test.ts", "worker fault");
                    report(spec)
                },
                |done| seen.push(done.relative),
            );
        }));
        assert!(outcome.is_err(), "the panic did not reach the caller");
        assert_eq!(seen.len(), 5, "{seen:?}");
    }
}
