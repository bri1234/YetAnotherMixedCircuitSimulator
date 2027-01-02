//! Stable input error categories and source locations shared by importers and the desktop.
use std::fmt;

/// The UI selects localized advice independently of diagnostic wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Model,
    Pins,
    SampleLimit,
    Step,
    Channel,
    Destination,
    Ground,
    EmptyCircuit,
    Labels,
    Symbol,
    Terminal,
    Unsupported,
    Duplicate,
    MissingModel,
    Initial,
    Syntax,
}

/// Diagnostic detail remains available verbatim in CLI output and the details panel.
#[derive(Debug)]
pub struct InputIssue {
    pub kind: InputKind,
    detail: String,
}

impl InputKind {
    /// Preserve the underlying detail while adding a machine-readable category.
    pub(crate) fn detail(self, detail: impl Into<String>) -> InputIssue {
        InputIssue {
            kind: self,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for InputIssue {
    /// Keep diagnostic output compatible with the original command line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}
impl std::error::Error for InputIssue {}

/// Preserve card text and line number through additional path and parser context.
#[derive(Clone, Debug)]
pub struct SourceLine {
    pub ltspice: bool,
    pub number: usize,
    pub card: String,
}

impl SourceLine {
    /// Associate a record with its originating LTspice sheet.
    pub(crate) fn lt(number: usize, card: impl Into<String>) -> Self {
        Self {
            ltspice: true,
            number,
            card: card.into(),
        }
    }

    /// Keep both the input category and the exact record as downcastable context.
    pub(crate) fn issue(self, kind: InputKind, detail: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(kind.detail(detail)).context(self)
    }
}

impl fmt::Display for SourceLine {
    /// Format the original CLI prefix.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let format = if self.ltspice { "LTspice" } else { "SPICE" };
        write!(f, "{format} line {} ({})", self.number, self.card)
    }
}
