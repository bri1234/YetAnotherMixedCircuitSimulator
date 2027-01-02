//! End-to-end tests for streamed output and failure semantics.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use yacs::input::Job;
/// Load one published project from the workspace.
fn project(name: &str) -> Job {
    Job::load(Path::new(&format!("examples/{name}/simulation.yacs_sim"))).unwrap()
}
#[test]
fn input_types_require_their_own_extensions() {
    let dir = tempfile::tempdir().unwrap();
    for (source, old, kind) in [
        ("rc/simulation.yacs_sim", "simulation.json", "simulation"),
        ("rc/circuit.yacs_ckt", "circuit.json", "circuit"),
        ("models/analog.yacs_lib", "analog.json", "model"),
        ("models/digital.yacs_lib_toml", "digital.toml", "model"),
    ] {
        let source = Path::new("examples").join(source);
        let renamed = dir.path().join(old);
        fs::copy(&source, &renamed).unwrap();
        yacs::input::read(&source, kind).unwrap();
        assert!(yacs::input::read(&renamed, kind).is_err());
    }
}

/// Isolate each test output under the ignored build directory.
fn execute(job: &Job, success: bool) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = PathBuf::from(format!(
        "target/check-{}-{serial}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let result = yacs::run(job, &path, &AtomicBool::new(false));
    assert_eq!(result.is_ok(), success, "{result:?}");
    path
}
/// Read a structured result and validate it against its public schema.
fn report(dir: &Path, key: &str) -> Value {
    let v = serde_json::from_slice(&fs::read(dir.join(format!("{key}.json"))).unwrap()).unwrap();
    let schema =
        serde_json::from_slice(&fs::read(format!("schemas/{key}.schema.json")).unwrap()).unwrap();
    jsonschema::validate(&schema, &v).unwrap();
    v
}
/// Read the analog trace as SI values.
fn samples(dir: &Path) -> Vec<Vec<f64>> {
    fs::read_to_string(dir.join("analog.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .map(|row| row.split(',').map(|x| x.parse().unwrap()).collect())
        .collect()
}
/// Compare an entire RC charge curve and verify that sampling is independent.
#[test]
fn charge() {
    let mut job = project("rc");
    let a = execute(&job, true);
    let rows = samples(&a);
    assert_eq!(rows.len(), 501);
    let error = rows
        .iter()
        .map(|r| (r[2] - 5. * (1. - (-1000. * r[0]).exp())).abs())
        .fold(0., f64::max);
    println!("Max RC error {error} V");
    assert!(error < 0.005);
    job.interval = None;
    let b = execute(&job, true);
    assert_eq!(
        report(&a, "statistics")["accepted_steps"],
        report(&b, "statistics")["accepted_steps"]
    );
}
/// Floating nodes must not be hidden with a silent shunt.
#[test]
fn floating() {
    let mut job = project("divider");
    job.circuit["ground"] = json!("unconnected");
    let dir = execute(&job, false);
    assert_eq!(report(&dir, "metadata")["status"], "failed");
    assert_eq!(
        report(&dir, "diagnostics")["entries"][0]["code"],
        "SINGULAR_MATRIX"
    );
}
/// A bounded failure must keep the last accepted state visible.
#[test]
fn budget() {
    let mut job = project("rc");
    job.spec["analysis"]["solver"]["max_steps"] = json!(1);
    let dir = execute(&job, false);
    assert_eq!(report(&dir, "metadata")["last_time_s"], 0.);
    assert_eq!(samples(&dir).len(), 1);
}
/// Exercise both the tabulated forward drop and a periodically recharged reservoir.
#[test]
fn diode_and_rectifier() {
    let mut job = project("diode-rc");
    let dir = execute(&job, true);
    let rows = samples(&dir);
    assert!((rows.last().unwrap()[2] - 0.58990).abs() < 1e-5);
    assert!(
        report(&dir, "statistics")["rejected_steps"]
            .as_u64()
            .unwrap()
            > 0
    );
    job.circuit["components"][0]["waveform"] = json!({"kind":"pulse","low":"0 V","high":"1 V","delay":"1 us","rise":"10 us","width":"0.4 ms","fall":"10 us","period":"1 ms"});
    job.circuit["components"][1]["pins"]["p"] = json!("out");
    job.circuit["components"][1]["pins"]["n"] = json!("0");
    job.circuit["components"][3]["pins"] = json!({"A":"in","K":"out"});
    let rows = samples(&execute(&job, true));
    assert_eq!(rows.last().unwrap()[0], 0.005);
    assert!(rows.iter().any(|r| r[2] > 0.39));
    assert!(rows.last().unwrap()[2] > 0.1);
}
/// Check inertial pulse filtering and a forced oscillation without elapsed time.
#[test]
fn logic_timing() {
    let mut job = project("digital");
    let path = execute(&job, true);
    let events = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert_eq!(events.lines().count(), 8);
    assert_eq!(report(&path, "statistics")["digital_events"], 4);
    job.circuit["components"][0]["events"][2][0] = json!("5.5 ns");
    let path = execute(&job, true);
    let events = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert_eq!(events.lines().filter(|l| l.contains(",y,")).count(), 1);
    job.circuit["components"][2]["pins"]["B"] = json!("y");
    job.lib["models"]["NAND_ideal"]["delay"] = json!({"low_to_high":"0 ns","high_to_low":"0 ns"});
    job.spec["analysis"]["solver"] = json!({"max_delta":10});
    let path = execute(&job, false);
    let last = report(&path, "metadata")["last_time_s"].as_f64().unwrap();
    let changes = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert!(
        changes
            .lines()
            .skip(1)
            .all(|s| s.split(',').next().unwrap().parse::<f64>().unwrap() <= last)
    );
    let diagnosis = &report(&path, "diagnostics")["entries"][0];
    assert_eq!(diagnosis["code"], "DELTA_LIMIT");
    assert_eq!(diagnosis["components"], json!(["U1"]));
    assert_eq!(diagnosis["nodes"], json!(["y"]));
    assert!(diagnosis.get("path").is_none());
    let log = fs::read_to_string(path.join("simulation.log")).unwrap();
    assert!(log.contains(r#""pins":["U1.B","U1.Y"]"#));
}
/// Assert edge localization, charging and finite rise time on the CMOS fixture.
#[test]
fn mixed_edges() {
    let job = project("mixed");
    let path = execute(&job, true);
    let changes = fs::read_to_string(path.join("digital.csv")).unwrap();
    let times: Vec<f64> = changes
        .lines()
        .skip(1)
        .map(|s| s.split(',').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(times.len(), 5);
    for (t, ns) in times.iter().zip([0., 16., 49., 96., 129.]) {
        assert!((t * 1e9 - ns).abs() < 0.001)
    }
    let rows = samples(&path);
    assert!(rows.iter().any(|r| r[2] < 0.1) && rows.iter().any(|r| r[2] > 4.9));
}
/// The TTL clock previously retriggered at 8.21112 us and forced a 1 fs step.
#[test]
fn counter_clock_edges_are_processed_once() {
    let mut job = project("counter");
    job.stop = 10e-6;
    job.digital.push("U1.CLK".into());
    let path = execute(&job, true);
    let stats = report(&path, "statistics");
    assert_eq!(stats["simulated_time_s"], job.stop);
    assert_eq!(stats["convergence_failures"], 0);
    assert_eq!(report(&path, "diagnostics")["entries"], json!([]));
    let trace = fs::read_to_string(path.join("digital.csv")).unwrap();
    let mut edges = 0;
    let mut toggles = 0;
    for row in trace.lines().skip(1) {
        let mut fields = row.split(',');
        let t: f64 = fields.next().unwrap().parse().unwrap();
        if t == 0. {
            continue;
        }
        let (ns, index) = match fields.nth(1).unwrap() {
            "U1.CLK" => {
                let i = edges;
                edges += 1;
                (
                    (i / 2) as f64 * 200. + if i % 2 == 0 { 11.12 } else { 96.88 },
                    i,
                )
            }
            "U1.Q0" => {
                // Reset masks the first rising edge. Q0 then follows after 8 ns.
                toggles += 1;
                (toggles as f64 * 200. + 19.12, toggles - 1)
            }
            _ => continue,
        };
        assert!((t - ns * 1e-9).abs() < 1e-15, "{row}");
        assert_eq!(
            fields.next().unwrap(),
            if index % 2 == 0 { "1" } else { "0" }
        );
    }
    assert_eq!((edges, toggles), (100, 49));
}

/// An edge 0.4 fs after the source breakpoint cannot be resolved at min_step.
#[test]
fn sub_minimum_edge_uses_valid_endpoint_and_warns() {
    let mut job = project("mixed");
    job.stop = 12e-9;
    job.lib["families"]["CMOS_demo_5V"]["input"]["threshold"] = json!("1 uV");
    job.digital = vec!["U1A.A".into()];
    let path = execute(&job, true);
    let trace = fs::read_to_string(path.join("digital.csv")).unwrap();
    let rows: Vec<_> = trace.lines().skip(1).collect();
    assert_eq!(rows.len(), 2, "{trace}");
    assert!(rows[0].ends_with(",U1A.A,0") && rows[1].ends_with(",U1A.A,1"));
    let t: f64 = rows[1].split(',').next().unwrap().parse().unwrap();
    assert!(t > 10e-9 + 1e-15 && t <= 11e-9);
    let diagnostics = report(&path, "diagnostics");
    let warning = &diagnostics["entries"][0];
    assert_eq!(warning["code"], "THRESHOLD_FALLBACK");
    assert_eq!(warning["severity"], "warning");
    assert!((warning["time_s"].as_f64().unwrap() - t).abs() < 1e-21);
    assert!(
        fs::read_to_string(path.join("simulation.log"))
            .unwrap()
            .contains("THRESHOLD_FALLBACK")
    );
}

/// A feedback oscillator needs an explicit capacitor initial condition.
#[test]
fn schmitt_feedback() {
    let mut job = project("mixed");
    let input = &mut job.lib["families"]["CMOS_demo_5V"]["input"];
    input["threshold"] = json!({"rising":"3 V","falling":"2 V"});
    job.circuit["components"][1] =
        json!({"id":"R1","kind":"resistor","value":"1 kOhm","pins":{"p":"out_n","n":"clk"}});
    job.circuit["components"][3]["pins"]["p"] = json!("clk");
    job.circuit["components"][3]["initial_voltage"] = json!("0 V");
    job.spec["analysis"]["initial"] = json!("specified");
    let path = execute(&job, true);
    let trace = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert!(trace.lines().count() >= 5, "{trace}");
}
/// Released open-collector pins require a pull-up to establish a DC level.
#[test]
fn open_collector() {
    let mut job = project("mixed");
    job.stop = 1e-9;
    let output = &mut job.lib["families"]["CMOS_demo_5V"]["output"];
    output["kind"] = json!("open_collector");
    output.as_object_mut().unwrap().remove("pull_up");
    job.circuit["components"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"Rp","kind":"resistor","value":"1 kOhm","pins":{"p":"v5","n":"out_n"}}));
    job.analog.pop();
    assert!((samples(&execute(&job, true))[0][2] - 5.).abs() < 1e-6);
}
/// Exercise both driver profiles and release a tristate output under load.
#[test]
fn pin_profiles() {
    let mut job = project("mixed");
    job.stop = 1e-9;
    let library: Value =
        serde_json::from_str(include_str!("../examples/models/families.yacs_lib")).unwrap();
    yacs::input::validate_schema("model", &library).unwrap();
    job.lib = library;
    job.lib["functions"] =
        toml::from_str::<Value>(include_str!("../examples/models/digital.yacs_lib_toml")).unwrap()
            ["functions"]
            .clone();
    job.circuit["components"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"R","kind":"resistor","value":"1 kOhm","pins":{"p":"out_n","n":"0"}}));
    job.circuit["components"][2]["model"] = json!("LS_NAND");
    let low = samples(&execute(&job, true))[0][2];
    job.circuit["components"][2]["model"] = json!("HC_NAND");
    let high = samples(&execute(&job, true))[0][2];
    assert!(high > low && low > 1.);
    job.circuit["components"][2]["model"] = json!("HC_TRI");
    let pins = &mut job.circuit["components"][2]["pins"];
    pins.as_object_mut().unwrap().remove("B");
    pins["OE_N"] = json!("v5");
    let z = samples(&execute(&job, true))[0][2];
    assert!(z.abs() < 1e-9);
}
/// Exercise the entire RC reset, binary counter, base drive and LED circuit.
#[test]
fn counter_led() {
    let path = execute(&project("counter"), true);
    let rows = samples(&path);
    assert_eq!(rows.last().unwrap()[0], 1e-6);
    let peak = rows.iter().map(|r| r[5]).fold(0., f64::max);
    assert!((0.005..0.008).contains(&peak));
    assert!(rows.last().unwrap()[5] < 1e-6);
    let digital = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert!(digital.lines().last().unwrap().ends_with("U1.Q2,1"));
    assert_eq!(
        digital.lines().filter(|l| l.ends_with("U1.Q0,1")).count(),
        2
    );
}
/// Independent gates share power pins but not input state.
#[test]
fn quad() {
    let path = execute(&project("quad"), true);
    let rows = samples(&path);
    assert!(rows[0][1] > 4.9 && rows.iter().any(|r| r[1] < 0.1));
    assert!(rows.iter().all(|r| r[2] < 0.01 && r[3] > 4.9 && r[4] > 4.9));
}
/// A positive differential input should drive a finite load towards VCC.
#[test]
fn comparator() {
    let mut job = project("counter");
    let parts = job.circuit["components"].as_array_mut().unwrap();
    parts.truncate(1);
    parts.push(
        json!({"id":"U","model":"CMP_demo","pins":{"P":"v5","N":"0","VCC":"v5","GND":"0","Y":"y"}}),
    );
    parts.push(json!({"id":"R","kind":"resistor","pins":{"p":"y","n":"0"},"value":"1 kOhm"}));
    job.digital.clear();
    job.analog = vec!["V(y)".to_string()];
    job.stop = 1e-8;
    let path = execute(&job, true);
    assert!((4.4..4.6).contains(&samples(&path)[0][1]));
}

/// Check variable-step BDF2 and the reconstruction envelope at every accepted point.
#[test]
fn compression_and_bdf() {
    let mut job = project("rc");
    job.interval = None;
    job.spec["analysis"]["method"] = json!("bdf2");
    let raw = samples(&execute(&job, true));
    let err = raw
        .iter()
        .map(|r| (r[2] - 5. * (1. - (-1000. * r[0]).exp())).abs())
        .fold(0., f64::max);
    job.spec["output"] = json!({"sampling":"compressed","format":"csv","analog":job.analog,"digital":[],"voltage_error":"1 mV","current_error":"1 uA"});
    let compact = samples(&execute(&job, true));
    println!(
        "BDF2 max error {err} V, {} -> {} points",
        raw.len(),
        compact.len()
    );
    assert!(err < 0.005);
    assert!(compact.len() < raw.len());
    assert_eq!(compact.last(), raw.last());
    for r in raw {
        let i = compact.partition_point(|v| v[0] < r[0]).max(1);
        let (a, b) = (&compact[i - 1], &compact[i]);
        let f = (r[0] - a[0]) / (b[0] - a[0]);
        for j in 1..4 {
            assert!((r[j] - a[j] - f * (b[j] - a[j])).abs() <= if j == 3 { 1e-6 } else { 1e-3 });
        }
    }
}
/// Check a loaded n-channel switch and a single-pole amplifier.
#[test]
fn active_devices() {
    let mut job = project("counter");
    let parts = job.circuit["components"].as_array_mut().unwrap();
    parts.truncate(1);
    parts.push(json!({"id":"U","model":"NMOS_demo","pins":{"G":"v5","S":"0","D":"y"}}));
    parts.push(json!({"id":"R","kind":"resistor","pins":{"p":"v5","n":"y"},"value":"1 kOhm"}));
    job.digital.clear();
    job.analog = vec!["V(y)".to_string()];
    job.stop = 1e-8;
    assert!((0.01..0.2).contains(&samples(&execute(&job, true))[0][1]));
    job.circuit["components"][1] =
        json!({"id":"U","model":"OP_demo","pins":{"P":"v5","N":"0","VCC":"v5","GND":"0","Y":"y"}});
    job.circuit["components"][2]["pins"] = json!({"p":"y","n":"0"});
    assert!((4.4..4.6).contains(&samples(&execute(&job, true))[0][1]));
}

/// Verify common clock sampling, output enable and setup/hold warnings.
#[test]
fn shared_clock() {
    let mut job = project("shift");
    let path = execute(&job, true);
    let trace = fs::read_to_string(path.join("digital.csv")).unwrap();
    let events: Vec<_> = trace
        .lines()
        .filter_map(|s| s.split_once(",q[7:0],").map(|(_, v)| v))
        .collect();
    assert_eq!(
        events,
        ["XXXXXXXX", "00000000", "00000001", "ZZZZZZZZ", "00000001"]
    );
    assert_eq!(report(&path, "diagnostics")["entries"], json!([]));
    job.circuit["components"][0]["events"] =
        json!([["0 ns", "1"], ["19 ns", "0"], ["20.5 ns", "1"]]);
    let d = report(&execute(&job, true), "diagnostics");
    assert_eq!(d["entries"][0]["code"], "SETUP");
    assert_eq!(d["entries"][1]["code"], "HOLD");
    job.lib["functions"]["SHIFT595"]["connections"]["Q7S"] = json!("missing.Q[7]");
    assert!(yacs::check(&job).is_err());
}
/// Cascade two chips and verify that the ninth clock shifts the original bit into chip two.
#[test]
fn cascade() {
    let mut job = project("shift");
    let mut copy = job.circuit["components"][4].clone();
    copy["id"] = json!("U2");
    copy["pins"]["SER"] = json!("serial");
    copy["pins"]["Q[7:0]"] = json!("out[7:0]");
    copy["pins"]["Q7S"] = json!("end");
    job.circuit["components"].as_array_mut().unwrap().push(copy);
    let mut ticks = vec![json!(["0 ns", "0"])];
    for i in 2..22 {
        ticks.push(json!([
            format!("{} ns", i * 5),
            if i % 2 == 0 { "1" } else { "0" }
        ]));
    }
    job.circuit["components"][1]["events"] = json!(ticks);
    job.stop = 110e-9;
    job.digital.push("out[7:0]".into());
    let trace = fs::read_to_string(execute(&job, true).join("digital.csv")).unwrap();
    assert!(trace.lines().any(|s| s.ends_with(",out[7:0],00000001")));
}

/// Preserve the actual last state when cancellation falls between output times.
#[test]
fn off_grid_abort() {
    let mut job = project("rc");
    job.spec["analysis"]["solver"]["max_steps"] = json!(12);
    let path = execute(&job, false);
    let last = report(&path, "metadata")["last_time_s"].as_f64().unwrap();
    assert!(last > 0.);
    assert!((samples(&path).last().unwrap()[0] - last).abs() < 1e-18);
    job.spec["analysis"]["solver"]["max_samples"] = json!(100);
    assert!(yacs::check(&job).is_err());
}
/// Detect a long series of negligible advances even before the total budget expires.
#[test]
fn progress_guard() {
    let mut job = project("divider");
    job.max_step = 1e-15;
    job.spec["analysis"]["solver"] = json!({"progress_window":10});
    let path = execute(&job, false);
    assert_eq!(
        report(&path, "diagnostics")["entries"][0]["code"],
        "NO_PROGRESS"
    );
    assert_eq!(report(&path, "statistics")["accepted_steps"], 10);
}
/// Verify first-order Euler and second-order BDF convergence at a fixed time.
#[test]
fn decay_orders() {
    use yacs::analog::{Analog, Step};
    let mut job = project("rc");
    job.circuit["components"][0]["waveform"]["value"] = json!("0 V");
    let net = Analog::compile(&job).unwrap();
    let node = net.names.iter().position(|v| v == "out").unwrap();
    let solve = |steps: usize, bdf: bool| {
        let h = 0.001 / steps as f64;
        let mut x = vec![0.; net.names.len()];
        x[node] = 1.;
        let mut older = None;
        for i in 1..=steps {
            let next = net
                .solve(Step {
                    time: h * i as f64,
                    h,
                    prev: &x,
                    history: older.as_deref().map(|x| (h, x)),
                })
                .unwrap();
            if bdf {
                older = Some(x);
            }
            x = next;
        }
        x[node]
    };
    assert!((solve(1, false) - 0.5).abs() < 1e-12);
    let mut x = vec![0.; net.names.len()];
    x[node] = 1.;
    let coarse = net
        .solve(Step {
            time: 0.01,
            h: 0.01,
            prev: &x,
            history: None,
        })
        .unwrap();
    assert!((coarse[node] - 1. / 11.).abs() < 1e-12);
    for (bdf, target) in [(false, 2.), (true, 4.)] {
        let error = |n| (solve(n, bdf) - (-1f64).exp()).abs();
        assert!((error(100) / error(200) - target).abs() < 0.1);
    }
}
/// Detect a single analog threshold crossing after an RC charge despite rejected attempts.
#[test]
fn charge_threshold() {
    let mut job = project("mixed");
    job.stop = 0.001;
    job.max_step = 0.00005;
    job.spec["analysis"]["initial"] = json!("specified");
    job.spec["analysis"]["solver"]["rtol"] = json!(1e-5);
    job.circuit["components"][1] =
        json!({"id":"R1","kind":"resistor","pins":{"p":"v5","n":"clk"},"value":"1 kOhm"});
    job.circuit["components"][3] = json!({"id":"C1","kind":"capacitor","pins":{"p":"clk","n":"0"},"value":"1 uF","initial_voltage":"0 V"});
    job.digital = vec!["U1A.A".into()];
    let path = execute(&job, true);
    let csv = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert_eq!(csv.lines().count(), 3, "{csv}");
    let t = csv
        .lines()
        .last()
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    println!("Threshold {} us", t * 1e6);
    assert!((t - 0.001 * 2f64.ln()).abs() < 2e-6);
    assert!(
        report(&path, "statistics")["rejected_steps"]
            .as_u64()
            .unwrap()
            > 0
    );
}

/// Opposing drivers must resolve to X and undriven inputs to Z.
#[test]
fn opposing_drivers() {
    let mut job = project("digital");
    job.circuit["components"][1]["pins"]["y"] = json!("a");
    let path = execute(&job, true);
    let csv = fs::read_to_string(path.join("digital.csv")).unwrap();
    assert!(csv.contains("0,0,a,X") && csv.contains("0,0,b,Z"));
    assert_eq!(
        report(&path, "diagnostics")["entries"][0]["code"],
        "DRIVER_CONFLICT"
    );
}
/// A steady reverse bias outside the measured range yields one summary.
#[test]
fn extrapolation() {
    let mut job = project("diode-rc");
    job.circuit["components"][0]["waveform"] = json!({"kind":"dc","value":"-6 V"});
    let path = execute(&job, true);
    let d = report(&path, "diagnostics");
    assert_eq!(d["entries"][0]["code"], "EXTRAPOLATION");
    assert_eq!(d["entries"][0]["components"][0], "D1");
    assert_eq!(d["entries"].as_array().unwrap().len(), 1);
}

/// Refuse an ideal source wired to an analog input without a conversion model.
#[test]
fn electrical_domain() {
    let mut job = project("mixed");
    job.circuit["components"][1] =
        json!({"id":"V","kind":"logic_source","pins":{"y":"clk"},"events":[["0 ns","1"]]});
    let error = yacs::check(&job).unwrap_err();
    assert!(error.to_string().contains("net clk"));
}

/// Preserve probe order and both current orientations in the public CSV.
#[test]
fn ordered_voltage_and_pin_currents() {
    let mut job = project("divider");
    job.analog = [
        "I(R1.n)", "V(in)", "I(V1.p)", "V(out)", "I(R1.p)", "I(V1.n)",
    ]
    .map(String::from)
    .into();
    let dir = execute(&job, true);
    let csv = fs::read_to_string(dir.join("analog.csv")).unwrap();
    assert_eq!(
        csv.lines().next(),
        Some("time_s,I(R1.n),V(in),I(V1.p),V(out),I(R1.p),I(V1.n)")
    );
    let rows = samples(&dir);
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(&row[1..], &[-0.0025, 5., -0.0025, 2.5, 0.0025, 0.0025]);
    }
}

/// A rejected step must leave a readable, structured terminal status.
#[test]
fn budget_failure_diagnostics() {
    let mut job = project("rc");
    job.spec["analysis"]["solver"]["max_steps"] = json!(1);
    let dir = execute(&job, false);
    assert_eq!(report(&dir, "metadata")["status"], "failed");
    let diagnostics = report(&dir, "diagnostics");
    let entry = &diagnostics["entries"][0];
    assert_eq!(entry["code"], "BUDGET_EXCEEDED");
    assert_eq!(entry["time_s"], 0.);
}

/// Independent aliases of a shared net must be emitted once each, in requested order.
#[test]
fn digital_aliases_preserve_order_and_changes() {
    let mut job = project("digital");
    job.digital = ["U1.A", "a", "A1.y"].map(String::from).into();
    let dir = execute(&job, true);
    let csv = fs::read_to_string(dir.join("digital.csv")).unwrap();
    let lines = csv.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(lines.len(), 9);
    for (group, value) in lines.chunks_exact(job.digital.len()).zip(["0", "1", "0"]) {
        for (row, name) in group.iter().zip(&job.digital) {
            assert!(row.ends_with(&format!(",{name},{value}")), "{row}");
            assert_eq!(
                row.split_once(',').unwrap().0,
                group[0].split_once(',').unwrap().0
            );
        }
    }
}

/// Standalone simulation uses the requested outputs even if changed after compilation.
#[test]
fn standalone_digital_run_resolves_edited_channels() {
    let mut job = project("digital");
    let mut net = yacs::digital::Digital::compile(&job).unwrap();
    job.digital = vec!["A1.y".into()];
    let dir = tempfile::tempdir().unwrap();
    let mut out = yacs::output::Output::create(&job, dir.path()).unwrap();
    let result = net.run(&job, &mut out, &AtomicBool::new(false));
    out.finish(&result).unwrap();
    result.unwrap();
    let csv = fs::read_to_string(dir.path().join("digital.csv")).unwrap();
    let rows = csv.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.contains(",A1.y,")));
}

/// Incidental words in an error's context never implicate other devices.
#[test]
fn failure_locations_are_independent_of_messages() {
    let job = project("divider");
    for (name, parts, nodes) in [
        ("out", json!(["R1", "R2"]), json!(["out"])),
        ("I(V1)", json!(["V1"]), json!([])),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let out = yacs::output::Output::create(&job, dir.path()).unwrap();
        let error = yacs::matrix::Matrix::new(1)
            .solve(&[name.into()])
            .unwrap_err()
            .context("V1 R1 R2 in out");
        out.finish(&Err(error)).unwrap();
        let entry = &report(dir.path(), "diagnostics")["entries"][0];
        assert_eq!(entry["components"], parts);
        assert_eq!(entry["nodes"], nodes);
        assert_eq!(entry["time_s"], Value::Null);
    }
}

/// Report a failing output at the actual solve time even without a diagnostics file.
#[test]
fn driver_failure_retains_pin_net_and_time() {
    let mut job = project("mixed");
    let mut analog = yacs::analog::Analog::compile(&job).unwrap();
    let mut digital = yacs::digital::Digital::default();
    digital.nets.insert("U1A.Y".into(), "X".into());
    for enabled in [true, false] {
        job.spec["output"]["diagnostics"] = json!(enabled);
        let dir = tempfile::tempdir().unwrap();
        let mut out = yacs::output::Output::create(&job, dir.path()).unwrap();
        out.attempt_time = Some(2e-9);
        let error = analog.drive(1e-9, &digital).unwrap_err();
        out.finish(&Err(error)).unwrap();
        let log = fs::read_to_string(dir.path().join("simulation.log")).unwrap();
        let line = log
            .lines()
            .find_map(|s| s.strip_prefix("Failure "))
            .unwrap();
        let detail: Value = serde_json::from_str(line).unwrap();
        assert_eq!(detail["code"], "UNKNOWN_DRIVER");
        assert_eq!(detail["pins"], json!(["U1A.Y"]));
        assert_eq!(detail["nodes"], json!(["out_n"]));
        assert_eq!(detail["time_s"], 1e-9);
        assert_eq!(dir.path().join("diagnostics.json").exists(), enabled);
        if enabled {
            let entry = &report(dir.path(), "diagnostics")["entries"][0];
            assert_eq!(entry["components"], json!(["U1A"]));
            assert_eq!(entry["nodes"], detail["nodes"]);
            assert_eq!(entry["time_s"], detail["time_s"]);
            assert_eq!(entry["path"], "components[2].pins.Y");
        }
    }
}
