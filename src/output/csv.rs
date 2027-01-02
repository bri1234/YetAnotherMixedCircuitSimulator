//! Write accepted samples and stage digital events until the time step commits.
use anyhow::{Result, ensure};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

/// The analog and digital streams share one publication boundary.
pub(super) struct Csv {
    analog: BufWriter<File>,
    digital: BufWriter<File>,
    staged_events: Vec<u8>,
    pub(super) last_sample: Option<f64>,
}

impl Csv {
    /// Write both headers in the same channel order as the metadata.
    pub(super) fn create(dir: &Path, names: &[String]) -> Result<Self> {
        let mut analog = BufWriter::new(File::create_new(dir.join("analog.csv"))?);
        let mut digital = BufWriter::new(File::create_new(dir.join("digital.csv"))?);
        write!(analog, "time_s")?;
        for name in names {
            write!(analog, ",{name}")?
        }
        writeln!(analog)?;
        writeln!(digital, "time_s,delta,signal,value")?;
        Ok(Self {
            analog,
            digital,
            staged_events: Vec::new(),
            last_sample: None,
        })
    }

    /// Write one retained row to the CSV stream.
    pub(super) fn write_row(&mut self, t: f64, values: &[f64]) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        ensure!(
            values.iter().all(|v| v.is_finite()),
            crate::SimulationError::Nonfinite("invalid sample".into())
        );
        self.last_sample = Some(t);
        write!(self.analog, "{t}")?;
        for v in values {
            write!(self.analog, ",{v}")?
        }
        writeln!(self.analog)?;
        Ok(())
    }
    /// Serialize an initial logic value or change.
    pub(super) fn event(&mut self, t: f64, delta: u64, name: &str, value: &str) -> Result<()> {
        writeln!(self.staged_events, "{t},{delta},{name},{value}")?;
        Ok(())
    }

    /// Append digital changes only after all delta cycles have succeeded.
    pub(super) fn commit(&mut self) -> Result<()> {
        self.digital.write_all(&self.staged_events)?;
        self.staged_events.clear();
        Ok(())
    }

    /// Make both accepted streams visible without publishing staged events.
    pub(super) fn flush(&mut self) -> Result<()> {
        self.analog.flush()?;
        self.digital.flush()?;
        Ok(())
    }
}
