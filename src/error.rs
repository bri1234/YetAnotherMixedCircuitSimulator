//! Runtime failures keep their identity through anyhow context and formatting.
use std::fmt;

/// The solver makes decisions on variants. Only the output boundary needs codes.
#[derive(Debug)]
pub enum SimulationError {
    Cancelled,
    NewtonStagnation(String),
    SingularMatrix(String),
    Nonfinite(String),
    DeltaLimit(String),
    UnknownDriver(String),
    BudgetExceeded(String),
    StepUnderflow(String),
    TimeError(String),
    NoProgress(String),
}

impl SimulationError {
    /// Return the stable diagnostics code and human-readable detail.
    fn parts(&self) -> (&'static str, &str) {
        match self {
            Self::Cancelled => ("CANCELLED", "interrupted"),
            Self::NewtonStagnation(s) => ("NEWTON_STAGNATION", s),
            Self::SingularMatrix(s) => ("SINGULAR_MATRIX", s),
            Self::Nonfinite(s) => ("NONFINITE", s),
            Self::DeltaLimit(s) => ("DELTA_LIMIT", s),
            Self::UnknownDriver(s) => ("UNKNOWN_DRIVER", s),
            Self::BudgetExceeded(s) => ("BUDGET_EXCEEDED", s),
            Self::StepUnderflow(s) => ("STEP_UNDERFLOW", s),
            Self::TimeError(s) => ("TIME_ERROR", s),
            Self::NoProgress(s) => ("NO_PROGRESS", s),
        }
    }

    /// Keep diagnostic codes independent of the surrounding message or context.
    pub fn code(&self) -> &'static str {
        self.parts().0
    }

    /// Only Newton stagnation permits a smaller-step retry after a failed solve.
    pub(crate) fn retryable(error: &anyhow::Error) -> bool {
        matches!(
            error.downcast_ref::<Self>(),
            Some(Self::NewtonStagnation(_))
        )
    }
}

impl fmt::Display for SimulationError {
    /// Preserve the CLI and log format used by existing projects.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (code, detail) = self.parts();
        write!(f, "{code}: {detail}")
    }
}

impl std::error::Error for SimulationError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extra context preserves the type, and misleading text cannot trigger retries.
    #[test]
    fn retry_depends_on_type_only() {
        let error = anyhow::Error::new(SimulationError::NewtonStagnation("residual".into()))
            .context("solver");
        assert!(SimulationError::retryable(&error));
        assert!(!SimulationError::retryable(&anyhow::anyhow!(
            "NEWTON_STAGNATION: message"
        )));
        assert!(!SimulationError::retryable(
            &SimulationError::Cancelled.into()
        ));
    }
}
