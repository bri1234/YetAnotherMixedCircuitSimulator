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

/// Compilation failures must precede writes and preserve the one-shot output choice.
#[test]
fn failed_preparation_never_creates_a_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = Run::default();
    run.load(Path::new("../examples/rc/simulation.yacs_sim"))
        .unwrap();
    run.project.spec["analysis"]["solver"]["max_samples"] = json!(2);
    run.output = Some(dir.path().to_owned());
    assert!(
        run.launch(dir.path())
            .unwrap_err()
            .to_string()
            .contains("max_samples")
    );
    assert!(!run.busy());
    assert_eq!(run.output.as_deref(), Some(dir.path()));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// An unreadable replacement cannot discard the current project or its drawing.
#[test]
fn replacing_a_project_is_transactional() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = Run::default();
    run.load(Path::new("../examples/rc/simulation.yacs_sim"))
        .unwrap();
    let before = run.project.file.clone();
    run.project.duration.value = "88".into();
    run.project.update_duration();
    assert!(run.project.modified());
    assert!(
        run.replace(&dir.path().join("missing.yacs_sim"), true)
            .is_err()
    );
    assert!(run.drawing.is_some());
    assert_eq!(run.project.file, before);
    assert!(run.project.modified());
    run.project
        .save_as(&dir.path().join("copy.yacs_sim"))
        .unwrap();
    assert!(!run.project.modified());
}

/// Validate unsaved bus definitions against the proposed netlist before publishing it.
#[test]
fn refresh_checks_live_bus_definitions() {
    let source = Path::new("../examples/kicad/divider.xml");
    let dir = tempfile::tempdir().unwrap();
    let file = crate::project::Project::import_kicad(source, dir.path()).unwrap();
    let mut run = Run::default();
    run.load(&file).unwrap();
    let project = &mut run.project;
    let circuit = dir.path().join("circuit.yacs_ckt");
    let original = fs::read(&circuit).unwrap();
    let changed = dir.path().join("changed.xml");
    let xml =
        fs::read_to_string(source)
            .unwrap()
            .replacen("<value>1k</value>", "<value>2k</value>", 1);
    fs::write(&changed, xml).unwrap();
    project.measurements.buses.push(crate::bus::Bus {
        name: "word".into(),
        bits: vec!["missing0".into(), "missing1".into()],
        radix: 16,
        visible: true,
    });
    let (preview, _) = project.preview_refresh(&changed).unwrap();
    let error = project.apply_refresh(preview).unwrap_err();
    assert!(format!("{error:#}").contains("missing0"), "{error:#}");
    assert_eq!(fs::read(&circuit).unwrap(), original);
    project.measurements.buses.clear();
    let (preview, _) = project.preview_refresh(&changed).unwrap();
    project.apply_refresh(preview).unwrap();
    assert_ne!(fs::read(&circuit).unwrap(), original);
}
