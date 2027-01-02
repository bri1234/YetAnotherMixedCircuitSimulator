//! Background simulation and cooperative pause handling.
use crate::attempts::{Batch, History};
use anyhow::{Result, ensure};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use yacs::{
    Simulation,
    control::{Attempt, Control},
    output::Output,
};

/// Only the worker touches solver state. The UI exchanges flags and attempt batches.
#[derive(Default)]
struct Session {
    stop: AtomicBool,
    pause: AtomicBool,
    paused: AtomicBool,
    attempts: Mutex<Batch>,
}
impl Session {
    /// Transfer the batch without holding a lock during rendering.
    pub fn drain(&self) -> Batch {
        std::mem::take(&mut *self.attempts.lock().expect("attempt queue"))
    }
}
impl Control for Session {
    /// Publish all completed samples before acknowledging a pause.
    fn checkpoint(&self, output: &mut Output) -> Result<()> {
        if self.pause.load(SeqCst) {
            output.flush()?;
            self.paused.store(true, SeqCst);
            while self.pause.load(SeqCst) && !self.stop.load(SeqCst) {
                thread::park_timeout(Duration::from_millis(20));
            }
            self.paused.store(false, SeqCst);
        }
        ensure!(!self.stop.load(SeqCst), yacs::SimulationError::Cancelled);
        Ok(())
    }
    /// Keep diagnostic samples separate from the persisted output.
    fn attempt(&self, trial: Attempt) {
        self.attempts.lock().expect("attempt queue").push(trial);
    }
}
/// A pause request is acknowledged only after the solver flushes pending output.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WorkerState {
    Running,
    Pausing,
    Paused,
    Cancelling,
}

/// A worker owns the immutable job snapshot until termination.
pub struct Worker {
    session: Arc<Session>,
    started: Instant,
    pub dir: PathBuf,
    handle: JoinHandle<Result<()>>,
}
impl Worker {
    /// Report wall time while this run still owns the worker.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Cancellation takes precedence over a previously acknowledged pause.
    pub fn state(&self) -> WorkerState {
        if self.session.stop.load(SeqCst) {
            WorkerState::Cancelling
        } else if !self.session.pause.load(SeqCst) {
            WorkerState::Running
        } else if self.session.paused.load(SeqCst) {
            WorkerState::Paused
        } else {
            WorkerState::Pausing
        }
    }

    /// Request a pause or wake a worker parked at a checkpoint.
    pub fn set_paused(&self, paused: bool) {
        self.session.pause.store(paused, SeqCst);
        if !paused {
            self.handle.thread().unpark();
        }
    }

    /// Ensure a paused worker also observes cancellation immediately.
    pub fn cancel(&self) {
        self.session.stop.store(true, SeqCst);
        self.handle.thread().unpark();
    }

    /// Check completion before draining so the final batch is never missed.
    pub fn poll(&self, attempts: &mut History) -> bool {
        let finished = self.handle.is_finished();
        attempts.append(self.session.drain());
        finished
    }

    /// Join exactly once and return the output directory after finalization.
    pub fn finish(self) -> Result<PathBuf> {
        self.handle
            .join()
            .map_err(|_| anyhow::anyhow!("worker_failed"))??;
        Ok(self.dir)
    }

    /// Start a job in a new directory without blocking the GUI thread.
    pub fn start(simulation: Simulation<'static>, dir: PathBuf, paused: bool) -> Self {
        let session = Arc::new(Session::default());
        session.pause.store(paused, SeqCst);
        let control = session.clone();
        let path = dir.clone();
        let handle = thread::spawn(move || simulation.execute(&path, control.as_ref()));
        Self {
            started: Instant::now(),
            session,
            dir,
            handle,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path, time::Instant};
    /// Check the acknowledged pause, bit-exact resume and cancelled watermark.
    #[test]
    fn pause_and_cancel() {
        let folder = tempfile::tempdir().unwrap();
        let job =
            || yacs::input::Job::load(Path::new("../examples/mixed/simulation.yacs_sim")).unwrap();
        let base = folder.path().join("base");
        yacs::run(&job(), &base, &AtomicBool::new(false)).unwrap();
        for cancel in [false, true] {
            let w = Worker::start(
                Simulation::prepare_owned(job()).unwrap(),
                folder.path().join(cancel.to_string()),
                true,
            );
            let start = Instant::now();
            while w.state() != WorkerState::Paused {
                assert!(start.elapsed() < Duration::from_secs(8) && !w.handle.is_finished());
                thread::sleep(Duration::from_millis(2));
            }
            let mut data = crate::data::Data::open(&w.dir).unwrap();
            assert_eq!(data.meta["status"], "running");
            assert_eq!(data.analog[0].points.len(), 1);
            let session = w.session.clone();
            if cancel {
                w.cancel();
                assert_eq!(w.state(), WorkerState::Cancelling);
            } else {
                w.set_paused(false);
                assert_eq!(w.state(), WorkerState::Running);
            }
            assert_eq!(w.finish().is_err(), cancel);
            data.refresh().unwrap();
            if cancel {
                assert_eq!(data.meta["status"], "cancelled");
                assert_eq!(data.analog[0].points.len(), 1);
            } else {
                for name in ["analog.csv", "digital.csv"] {
                    assert_eq!(
                        fs::read(base.join(name)).unwrap(),
                        fs::read(data.dir.join(name)).unwrap()
                    );
                }
                let mut history = History::default();
                history.append(session.drain());
                assert!(history.last_step.is_some());
            }
        }
    }
}
