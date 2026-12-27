//! Slow work away from the window. A browser has no thread to spare and does the work at once.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Does one job at a time, and skips jobs that a newer one replaced.
pub(crate) struct Worker<J, R> {
    #[cfg(not(target_arch = "wasm32"))]
    slot: Arc<Slot<J>>,
    #[cfg(target_arch = "wasm32")]
    run: Box<dyn FnMut(J)>,
    results: Receiver<(J, Option<R>)>,
}

#[cfg(not(target_arch = "wasm32"))]
struct Slot<J> {
    next: Mutex<Next<J>>,
    changed: Condvar,
}

#[cfg(not(target_arch = "wasm32"))]
enum Next<J> {
    Nothing,
    Job(J),
    Stop,
}

impl<J: Send + 'static, R: Send + 'static> Worker<J, R> {
    /// A worker whose state `S` stays on its thread. The window in `context` is woken after each job.
    pub(crate) fn new<S: Default + 'static>(
        context: egui::Context,
        work: impl Fn(&mut S, &J) -> R + Send + 'static,
    ) -> Worker<J, R> {
        let (sender, results) = channel();
        let run = move |state: &mut S, job: J| {
            let result = catch_unwind(AssertUnwindSafe(|| work(state, &job))).ok();
            if result.is_none() {
                *state = S::default();
            }
            let sent = sender.send((job, result)).is_ok();
            context.request_repaint();
            sent
        };
        #[cfg(target_arch = "wasm32")]
        {
            let mut state = S::default();
            Worker {
                run: Box::new(move |job| {
                    run(&mut state, job);
                }),
                results,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let slot = Arc::new(Slot {
                next: Mutex::new(Next::Nothing),
                changed: Condvar::new(),
            });
            let worker = slot.clone();
            std::thread::spawn(move || {
                let mut state = S::default();
                while let Some(job) = worker.wait() {
                    if !run(&mut state, job) {
                        break;
                    }
                }
            });
            Worker { slot, results }
        }
    }

    /// Asks for a job, in place of one that has not started.
    pub(crate) fn send(&mut self, job: J) {
        #[cfg(target_arch = "wasm32")]
        (self.run)(job);
        #[cfg(not(target_arch = "wasm32"))]
        self.slot.set(Next::Job(job));
    }

    /// The next finished job, with no result if the work panicked.
    pub(crate) fn receive(&self) -> Option<(J, Option<R>)> {
        self.results.try_recv().ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<J> Slot<J> {
    fn set(&self, next: Next<J>) {
        *self.next.lock().unwrap_or_else(PoisonError::into_inner) = next;
        self.changed.notify_one();
    }

    fn wait(&self) -> Option<J> {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match std::mem::replace(&mut *next, Next::Nothing) {
                Next::Job(job) => return Some(job),
                Next::Stop => return None,
                Next::Nothing => {
                    let waited = self.changed.wait(next);
                    next = waited.unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<J, R> Drop for Worker<J, R> {
    fn drop(&mut self) {
        self.slot.set(Next::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    const LIMIT: Duration = Duration::from_secs(20);

    /// A worker that tells when a job starts, and waits for a signal to finish it.
    fn slow() -> (Worker<u32, u32>, Receiver<u32>, Sender<()>) {
        let (started, starts) = channel();
        let (finish, finishes) = channel();
        let work = move |count: &mut u32, job: &u32| {
            started.send(*job).unwrap();
            finishes.recv_timeout(LIMIT).unwrap();
            assert_ne!(*job, 13);
            *count += 1;
            *count
        };
        (Worker::new(egui::Context::default(), work), starts, finish)
    }

    #[test]
    fn the_newest_job_wins() {
        let (mut worker, starts, finish) = slow();
        worker.send(1);
        assert_eq!(starts.recv_timeout(LIMIT), Ok(1));
        for job in 2..=5 {
            worker.send(job);
        }
        finish.send(()).unwrap();
        assert_eq!(starts.recv_timeout(LIMIT), Ok(5));
        finish.send(()).unwrap();
        let done = || worker.results.recv_timeout(LIMIT).unwrap();
        assert_eq!([done(), done()], [(1, Some(1)), (5, Some(2))]);
        assert!(worker.receive().is_none());
    }

    #[test]
    fn work_goes_on_after_a_panic() {
        let (mut worker, _starts, finish) = slow();
        for (job, result) in [(1, Some(1)), (13, None), (2, Some(1))] {
            worker.send(job);
            finish.send(()).unwrap();
            let done = worker.results.recv_timeout(LIMIT).unwrap();
            assert_eq!(done, (job, result));
        }
    }

    #[test]
    fn the_thread_stops_with_the_worker() {
        let (worker, starts, _finish) = slow();
        drop(worker);
        assert!(
            starts
                .recv_timeout(LIMIT)
                .is_err_and(|e| { e == std::sync::mpsc::RecvTimeoutError::Disconnected })
        );
    }
}
