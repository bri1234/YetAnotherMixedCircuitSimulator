//! Incremental CSV and metadata I/O for result directories.
use super::{Curve, Data, Lane};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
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
    lanes: HashMap<String, (usize, usize)>,
    last_event: Option<(f64, u64, usize)>,
    analog_header: String,
}

/// Append only newline-terminated rows up to the published watermark.
fn rows(
    path: PathBuf,
    offset: &mut u64,
    header: &str,
    last: Option<f64>,
    live: bool,
    mut append: impl FnMut(f64, std::str::Split<'_, char>) -> Result<()>,
) -> Result<()> {
    let mut input = BufReader::new(File::open(path)?);
    let mut line = String::new();
    if *offset == 0 {
        let size = input.read_line(&mut line)?;
        ensure!(
            line.trim_end_matches(['\r', '\n']) == header,
            "unknown_format"
        );
        *offset = size as u64;
    } else {
        ensure!(
            input.get_ref().metadata()?.len() >= *offset,
            "unknown_format"
        );
        input.seek(SeekFrom::Start(*offset))?;
    }
    let Some(last) = last else { return Ok(()) };
    loop {
        line.clear();
        let size = input.read_line(&mut line)?;
        if size == 0 || (live && !line.ends_with('\n')) {
            break;
        }
        let mut cells = line.trim_end_matches(['\r', '\n']).split(',');
        let t = cells
            .next()
            .context("missing_time")?
            .parse::<f64>()
            .context("invalid_time")?;
        ensure!(t.is_finite() && t >= 0., "invalid_time");
        if t > last {
            ensure!(live, "invalid_time");
            break;
        }
        append(t, cells)?;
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
            ensure!(
                m["analog"].is_array() && m["digital"].is_array(),
                "unknown_format"
            );
            let mut names = HashSet::new();
            self.reader.analog_header = "time_s".into();
            for c in list(&m["analog"]) {
                let name = text(&c["signal"]);
                ensure!(!name.is_empty() && names.insert(name), "invalid_analog");
                self.reader.analog_header.push(',');
                self.reader.analog_header.push_str(name);
            }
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
                let width = m["digital"][index]["width"]
                    .as_u64()
                    .filter(|w| *w > 0)
                    .context("invalid_digital")?;
                ensure!(
                    !lane.name.is_empty()
                        && self
                            .reader
                            .lanes
                            .insert(lane.name.clone(), (index, usize::try_from(width)?))
                            .is_none(),
                    "invalid_digital"
                );
            }
        } else {
            ensure!(
                m["analog"] == self.meta["analog"] && m["digital"] == self.meta["digital"],
                "unknown_format"
            );
        }
        let last = m["last_time_s"].as_f64();
        ensure!(
            last.is_some_and(|t| t >= self.last())
                || (m["last_time_s"].is_null() && self.meta["last_time_s"].is_null()),
            "invalid_time"
        );
        self.append_rows(last, list(&m["analog"]).count(), m["status"] == "running")?;
        self.meta = m;
        if self.meta["status"] != "running" {
            self.stats = read(&self.dir, "statistics.json").unwrap_or_default();
            self.diagnostics = read(&self.dir, "diagnostics.json").unwrap_or_default();
        }
        Ok(())
    }

    /// Roll back only appended rows on a read error. Never clone the sample history.
    fn append_rows(&mut self, last: Option<f64>, count: usize, live: bool) -> Result<()> {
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
        if let Err(error) = self.read_rows(last, count, live) {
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
    fn read_rows(&mut self, last: Option<f64>, count: usize, live: bool) -> Result<()> {
        let mut values = Vec::with_capacity(count);
        let mut previous = self
            .analog
            .first()
            .and_then(|c| c.points.last())
            .map(|p| p[0]);
        rows(
            self.dir.join("analog.csv"),
            &mut self.reader.analog,
            &self.reader.analog_header,
            last,
            live,
            |t, cells| {
                // Validate the entire row before touching a single trace.
                ensure!(
                    count > 0 && previous.is_none_or(|t0| t >= t0),
                    "invalid_time"
                );
                previous = Some(t);
                values.clear();
                for cell in cells {
                    let v = cell.parse::<f64>().context("invalid_sample")?;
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
        let mut event = self.reader.last_event;
        rows(
            self.dir.join("digital.csv"),
            &mut self.reader.digital,
            "time_s,delta,signal,value",
            last,
            live,
            |t, mut cells| {
                let delta = cells
                    .next()
                    .context("invalid_digital")?
                    .parse()
                    .context("invalid_digital")?;
                let name = cells.next().context("invalid_digital")?;
                let word = cells.next().context("invalid_digital")?;
                ensure!(cells.next().is_none(), "invalid_digital");
                let &(index, width) = self.reader.lanes.get(name).context("unknown_signal")?;
                ensure!(
                    word.len() == width
                        && word.bytes().all(|b| matches!(b, b'0' | b'1' | b'X' | b'Z')),
                    "invalid_digital"
                );
                let key = (t, delta, index);
                ensure!(event.is_none_or(|prev| prev < key), "invalid_digital");
                event = Some(key);
                self.digital[index].events.push((t, delta, word.into()));
                Ok(())
            },
        )?;
        self.reader.last_event = event;
        Ok(())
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
                    "analog":[],"digital":[{"signal":"b","width":1},{"signal":"a","width":1}]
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

    /// Never label an analog sample using the wrong metadata or interpolate out of order.
    #[test]
    fn verify_csv_columns_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        fs::write(
            file("metadata.json"),
            json!({"schema_version":1,"stop_s":2.,"last_time_s":2.,"status":"completed",
            "analog":[{"signal":"V(a)","unit":"V"},{"signal":"I(R.p)","unit":"A"}],
            "digital":[{"signal":"x","width":2},{"signal":"y","width":1}]})
            .to_string(),
        )
        .unwrap();
        let analog = "time_s,V(a),I(R.p)\r\n0,1,2\n0,2,3\n";
        let digital = "time_s,delta,signal,value\n0,0,x,XZ\n0,0,y,1\n";
        let open = |a: &str, d: &str| {
            fs::write(file("analog.csv"), a).unwrap();
            fs::write(file("digital.csv"), d).unwrap();
            Data::open(dir.path())
        };
        assert!(open(analog, digital).is_ok());
        assert!(open("time_s,I(R.p),V(a)\n0,2,1\n", digital).is_err());
        assert!(open(&format!("{analog}2,1,2\n1,2,4\n"), digital).is_err());
        assert!(open(analog, "time_s,signal,delta,value\n").is_err());
        for row in [
            "1,0,x,1",
            "1,0,x,12",
            "0,0,x,00",
            "0,0,y,0",
            "1,2,x,00\n1,1,y,1",
            "2,0,x,00\n1,0,y,0",
        ] {
            assert!(open(analog, &format!("{digital}{row}\n")).is_err(), "{row}");
        }
    }
}
