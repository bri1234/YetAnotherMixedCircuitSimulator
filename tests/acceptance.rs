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
    Job::load(Path::new(&format!("examples/{name}/simulation.json"))).unwrap()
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
    assert_eq!(
        report(&path, "diagnostics")["entries"][0]["code"],
        "DELTA_LIMIT"
    );
}
