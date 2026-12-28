//! Regression checks for the native renderer and graphical probes.
use super::*;
use std::{fs, path::Path, sync::atomic::AtomicBool};
use yacs::kicad;

/// Create a temporary project from a checked-in reference export without a KiCad process.
fn fixture(name: &str) -> (tempfile::TempDir, Job, Channels, Viewer) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("import");
    let source = Path::new("../examples/kicad");
    for file in [name, "Left", "Right"] {
        let file = format!("{file}.kicad_sch");
        fs::copy(source.join(&file), temp.path().join(&file)).unwrap();
    }
    let xml = source.join(format!("{name}.xml"));
    kicad::import_project(&xml, &dir).unwrap();
    let job = Job::load(&dir.join("simulation.json")).unwrap();
    let channels = Channels::discover(job.clone()).unwrap();
    assert!(Viewer::load(&job, &channels).unwrap().is_none());
    let mut link = json!({"source":temp.path().join(format!("{name}.kicad_sch"))});
    for part in ["R1", "R2", "V1"] {
        link["pins"][part] = json!({"1":"p","2":"n"})
    }
    fs::write(dir.join("kicad-view.json"), link.to_string()).unwrap();
    let viewer = Viewer::load(&job, &channels).unwrap().unwrap();
    (temp, job, channels, viewer)
}

/// The same physical targets must survive arbitrary pan and zoom.
#[test]
fn divider_probes_and_results() {
    let (temp, mut job, channels, mut viewer) = fixture("divider");
    let mut data = Data::default();
    let view = View::default();
    let ctx = Context::default();
    let out = &mut job.spec["output"];
    out["analog"] = json!([]);
    let sheet = &viewer.drawing.sheets[0];
    assert_eq!(sheet.wires.len(), 5);
    assert!(sheet.wires.iter().all(|w| w.net.is_some()));
    let _ = ctx.run(Default::default(), |ctx| {
        let p = ctx.debug_painter();
        let signals = Signals {
            view: &view,
            data: &data,
            out,
            channels: &channels,
        };
        for scale in [4.5, 12., 75.] {
            let map = canvas::Map {
                center: pos2(127., 96.52),
                offset: pos2(340., 222.),
                scale,
            };
            for (at, name) in [
                (pos2(127., 91.44), "I(R1.p)"),
                (pos2(127., 99.), "V(out)"),
                (pos2(110., 86.36), "V(in)"),
                (pos2(127., 95.2), "I(R1.n)"),
            ] {
                assert_eq!(
                    canvas::pick(sheet, &map, &p, map.at(at), Mode::Auto, &signals),
                    Some(Hit::Signal(name.into()))
                );
            }
            canvas::paint(&p, sheet, &map, &signals, Some("V(out)"), false);
        }
    });
    viewer.click(Hit::Signal("I(R1.p)".into()), out, &mut data);
    viewer.mode = Mode::Difference;
    for name in ["V(in)", "V(out)"] {
        viewer.click(Hit::Signal(name.into()), out, &mut data)
    }
    assert_eq!(out["analog"], json!(["I(R1.p)", "V(in)", "V(out)"]));
    viewer.sync(&mut job.spec);
    let mut invalid = job.spec.clone();
    invalid["voltage_differences"] = json!([["V(in)", "V(missing)"]]);
    assert!(Job::from_spec(job.file.clone(), invalid).is_err());
    let job = Job::from_spec(job.file, job.spec).unwrap();
    let mut viewer = Viewer::load(&job, &channels).unwrap().unwrap();
    assert_eq!(viewer.differences.len(), 1);
    let dir = temp.path().join("results");
    yacs::run(&job, &dir, &AtomicBool::new(false)).unwrap();
    data = Data::open(&dir).unwrap();
    let out = &job.spec["output"];
    viewer.derive(out, &mut data);
    viewer.derive(out, &mut data);
    assert_eq!(data.analog.len(), 4);
    assert_eq!(data.analog[3].difference, Some((1, 2)));
    for (c, v) in data.analog.iter().zip([0.0025, 5., 2.5, 2.5]) {
        assert!((c.at(0.).unwrap().0 - v).abs() < 1e-10);
    }
    let mut view = View::default();
    view.fit(&data);
    let signals = Signals {
        channels: &channels,
        view: &view,
        data: &data,
        out,
    };
    assert!(signals.label("I(R1.p)").0.contains("2.5000 mA"));
    assert!(signals.label("V(out)").0.contains("2.5000 V"));
    assert!(signals.label("I(R2.n)").0.ends_with('—'));
}

/// Two local labels with the same spelling must target distinct gate instances.
#[test]
fn sheets_logic_and_changes() {
    let (tmp, job, channels, mut viewer) = fixture("hierarchy");
    assert_eq!(viewer.drawing.sheets.len(), 3);
    for (i, prefix, device) in [(1, "Left", "U1"), (2, "Right", "U2")] {
        let sheet = &viewer.drawing.sheets[i];
        let cap = sheet.captions.iter().find(|c| c.text == "node1").unwrap();
        assert_eq!(cap.net.as_ref().unwrap(), &format!("{prefix}_2f_node1"));
        let gate = sheet
            .parts
            .iter()
            .find(|p| p.name == format!("{device}A"))
            .unwrap();
        let pin = gate
            .pins
            .iter()
            .find(|p| Some(&p.net) == cap.net.as_ref())
            .unwrap();
        assert_eq!(
            pin.digital.as_deref(),
            Some(format!("{device}A.Y").as_str())
        );
        assert_eq!(
            pin.current.as_deref(),
            Some(format!("I({device}A.Y)").as_str())
        );
        assert!(pin.start.distance(cap.at) < 0.001);
    }
    let mut data = Data::default();
    let mut out = job.spec["output"].clone();
    viewer.click(Hit::Sheet(1), &mut out, &mut data);
    viewer.mode = Mode::Logic;
    let ctx = Context::default();
    let mut view = View::default();
    let sheet = &viewer.drawing.sheets[1];
    let map = canvas::Map {
        center: pos2(100., 50.),
        offset: pos2(200., 120.),
        scale: 7.,
    };
    let sensor = Signals {
        view: &view,
        data: &data,
        out: &out,
        channels: &channels,
    };
    let _ = ctx.run(Default::default(), |ctx| {
        let p = ctx.debug_painter();
        let cursor = map.at(pos2(107., 50.));
        assert_eq!(
            canvas::pick(sheet, &map, &p, cursor, Mode::Logic, &sensor),
            Some(Hit::Signal("U1A.Y".into()))
        );
        assert_eq!(
            canvas::pick(sheet, &map, &p, cursor, Mode::Auto, &sensor),
            Some(Hit::Signal("I(U1A.Y)".into()))
        );
    });
    viewer.click(Hit::Signal("U1A.Y".into()), &mut out, &mut data);
    assert_eq!(out["digital"], json!(["U1A.Y"]));
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            viewer.show(
                ui,
                Language::German,
                &channels,
                &mut out,
                &mut data,
                &mut view,
            );
        });
    });
    assert!(!viewer.drawing.changed());
    fs::remove_file(tmp.path().join("Left.kicad_sch")).unwrap();
    assert!(viewer.drawing.changed());
}

/// A crossing without a junction must not short two wires in the picker.
#[test]
fn ambiguous_crossing() {
    let (_tmp, job, channels, mut viewer) = fixture("divider");
    let sheet = &mut viewer.drawing.sheets[0];
    sheet.wires.push(model::Wire {
        ends: [pos2(98., 93.), pos2(105., 93.)],
        net: Some("out".into()),
    });
    let view = View::default();
    let data = Data::default();
    let signals = Signals {
        channels: &channels,
        out: &job.spec["output"],
        view: &view,
        data: &data,
    };
    let map = canvas::Map {
        center: pos2(101.6, 93.),
        offset: pos2(240., 180.),
        scale: 15.,
    };
    let _ = Context::default().run(Default::default(), |ctx| {
        let pick = |x, y| {
            canvas::pick(
                sheet,
                &map,
                &ctx.debug_painter(),
                map.at(pos2(x, y)),
                Mode::Auto,
                &signals,
            )
        };
        assert_eq!(pick(101.6, 95.), Some(Hit::Signal("V(in)".into())));
        assert_eq!(pick(101.6, 93.), Some(Hit::Unknown));
        assert_eq!(pick(101.6, 97.8), Some(Hit::Signal("I(V1.p)".into())));
    });
}

/// Check escaped strings, malformed data, rotation, mirroring and arc sweeps.
#[test]
fn syntax_and_placement() {
    use sexpr::Node;
    for raw in ["(kicad_sch", "(kicad_sch))", r#"(kicad_sch "unclosed)"#] {
        assert!(Node::parse(raw).is_err())
    }
    let root=Node::parse(r#"(kicad_sch (text "MΩ \"A\"") (symbol (at 14 29 90) (mirror y)) (arc (start 0 0) (mid 1 1) (end 2 0)))"#).unwrap();
    assert_eq!(root.field("text"), "MΩ \"A\"");
    let t = geometry::Transform::new(Some(root.get("symbol")));
    assert!(t.apply(pos2(2., 3.)).distance(pos2(17., 27.)) < 0.001);
    let arc = geometry::Path::read(root.get("arc"), geometry::Transform::new(None)).unwrap();
    assert!(arc.points[24].distance(pos2(1., 1.)) < 0.001);
}

/// Exercise the real KiCad CLI, persisted link, XML attachment, and stale link removal.
#[test]
#[ignore = "Requires KiCad 10 or 11"]
fn live_import_and_attach() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = Path::new("../examples/kicad/divider.kicad_sch");
    kicad::import_project(source, dir).unwrap();
    let mut run = crate::run::Run::default();
    let path = dir.join("simulation.json");
    run.load(&path).unwrap();
    assert!(run.drawing.is_some(), "{}", run.drawing_issue);
    let mut spec = run.spec.clone();
    spec["output"]["analog"] = json!(["I(R9.p)"]);
    assert!(
        kicad::prepare_refresh(source, dir)
            .unwrap()
            .apply(Some(&spec))
            .is_err()
    );
    let preview = kicad::prepare_refresh(source, dir).unwrap();
    assert!(preview.changes().is_empty());
    let mut valid = run.spec.clone();
    valid["output"]["analog"] = json!(["I(R1.p)"]);
    preview.apply(Some(&valid)).unwrap();
    assert!(
        Viewer::load(&run.job().unwrap(), &run.channels)
            .unwrap()
            .is_some()
    );
    kicad::refresh(&source.with_extension("xml"), dir).unwrap();
    run.load(&path).unwrap();
    assert!(run.drawing.is_none());
    assert!(kicad::attach(Path::new("../examples/kicad/hierarchy.kicad_sch"), dir).is_err());
    kicad::attach(source, dir).unwrap();
    run.load(&path).unwrap();
    assert!(run.drawing.is_some());
}
