//! Background simulation and cooperative pause handling.
use anyhow::{Result, ensure};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use yacs::{
    control::{Attempt, Control},
    input::Job,
    output::Output,
};

/// Only the worker touches solver state. The UI exchanges flags and attempt batches.
#[derive(Default)]
pub struct Session {
    pub stop: AtomicBool,
    pub pause: AtomicBool,
    pub paused: AtomicBool,
    attempts: Mutex<Vec<Attempt>>,
}
impl Session {
    /// Transfer the batch without holding a lock during rendering.
    pub fn drain(&self) -> Vec<Attempt> {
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
/// A worker owns the immutable job snapshot until termination.
pub struct Worker {
    pub session: Arc<Session>,
    pub dir: PathBuf,
    pub handle: JoinHandle<Result<()>>,
}
impl Worker {
    /// Start a job in a new directory without blocking the GUI thread.
    pub fn start(job: Job, dir: PathBuf, paused: bool) -> Self {
        let session = Arc::new(Session::default());
        session.pause.store(paused, SeqCst);
        let control = session.clone();
        let path = dir.clone();
        let handle = thread::spawn(move || yacs::run(&job, &path, control.as_ref()));
        Self {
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
        let job = || Job::load(Path::new("../examples/mixed/simulation.yacs_sim")).unwrap();
        let base = folder.path().join("base");
        yacs::run(&job(), &base, &AtomicBool::new(false)).unwrap();
        for cancel in [false, true] {
            let w = Worker::start(job(), folder.path().join(cancel.to_string()), true);
            let start = Instant::now();
            while !w.session.paused.load(SeqCst) {
                assert!(start.elapsed() < Duration::from_secs(8) && !w.handle.is_finished());
                thread::sleep(Duration::from_millis(2));
            }
            let mut data = crate::data::Data::open(&w.dir).unwrap();
            assert_eq!(data.meta["status"], "running");
            assert_eq!(data.analog[0].points.len(), 1);
            w.session.stop.store(cancel, SeqCst);
            w.session.pause.store(false, SeqCst);
            assert_eq!(w.handle.join().unwrap().is_err(), cancel);
            data.refresh().unwrap();
            if cancel {
                assert_eq!(data.meta["status"], "cancelled");
                assert_eq!(data.analog[0].points.len(), 1);
            } else {
                for name in ["analog.csv", "digital.csv"] {
                    assert_eq!(
                        fs::read(base.join(name)).unwrap(),
                        fs::read(w.dir.join(name)).unwrap()
                    );
                }
                assert!(w.session.drain().iter().any(|a| a.rejection.is_none()));
            }
        }
    }
}
