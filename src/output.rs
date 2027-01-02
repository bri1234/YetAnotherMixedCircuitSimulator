//! Streaming writer for accepted states and solver diagnostics.
use crate::{Quantity, input::Job};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};

/// Counters include rejected trials but never count internal half steps as accepted.
#[derive(Default)]
pub struct Stats {
    pub accepted: u64,
    pub rejected: u64,
    pub iterations: u64,
    pub failures: u64,
    pub events: u64,
    min: Option<f64>,
    max: Option<f64>,
}
impl Stats {
    /// Record a successful outer step in seconds.
    pub fn accept(&mut self, h: f64) {
        self.accepted += 1;
        self.min = Some(self.min.unwrap_or(h).min(h));
        self.max = Some(self.max.unwrap_or(h).max(h));
    }
}
/// Atomic replacement keeps the last complete status visible to readers.
fn save(dir: &Path, name: &str, v: &Value) -> Result<()> {
    let path = dir.join(name);
    let temp = path.with_extension("tmp");
    fs::write(&temp, serde_json::to_vec_pretty(v)?)?;
    fs::rename(temp, path)?;
    Ok(())
}
/// Result sink and mutable progress state for a single run.
pub struct Output {
    dir: PathBuf,
    meta: Value,
    start: Instant,
    analog: BufWriter<File>,
    digital: BufWriter<File>,
    log: File,
    pub stats: Stats,
    pub time: Option<f64>,
    pub diagnostics: Vec<Value>,
    pending: usize,
    staged_events: Vec<u8>,
    ranges: std::collections::BTreeMap<String, (f64, usize, f64, f64)>,
    threshold_fallbacks: std::collections::BTreeMap<&'static str, (f64, u64)>,
    last_sample: Option<f64>,
    pub off_grid: Option<(f64, Vec<f64>)>,
    pub attempt_time: Option<f64>,
    components: Vec<(String, Vec<String>)>,
    compressor: Option<Compression>,
}
impl Output {
    /// Create the output set only in an empty directory.
    pub fn create(job: &Job, dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        ensure!(
            fs::read_dir(dir)?.next().is_none(),
            "output folder is not empty"
        );
        let mut analog = BufWriter::new(File::create_new(dir.join("analog.csv"))?);
        let mut digital = BufWriter::new(File::create_new(dir.join("digital.csv"))?);
        write!(analog, "time_s")?;
        for name in &job.analog {
            write!(analog, ",{name}")?
        }
        writeln!(analog)?;
        writeln!(digital, "time_s,delta,signal,value")?;
        let mut log = File::create_new(dir.join("simulation.log"))?;
        writeln!(log, "Started {}", job.file.display())?;
        for (name, domain) in job.domains()? {
            writeln!(log, "Net {name}: {domain}")?;
        }
        let o = &job.spec["output"];
        let meta = json!({"schema_version":1,"simulator":concat!("yacs ",env!("CARGO_PKG_VERSION")),"status":"running",
 "simulation":pathdiff::diff_paths(&job.file,dir.canonicalize()?).unwrap_or(job.file.clone()),"circuit":pathdiff::diff_paths(&job.circuit_file,dir.canonicalize()?).unwrap_or(job.circuit_file.clone()),"method":job.spec["analysis"]["method"],"stop_s":job.stop,
 "last_time_s":null,"sampling":o["sampling"],"statistics":o["statistics"]!=false,"diagnostics":o["diagnostics"]!=false,
 "analog":job.analog.iter().map(|s|json!({"signal":s,"unit":Quantity::from_signal(s).unit()})).collect::<Vec<_>>(),
 "digital":job.digital.iter().map(|s|json!({"signal":s,"width":crate::logic::width(s)})).collect::<Vec<_>>()});
        let mut out = Self {
            dir: dir.into(),
            meta,
            start: Instant::now(),
            analog,
            digital,
            log,
            stats: Stats::default(),
            time: None,
            diagnostics: vec![],
            pending: 0,
            staged_events: Vec::new(),
            ranges: Default::default(),
            threshold_fallbacks: Default::default(),
            last_sample: None,
            off_grid: None,
            attempt_time: None,
            components: crate::input::list(&job.circuit["components"])
                .map(|c| {
                    (
                        crate::input::text(&c["id"]).to_string(),
                        c["pins"]
                            .as_object()
                            .into_iter()
                            .flat_map(|m| m.values())
                            .map(|v| crate::input::text(v).to_string())
                            .collect(),
                    )
                })
                .collect(),
            compressor: if o["sampling"] == "compressed" {
                Some(Compression::new(job)?)
            } else {
                None
            },
        };
        out.flush()?;
        Ok(out)
    }
    /// Flush both streams before advancing the metadata watermark.
    pub fn flush(&mut self) -> Result<()> {
        self.corner()?;
        self.analog.flush()?;
        self.digital.flush()?;
        self.pending = 0;
        self.meta["last_time_s"] = json!(self.time);
        save(&self.dir, "metadata.json", &self.meta)
    }
    /// Bound diagnostic storage even if many transitions need endpoint sampling.
    pub(crate) fn threshold_fallback(&mut self, time: f64, reason: &'static str) {
        self.threshold_fallbacks
            .entry(reason)
            .or_insert((time, 0))
            .1 += 1;
    }

    /// Count out-of-range voltages only on accepted states.
    pub fn extrapolation(&mut self, part: &str, u: f64) {
        let e = self
            .ranges
            .entry(part.to_string())
            .or_insert((self.time.unwrap_or(0.), 0, u, u));
        e.1 += 1;
        e.2 = e.2.min(u);
        e.3 = e.3.max(u);
    }
    /// Serialize an accepted analog sample in SI units.
    pub fn sample(&mut self, t: f64, values: &[f64]) -> Result<()> {
        if let Some(c) = &mut self.compressor {
            if let Some((t, row)) = c.push(t, values) {
                self.write_row(t, &row)?;
            }
            return Ok(());
        }
        self.write_row(t, values)
    }
    /// Keep the last accepted sample before a source or switch discontinuity.
    pub fn corner(&mut self) -> Result<()> {
        if let Some(c) = &mut self.compressor {
            let last = c.last.take();
            c.anchor = None;
            if let Some((t, row)) = last {
                self.write_row(t, &row)?
            }
        }
        Ok(())
    }
    /// Write one retained row to the CSV stream.
    fn write_row(&mut self, t: f64, values: &[f64]) -> Result<()> {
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
    pub fn event(&mut self, t: f64, delta: u64, name: &str, value: &str) -> Result<()> {
        writeln!(self.staged_events, "{t},{delta},{name},{value}")?;
        Ok(())
    }
    /// Advance the watermark only after processing all signals at this time.
    pub fn commit(&mut self, t: f64) -> Result<()> {
        self.digital.write_all(&self.staged_events)?;
        self.staged_events.clear();
        self.time = Some(t);
        self.pending += 1;
        if self.pending >= 256 {
            self.flush()?
        }
        Ok(())
    }
    /// Publish final status after closing the logical result streams.
    pub fn finish(mut self, result: &Result<()>) -> Result<()> {
        let status = match result {
            Ok(()) => "completed",
            Err(err) => {
                if let Some((t, values)) = self.off_grid.take()
                    && self.time == Some(t)
                    && self.last_sample != Some(t)
                {
                    self.write_row(t, &values)?;
                }
                let msg = format!("{err:#}");
                let failure = err.downcast_ref::<crate::SimulationError>();
                let code = failure.map_or("SIMULATION_ERROR", crate::SimulationError::code);
                writeln!(self.log, "{msg}")?;
                let tokens: std::collections::BTreeSet<_> = msg
                    .split(|c: char| !c.is_ascii_alphanumeric() && !"_-[]".contains(c))
                    .collect();
                let mut components = Vec::new();
                let mut nodes = std::collections::BTreeSet::new();
                for (id, pins) in &self.components {
                    let mut relevant = tokens.contains(id.as_str());
                    for pin in pins {
                        if pin != "0" && tokens.contains(pin.as_str()) {
                            nodes.insert(pin);
                            relevant = true;
                        }
                    }
                    if relevant {
                        components.push(id);
                    }
                }
                let when = if matches!(
                    failure,
                    Some(
                        crate::SimulationError::Cancelled
                            | crate::SimulationError::BudgetExceeded(_)
                    )
                ) {
                    self.time
                } else {
                    self.attempt_time.or(self.time)
                };
                self.diagnostics.push(json!({"severity":"error","code":code,"time_s":when,"message":msg,"action":"abort","components":components,"nodes":nodes}));
                if matches!(failure, Some(crate::SimulationError::Cancelled)) {
                    "cancelled"
                } else {
                    "failed"
                }
            }
        };
        self.flush()?;
        if self.meta["statistics"] == true {
            let s = &self.stats;
            save(
                &self.dir,
                "statistics.json",
                &json!({"schema_version":1,"status":status,"simulated_time_s":self.time,
 "runtime_s":self.start.elapsed().as_secs_f64(),"accepted_steps":s.accepted,"rejected_steps":s.rejected,
 "newton_iterations":s.iterations,"minimum_step_s":s.min,"maximum_step_s":s.max,"digital_events":s.events,"convergence_failures":s.failures}),
            )?;
        }
        for (part, (first, count, low, high)) in &self.ranges {
            let id = part.split('.').next().unwrap_or(part);
            self.diagnostics.push(
                json!({"severity":"warning","code":"EXTRAPOLATION","time_s":first,
                "message":format!("{part}: {count} extrapolations, {low} to {high} V"),
                "components":[id],"nodes":[],"action":"tangent"}),
            );
        }
        for (reason, (first, count)) in self.threshold_fallbacks {
            let msg = format!(
                "Sampled logic at the accepted step endpoint {count} time(s) ({reason}). Edge timing may be less precise."
            );
            writeln!(self.log, "THRESHOLD_FALLBACK at {first} s: {msg}")?;
            self.diagnostics.push(json!({"severity":"warning","code":"THRESHOLD_FALLBACK",
                "time_s":first, "message":msg, "components":[], "nodes":[], "action":"sample endpoint"}));
        }
        if self.meta["diagnostics"] == true {
            save(
                &self.dir,
                "diagnostics.json",
                &json!({"schema_version":1,"entries":self.diagnostics}),
            )?;
        }
        writeln!(self.log, "{status} at {:?} s", self.time)?;
        self.meta["status"] = json!(status);
        save(&self.dir, "metadata.json", &self.meta)
    }
}
/// Streaming slope bounds from the most recent emitted point.
struct Compression {
    tolerance: Vec<f64>,
    bounds: Vec<(f64, f64)>,
    anchor: Option<(f64, Vec<f64>)>,
    last: Option<(f64, Vec<f64>)>,
}
impl Compression {
    /// Derive absolute bounds for each requested unit.
    fn new(job: &Job) -> Result<Self> {
        let o = &job.spec["output"];
        let volts = crate::input::positive(&o["voltage_error"], "V")?;
        let amps = crate::input::positive(&o["current_error"], "A")?;
        Ok(Self {
            tolerance: job
                .analog
                .iter()
                .map(|s| {
                    if Quantity::from_signal(s) == Quantity::Voltage {
                        volts
                    } else {
                        amps
                    }
                })
                .collect(),
            bounds: vec![(f64::NEG_INFINITY, f64::INFINITY); job.analog.len()],
            anchor: None,
            last: None,
        })
    }
    /// Retain the previous row when a new endpoint leaves any feasible slope interval.
    fn push(&mut self, t: f64, row: &[f64]) -> Option<(f64, Vec<f64>)> {
        let Some((base, start)) = &self.anchor else {
            self.bounds.fill((f64::NEG_INFINITY, f64::INFINITY));
            self.anchor = Some((t, row.to_vec()));
            return self.anchor.clone();
        };
        let keep = row
            .iter()
            .zip(start)
            .zip(&self.bounds)
            .any(|((&v, &x), &(lo, hi))| {
                let slope = (v - x) / (t - base);
                slope < lo || slope > hi
            });
        let emitted = if keep {
            self.anchor = self.last.take();
            self.bounds.fill((f64::NEG_INFINITY, f64::INFINITY));
            self.anchor.clone()
        } else {
            None
        };
        let (base, start) = self.anchor.as_ref().unwrap();
        for (i, &v) in row.iter().enumerate() {
            let diff = v - start[i];
            let e = self.tolerance[i];
            let (lo, hi) = &mut self.bounds[i];
            *lo = lo.max((diff - e) / (t - base));
            *hi = hi.min((diff + e) / (t - base));
        }
        self.last = Some((t, row.to_vec()));
        emitted
    }
}
