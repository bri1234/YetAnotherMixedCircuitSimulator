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
    worker.handle.join().unwrap().unwrap();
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
    worker.handle.join().unwrap().unwrap();

    let csv = custom.join("digital.csv");
    let original = fs::read(&csv).unwrap();
    run.output = Some(custom);
    assert_eq!(
        run.launch(&results).unwrap_err().to_string(),
        "output_not_empty"
    );
    assert!(run.worker.is_none());
    assert_eq!(fs::read(csv).unwrap(), original);
}
