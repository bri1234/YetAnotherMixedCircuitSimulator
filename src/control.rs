//! Cooperative control at safe boundaries, independent of any UI toolkit.
use crate::output::Output;
use anyhow::{Result, ensure};
use std::sync::atomic::{AtomicBool, Ordering};
/// A completed numerical attempt, including rejected steps.
#[derive(Clone, Copy, Debug)]
pub struct Attempt {
    pub start: f64,
    pub target: f64,
    pub iterations: u64,
    pub rejection: Option<&'static str>,
}
/// Hooks are called only from the simulation thread.
pub trait Control {
    /// Check cancellation or suspend the worker with its stack intact.
    fn checkpoint(&self, output: &mut Output) -> Result<()>;
    /// Observe an attempt without affecting integration.
    fn attempt(&self, _attempt: Attempt) {}
}
impl Control for AtomicBool {
    /// Translate the CLI interrupt flag into a structured cancellation.
    fn checkpoint(&self, _output: &mut Output) -> Result<()> {
        ensure!(
            !self.load(Ordering::Relaxed),
            crate::SimulationError::Cancelled
        );
        Ok(())
    }
}
