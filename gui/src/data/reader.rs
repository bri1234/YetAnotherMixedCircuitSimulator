//! Incremental CSV and metadata I/O for result directories.
use super::{Curve, Data, Lane};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use yacs::input::{list, text};

/// Raw lane indices remain stable because display buses are appended after raw data.
#[derive(Default)]
pub(super) struct Reader {
    analog: u64,
    digital: u64,
    lanes: HashMap<String, usize>,
}

/// Append only newline-terminated rows up to the published watermark.
fn rows(
    path: PathBuf,
    offset: &mut u64,
    last: f64,
    mut append: impl FnMut(f64, std::str::Split<'_, char>) -> Result<()>,
) -> Result<()> {
    let mut input = BufReader::new(File::open(path)?);
    input.seek(SeekFrom::Start(*offset))?;
    let mut line = String::new();
    loop {
        line.clear();
        let size = input.read_line(&mut line)?;
        if !line.ends_with('\n') {
            break;
        }
        if *offset != 0 {
            let mut cells = line.trim_end().split(',');
            let t = cells.next().context("missing_time")?.parse::<f64>()?;
            if t > last {
                break;
            }
            ensure!(t.is_finite() && t >= 0., "invalid_time");
            append(t, cells)?;
        }
        *offset += size as u64;
    }
    Ok(())
}
impl Data {
    /// Read channel descriptors before consuming the corresponding samples.
    pub fn open(dir: &Path) -> Result<Self> {
        let mut data = Self {
            dir: dir.into(),
            ..Default::default()
        };
        data.refresh()?;
        Ok(data)
    }
    /// Consume new rows once, preserving user selections across live updates.
    pub fn refresh(&mut self) -> Result<()> {
        /// Read one complete JSON document from the result directory.
        fn read(dir: &Path, name: &str) -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(dir.join(name))?)?)
        }
        let m = read(&self.dir, "metadata.json")?;
        ensure!(
            m["schema_version"] == 1 && m["stop_s"].as_f64().is_some_and(|t| t > 0.),
            "unknown_format"
        );
        if self.meta.is_null() {
            self.analog = list(&m["analog"])
                .map(|c| {
                    Ok(Curve {
                        name: text(&c["signal"]).into(),
                        quantity: yacs::Quantity::from_unit(text(&c["unit"]))
                            .context("unknown_format")?,
                        visible: true,
                        ..Default::default()
                    })
                })
                .collect::<Result<_>>()?;
            self.digital = list(&m["digital"])
                .map(|c| Lane {
                    name: text(&c["signal"]).into(),
                    visible: true,
                    ..Default::default()
                })
                .collect();
            for (index, lane) in self.digital.iter().enumerate() {
                ensure!(
                    self.reader.lanes.insert(lane.name.clone(), index).is_none(),
                    "invalid_digital"
                );
            }
        } else {
            ensure!(
                m["analog"] == self.meta["analog"] && m["digital"] == self.meta["digital"],
                "unknown_format"
            );
        }
        if let Some(last) = m["last_time_s"].as_f64() {
            self.append_rows(last, list(&m["analog"]).count())?;
        }
        self.meta = m;
        if self.meta["status"] != "running" {
            self.stats = read(&self.dir, "statistics.json").unwrap_or_default();
            self.diagnostics = read(&self.dir, "diagnostics.json").unwrap_or_default();
        }
        Ok(())
    }

    /// Roll back only appended rows on a read error. Never clone the sample history.
    fn append_rows(&mut self, last: f64, count: usize) -> Result<()> {
        let offsets = (self.reader.analog, self.reader.digital);
        let points = self
            .analog
            .iter()
            .take(count)
            .map(|c| c.points.len())
            .collect::<Vec<_>>();
        let events = self
            .digital
            .iter()
            .take(self.reader.lanes.len())
            .map(|c| c.events.len())
            .collect::<Vec<_>>();
        if let Err(error) = self.read_rows(last, count) {
            (self.reader.analog, self.reader.digital) = offsets;
            for (c, len) in self.analog.iter_mut().zip(points) {
                c.points.truncate(len);
            }
            for (c, len) in self.digital.iter_mut().zip(events) {
                c.events.truncate(len);
            }
            return Err(error);
        }
        self.derive();
        self.refresh_buses();
        Ok(())
    }

    /// Read raw rows only. Derived curves wait until both streams have succeeded.
    fn read_rows(&mut self, last: f64, count: usize) -> Result<()> {
        let mut values = Vec::with_capacity(count);
        rows(
            self.dir.join("analog.csv"),
            &mut self.reader.analog,
            last,
            |t, cells| {
                // Validate the entire row before touching a single trace.
                values.clear();
                for cell in cells {
                    let v = cell.parse::<f64>()?;
                    ensure!(v.is_finite(), "invalid_sample");
                    values.push(v);
                }
                ensure!(values.len() == count, "invalid_analog");
                for (c, &v) in self.analog.iter_mut().zip(&values) {
                    c.points.push([t, v]);
                }
                Ok(())
            },
        )?;
        rows(
            self.dir.join("digital.csv"),
            &mut self.reader.digital,
            last,
            |t, mut cells| {
                let delta = cells.next().context("invalid_digital")?.parse()?;
                let name = cells.next().context("invalid_digital")?;
                let word = cells.next().context("invalid_digital")?;
                ensure!(cells.next().is_none(), "invalid_digital");
                let &index = self.reader.lanes.get(name).context("unknown_signal")?;
                self.digital[index].events.push((t, delta, word.into()));
                Ok(())
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    /// A partial row must be retried exactly once when its time becomes visible.
    #[test]
    fn indexed_live_rows() {
        let dir = tempfile::tempdir().unwrap();
        let publish = |last| {
            fs::write(
                dir.path().join("metadata.json"),
                json!({
                    "schema_version":1,"stop_s":2.,"last_time_s":last,"status":"running",
                    "analog":[],"digital":[{"signal":"b"},{"signal":"a"}]
                })
                .to_string(),
            )
            .unwrap()
        };
        publish(0.);
        fs::write(dir.path().join("analog.csv"), "time_s\n").unwrap();
        let mut f = File::create(dir.path().join("digital.csv")).unwrap();
        write!(f, "time_s,delta,signal,value\n0,0,a,1\n1,0,b,0\n1,1,a,").unwrap();
        let mut data = Data::open(dir.path()).unwrap();
        assert_eq!(data.digital[1].events.len(), 1);
        assert!(data.digital[0].events.is_empty());
        publish(1.);
        data.refresh().unwrap();
        assert_eq!(data.digital[0].events.len(), 1);
        assert_eq!(data.digital[1].events.len(), 1);
        writeln!(f, "0").unwrap();
        data.refresh().unwrap();
        data.refresh().unwrap();
        assert_eq!(
            data.digital[1].events,
            [(0., 0, "1".into()), (1., 1, "0".into())]
        );
        let offset = f.metadata().unwrap().len();
        publish(2.);
        writeln!(f, "2,0,a,1\n2,1,missing,0").unwrap();
        assert_eq!(data.refresh().unwrap_err().to_string(), "unknown_signal");
        assert_eq!(data.last(), 1.);
        assert_eq!(data.digital[1].events.len(), 2);
        f.set_len(offset).unwrap();
        drop(f);
        writeln!(
            std::fs::OpenOptions::new()
                .append(true)
                .open(dir.path().join("digital.csv"))
                .unwrap(),
            "2,0,a,1"
        )
        .unwrap();
        data.refresh().unwrap();
        assert_eq!(data.digital[1].events.len(), 3);
    }
}
