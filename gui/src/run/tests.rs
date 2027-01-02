use super::*;

#[test]
fn custom_output_is_empty_and_used_once() {
    let temp = tempfile::tempdir().unwrap();
    let results = temp.path().join("results");
    let custom = temp.path().join("custom");
    fs::create_dir(&custom).unwrap();
    let mut run = Run::default();
    run.load(Path::new("../examples/digital/simulation.yacs_sim"))
        .unwrap();
    run.output = Some(custom.clone());
    run.launch(&results).unwrap();
    let worker = run.worker.take().unwrap();
    assert_eq!(worker.dir, custom);
    worker.finish().unwrap();
    assert!(run.output.is_none());
    let data = Data::open(&custom).unwrap();
    assert_eq!(data.meta["status"], "completed");
    assert!(
        custom
            .join(data.meta["simulation"].as_str().unwrap())
            .is_file()
    );

    run.launch(&results).unwrap();
    let worker = run.worker.take().unwrap();
    assert!(worker.dir.starts_with(results.canonicalize().unwrap()));
    assert!(worker.dir.ends_with("output"));
    worker.finish().unwrap();

    let csv = custom.join("digital.csv");
    let original = fs::read(&csv).unwrap();
    run.output = Some(custom);
    assert_eq!(
        run.launch(&results).unwrap_err().to_string(),
        "output_not_empty"
    );
    assert!(!run.busy());
    assert_eq!(fs::read(csv).unwrap(), original);
}

/// A second command cannot detach a paused worker or overwrite its output.
#[test]
fn active_run_rejects_replacement_and_finalizes_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("../examples/mixed/simulation.yacs_sim");
    let mut run = Run::default();
    run.load(path).unwrap();
    run.paused_start = true;
    run.launch(dir.path()).unwrap();
    let output = run.worker.as_ref().unwrap().dir.clone();
    assert_eq!(run.launch(dir.path()).unwrap_err().to_string(), "busy");
    assert_eq!(run.load(path).unwrap_err().to_string(), "busy");
    drop(run);
    assert_eq!(Data::open(&output).unwrap().meta["status"], "cancelled");
}
