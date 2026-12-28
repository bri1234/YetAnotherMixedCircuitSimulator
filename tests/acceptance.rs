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
