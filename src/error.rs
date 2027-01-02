//! Runtime failures keep their identity through anyhow context and formatting.
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

/// Circuit identifiers are kept separate from human-readable messages.
#[derive(Debug, Default)]
pub(crate) enum Location {
    #[default]
    Unspecified,
    Node(String),
    Branches(BTreeMap<String, BTreeSet<String>>),
}

impl Location {
    /// Group internal branches by component and retain their physical pin candidates.
    fn branches(names: impl IntoIterator<Item = String>) -> Self {
        let mut parts = BTreeMap::<String, BTreeSet<String>>::new();
        for name in names {
            let mut fields = name.split('.');
            let pins = parts.entry(fields.next().unwrap().to_owned()).or_default();
            if let Some(pin) = fields.next() {
                pins.insert(pin.to_owned());
            }
        }
        Self::Branches(parts)
    }
}

/// An optional exact failure time can differ from the requested outer step end.
#[derive(Debug, Default)]
pub struct FailureDetail {
    pub message: String,
    pub(crate) location: Location,
    pub time_s: Option<f64>,
}

impl From<String> for FailureDetail {
    /// Construct a failure without an associated circuit element.
    fn from(message: String) -> Self {
        Self {
            message,
            ..Self::default()
        }
    }
}

impl From<&str> for FailureDetail {
    /// Accept static diagnostics without allocating at the call site.
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl FailureDetail {
    /// Map an exact matrix identifier to a node or a device's internal branch.
    pub(crate) fn unknown(message: String, name: &str, time_s: Option<f64>) -> Self {
        let branch = name
            .strip_prefix("I(")
            .or_else(|| name.strip_prefix("pole("))
            .and_then(|s| s.strip_suffix(')'));
        let location = match branch {
            Some(id) => Location::branches([id.to_owned()]),
            None => Location::Node(name.to_owned()),
        };
        Self {
            message,
            location,
            time_s,
        }
    }

    /// Retain the aliases involved in a digital or mixed-signal failure.
    pub(crate) fn pins(message: String, pins: Vec<String>, time: f64) -> Self {
        Self {
            message,
            location: Location::branches(pins),
            time_s: Some(time),
        }
    }
}

/// The solver makes decisions on variants. Only the output boundary needs codes.
#[derive(Debug)]
pub enum SimulationError {
    Cancelled,
    NewtonStagnation(FailureDetail),
    SingularMatrix(FailureDetail),
    Nonfinite(FailureDetail),
    DeltaLimit(FailureDetail),
    UnknownDriver(FailureDetail),
    BudgetExceeded(FailureDetail),
    StepUnderflow(FailureDetail),
    TimeError(FailureDetail),
    NoProgress(FailureDetail),
}

impl SimulationError {
    /// Keep diagnostic codes independent of the surrounding message or context.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Cancelled => "CANCELLED",
            Self::NewtonStagnation(_) => "NEWTON_STAGNATION",
            Self::SingularMatrix(_) => "SINGULAR_MATRIX",
            Self::Nonfinite(_) => "NONFINITE",
            Self::DeltaLimit(_) => "DELTA_LIMIT",
            Self::UnknownDriver(_) => "UNKNOWN_DRIVER",
            Self::BudgetExceeded(_) => "BUDGET_EXCEEDED",
            Self::StepUnderflow(_) => "STEP_UNDERFLOW",
            Self::TimeError(_) => "TIME_ERROR",
            Self::NoProgress(_) => "NO_PROGRESS",
        }
    }

    /// Cancellation is a control request without a failing circuit element.
    pub(crate) fn detail(&self) -> Option<&FailureDetail> {
        match self {
            Self::Cancelled => None,
            Self::NewtonStagnation(d)
            | Self::SingularMatrix(d)
            | Self::Nonfinite(d)
            | Self::DeltaLimit(d)
            | Self::UnknownDriver(d)
            | Self::BudgetExceeded(d)
            | Self::StepUnderflow(d)
            | Self::TimeError(d)
            | Self::NoProgress(d) => Some(d),
        }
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
        let message = self.detail().map_or("interrupted", |d| d.message.as_str());
        write!(f, "{}: {message}", self.code())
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
