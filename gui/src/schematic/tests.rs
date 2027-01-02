//! Regression checks for the native renderer and graphical probes.
use super::*;
use serde_json::json;
use std::{fs, path::Path, sync::atomic::AtomicBool};
use yacs::input::list;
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
    let job = Job::load(&dir.join("simulation.yacs_sim")).unwrap();
    let channels = Channels::discover(job.clone()).unwrap();
    assert!(
        Viewer::load(&job, &channels)
            .unwrap()
            .drawing
            .generated_layout()
    );
    let mut link = json!({"source":temp.path().join(format!("{name}.kicad_sch"))});
    for part in ["R1", "R2", "V1"] {
        link["pins"][part] = json!({"1":"p","2":"n"})
    }
    fs::write(dir.join("kicad-view.json"), link.to_string()).unwrap();
    let viewer = Viewer::load(&job, &channels).unwrap();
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
    let out = &SignalList::read(out);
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
    let mut m = Measurements::new(channels, &job.spec);
    viewer.click(Hit::Signal("I(R1.p)".into()), &mut m, &mut data);
    viewer.mode = Mode::Difference;
    for name in ["V(in)", "V(out)"] {
        viewer.click(Hit::Signal(name.into()), &mut m, &mut data);
    }
    assert_eq!(
        m.visible.to_value()["analog"],
        json!(["I(R1.p)", "V(in)", "V(out)"])
    );
    job.spec["recording"] = json!("selected");
    job.spec["output"]["analog"] = m.visible.to_value()["analog"].clone();
    m.write_to(&mut job.spec);
    let mut invalid = job.spec.clone();
    invalid["voltage_differences"] = json!([["V(in)", "V(missing)"]]);
    assert!(Job::from_spec(job.file.clone(), invalid).is_err());
    let job = Job::from_spec(job.file, job.spec).unwrap();
    let mut m = Measurements::new(m.channels, &job.spec);
    assert_eq!(m.differences.len(), 1);
    let dir = temp.path().join("results");
    yacs::run(&job, &dir, &AtomicBool::new(false)).unwrap();
    data = Data::open(&dir).unwrap();
    let out = &SignalList::read(&job.spec["output"]);
    m.derive(&mut data);
    m.derive(&mut data);
    assert_eq!(data.analog.len(), 4);
    assert!(data.analog[3].is_difference(1, 2));
    for (c, v) in data.analog.iter().zip([0.0025, 5., 2.5, 2.5]) {
        assert!((c.at(0.).unwrap() - v).abs() < 1e-10);
    }
    let mut view = View::default();
    view.fit(&data);
    let signals = Signals {
        channels: &m.channels,
        view: &view,
        data: &data,
        out,
    };
    assert!(signals.label("I(R1.p)").0.contains("2.5000 mA"));
    assert_eq!(signals.label("V(out)").0, "V(out)  2.5000 V");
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
    let mut m = Measurements::new(channels, &job.spec);
    m.visible = SignalList::read(&job.spec["output"]);
    viewer.click(Hit::Sheet(1), &mut m, &mut data);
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
        out: &m.visible,
        channels: &m.channels,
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
    viewer.click(Hit::Signal("U1A.Y".into()), &mut m, &mut data);
    assert_eq!(m.visible.to_value()["digital"], json!(["U1A.Y"]));
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            viewer.show(ui, Language::German, &mut m, &mut data, &mut view);
        });
    });
    assert!(!viewer.drawing.changed());
    fs::remove_file(tmp.path().join("Left.kicad_sch")).unwrap();
    assert!(viewer.drawing.changed());
    let mut run = crate::run::Run::default();
    run.load(&job.file).unwrap();
    assert!(!run.drawing_issue.is_empty());
    assert!(run.drawing.as_ref().unwrap().drawing.generated_layout());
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
        out: &SignalList::read(&job.spec["output"]),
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
    let path = dir.join("simulation.yacs_sim");
    run.load(&path).unwrap();
    assert!(run.drawing.is_some(), "{}", run.drawing_issue);
    let mut spec = run.project.spec.clone();
    spec["output"]["analog"] = json!(["I(R9.p)"]);
    assert!(
        kicad::prepare_refresh(source, dir)
            .unwrap()
            .apply(Some(&spec))
            .is_err()
    );
    let preview = kicad::prepare_refresh(source, dir).unwrap();
    assert!(preview.changes().is_empty());
    let mut valid = run.project.spec.clone();
    valid["output"]["analog"] = json!(["I(R1.p)"]);
    preview.apply(Some(&valid)).unwrap();
    assert!(
        !Viewer::load(
            &run.project.job().unwrap(),
            &run.project.measurements.channels
        )
        .unwrap()
        .drawing
        .generated_layout()
    );
    kicad::refresh(&source.with_extension("xml"), dir).unwrap();
    run.load(&path).unwrap();
    assert!(run.drawing.as_ref().unwrap().drawing.generated_layout());
    assert!(kicad::attach(Path::new("../examples/kicad/hierarchy.kicad_sch"), dir).is_err());
    kicad::attach(source, dir).unwrap();
    run.load(&path).unwrap();
    assert!(!run.drawing.as_ref().unwrap().drawing.generated_layout());
}

/// Every example must expose all its compiled terminals, including expanded packages,
/// without loading KiCad or changing the request.
#[test]
fn automatic_example_sheets() {
    for name in [
        "counter", "digital", "divider", "mixed", "quad", "shift", "rc", "diode-rc",
    ] {
        let job = Job::load(
            &Path::new("../examples")
                .join(name)
                .join("simulation.yacs_sim"),
        )
        .unwrap();
        let channels = Channels::discover(job.clone()).unwrap();
        let mut viewer = Viewer::load(&job, &channels).unwrap();
        assert!(viewer.drawing.generated_layout());
        let sheet = &viewer.drawing.sheets[0];
        let parts = &sheet.parts;
        assert_eq!(
            parts.len(),
            list(&job.circuit["components"]).count(),
            "{name}"
        );
        for (i, (part, raw)) in parts
            .iter()
            .zip(list(&job.circuit["components"]))
            .enumerate()
        {
            assert_eq!(raw["id"], part.name);
            let mut expected: Vec<_> = raw["pins"]
                .as_object()
                .unwrap()
                .values()
                .map(yacs::input::text)
                .collect();
            let mut actual: Vec<_> = part.pins.iter().map(|p| p.net.as_str()).collect();
            expected.sort();
            actual.sort();
            assert_eq!(actual, expected, "{name} {}", part.name);
            for pin in &part.pins {
                assert!(
                    sheet
                        .wires
                        .iter()
                        .any(|w| w.net.as_deref() == Some(&pin.net) && w.ends.contains(&pin.start)),
                    "{} {name}",
                    part.name
                );
            }
            for other in &parts[..i] {
                assert!(
                    !part.bounds.intersects(other.bounds),
                    "{name} {} {}",
                    part.name,
                    other.name
                );
            }
        }
        for w in &sheet.wires {
            let [a, b] = w.ends;
            assert!(a != b && (a.x == b.x || a.y == b.y), "{name}");
            assert!(
                parts
                    .iter()
                    .all(|p| !p.bounds.intersects(Rect::from_two_pos(a, b))),
                "{name} {a:?} {b:?}"
            );
            for other in &sheet.wires {
                if other.net != w.net {
                    for point in w.ends {
                        assert!(
                            model::distance(point, other.ends) > 0.01,
                            "{name} {:?} {:?} {:?}",
                            w.net,
                            other.net,
                            point
                        );
                    }
                }
            }
        }
        let ctx = Context::default();
        let mut m = Measurements::new(channels, &job.spec);
        m.visible = SignalList::read(&job.spec["output"]);
        let frame = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920., 570.))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    viewer.show(
                        ui,
                        Language::German,
                        &mut m,
                        &mut Data::default(),
                        &mut View::default(),
                    );
                });
            },
        );
        assert!(frame.shapes.len() > 12);
        assert_eq!(m.visible, SignalList::read(&job.spec["output"]));
        assert!(viewer.update_source(&ctx).is_none());
    }
}

/// Check the counter as a user would probe it. The RC tap and output stages
/// are inferred from the model connectivity, independently of saved coordinates.
#[test]
fn generated_counter_probes() {
    let job = Job::load(Path::new("../examples/counter/simulation.yacs_sim")).unwrap();
    let channels = Channels::discover(job.clone()).unwrap();
    let viewer = Viewer::load(&job, &channels).unwrap();
    let sheet = &viewer.drawing.sheets[0];
    let find = |id: &str| sheet.parts.iter().find(|p| p.name == id).unwrap();
    let x = |id: &str| find(id).bounds.center().x;
    let y = |id: &str| find(id).bounds.center().y;
    assert!(x("V2") < x("U1") && x("U1") < x("RB") && x("RB") < x("Q1"));
    assert!(y("RL") < y("D1") && y("D1") < y("Q1"));
    assert_eq!(x("C1"), x("R1"));
    let reset = sheet
        .dots
        .iter()
        .find(|p| p.x == x("R1") && p.y > y("R1") && p.y < y("C1"))
        .unwrap();
    let output = find("U1").pins.iter().find(|p| p.net == "bit0").unwrap();
    let data = Data::default();
    let view = View::default();
    let signals = Signals {
        view: &view,
        data: &data,
        channels: &channels,
        out: &SignalList::read(&job.spec["output"]),
    };
    let map = canvas::Map {
        center: sheet.bounds.center(),
        offset: pos2(640., 360.),
        scale: 7.,
    };
    let _ = Context::default().run(Default::default(), |ctx| {
        let pick =
            |p, mode| canvas::pick(sheet, &map, &ctx.debug_painter(), map.at(p), mode, &signals);
        assert_eq!(
            pick(*reset, Mode::Auto),
            Some(Hit::Signal("V(reset)".into()))
        );
        assert_eq!(
            pick(find("D1").bounds.center(), Mode::Auto),
            Some(Hit::Signal("I(D1.A)".into()))
        );
        assert_eq!(
            pick(output.start.lerp(output.end, 0.5), Mode::Logic),
            Some(Hit::Signal("U1.Q0".into()))
        );
        assert_eq!(
            pick(output.start + vec2(3., 0.), Mode::Auto),
            Some(Hit::Signal("V(bit0)".into()))
        );
    });
}

/// Probes selected after the simulation use the same samples as the initial view.
#[test]
fn post_run_probes_use_recorded_signals() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = crate::run::Run::default();
    run.load(Path::new("../examples/mixed/simulation.yacs_sim"))
        .unwrap();
    let original = run.project.spec.clone();
    let job = run.project.job().unwrap();
    yacs::run(&job, dir.path(), &AtomicBool::new(false)).unwrap();
    let mut data = Data::open(dir.path()).unwrap();
    data.apply_visibility(
        &run.project.measurements.visible,
        &run.project.measurements.channels,
    );
    let viewer = run.drawing.as_mut().unwrap();
    for name in ["V(v5)", "I(C1.p)", "U1A.A"] {
        let hit = || Hit::Signal(name.to_owned());
        let before = data.selection();
        viewer.click(hit(), &mut run.project.measurements, &mut data);
        assert!(data.selection().index(name).is_some());
        assert!(
            data.analog
                .iter()
                .any(|c| c.name == name && !c.points.is_empty())
                || data
                    .digital
                    .iter()
                    .any(|c| c.name == name && !c.events.is_empty())
        );
        data.refresh().unwrap();
        viewer.click(hit(), &mut run.project.measurements, &mut data);
        assert_eq!(data.selection(), before);
        assert_eq!(run.project.measurements.visible, before);
    }
    viewer.mode = Mode::Difference;
    for name in ["V(v5)", "V(out_n)"] {
        viewer.click(
            Hit::Signal(name.into()),
            &mut run.project.measurements,
            &mut data,
        );
    }
    run.project.measurements.derive(&mut data);
    let diff = data.analog.last().unwrap();
    assert_eq!(diff.name, "V(v5) − V(out_n)");
    assert!(diff.visible && !diff.points.is_empty());
    let saved = run.project.job().unwrap().spec;
    let mut app = crate::App {
        run,
        data,
        ..Default::default()
    };
    assert_eq!(app.run.project.spec, original);
    app.run.project.original = saved;
    app.data.set_visible("V(v5) − V(out_n)", false);
    app.run.project.measurements.derive(&mut app.data);
    assert!(app.run.project.measurements.differences.is_empty());
    assert!(!app.data.analog.last().unwrap().visible);
    assert!(
        app.data
            .analog
            .iter()
            .any(|c| c.visible && c.name == "V(v5)")
    );
    app.reset_channels(crate::channels::Selection::Clear);
    assert!(app.data.analog.iter().all(|c| !c.visible));
    app.reset_channels(crate::channels::Selection::Restore);
    assert!(app.data.analog.last().unwrap().visible);
}

/// The native SPICE import path opens a generated sheet with the requested probes.
#[test]
fn spice_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App::default();
    let project = yacs::spice::Project::read(Path::new("../examples/spice/rc.cir")).unwrap();
    app.open_spice(&project, dir.path()).unwrap();
    assert!(app.page == crate::Page::Work);
    let viewer = app.run.drawing.as_ref().unwrap();
    assert!(viewer.drawing.generated_layout());
    let sheet = &viewer.drawing.sheets[0];
    assert_eq!(sheet.parts.len(), 3);
    assert!(sheet.wires.iter().any(|w| w.net.as_deref() == Some("out")));
    assert_eq!(
        app.run.project.measurements.visible.to_value()["analog"],
        json!(["V(in)", "V(out)", "I(R1.p)"])
    );
    let ctx = Context::default();
    let frame = ctx.run(Default::default(), |ctx| app.show(ctx));
    assert!(app.message.is_empty() && frame.shapes.len() > 20);
    app.action(crate::Action::Drop(dir.path().join("missing.SPICE")));
    assert!(app.message.as_str().contains("missing.SPICE"));
    assert_eq!(app.run.project.measurements.channel_count(), 3);
    assert!(
        app.run
            .project
            .job()
            .unwrap()
            .analog
            .contains(&"I(C1.p)".to_owned())
    );
}

/// The LTspice sheet is an independent snapshot with physical probe targets.
#[test]
fn ltspice_placement_and_probes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App::default();
    let project = yacs::spice::Project::read(Path::new("../examples/ltspice/divider.asc")).unwrap();
    app.open_spice(&project, dir.path()).unwrap();
    let file = dir.path().join("simulation.yacs_sim");
    app.load_job(&file).unwrap();
    let viewer = app.run.drawing.as_ref().unwrap();
    assert!(viewer.drawing.ltspice.is_some());
    assert!(!viewer.drawing.generated_layout());
    let sheet = &viewer.drawing.sheets[0];
    let r1 = &sheet.parts[1];
    assert_eq!(r1.name, "R1");
    assert!(r1.pins[0].start.distance(pos2(28.8, 12.8)) < 0.001);
    assert!(r1.pins[1].start.distance(pos2(44.8, 12.8)) < 0.001);
    assert_eq!(r1.pins[1].net, "out");
    let map = canvas::Map {
        center: Pos2::ZERO,
        offset: pos2(40., 40.),
        scale: 10.,
    };
    let signals = Signals {
        view: &app.view,
        data: &app.data,
        out: &app.run.project.measurements.visible,
        channels: &app.run.project.measurements.channels,
    };
    let _ = Context::default().run(Default::default(), |ctx| {
        let pick = |p| {
            canvas::pick(
                sheet,
                &map,
                &ctx.debug_painter(),
                map.at(p),
                Mode::Auto,
                &signals,
            )
        };
        assert_eq!(
            pick(r1.bounds.center()),
            Some(Hit::Signal("I(R1.p)".into()))
        );
        assert_eq!(pick(pos2(53., 12.8)), Some(Hit::Signal("V(out)".into())));
    });
    let path = dir.path().join("circuit.yacs_ckt");
    let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    raw["components"][1]["pins"]["n"] = json!("0");
    fs::write(path, raw.to_string()).unwrap();
    app.load_job(&file).unwrap();
    assert_eq!(app.run.drawing_issue, "drawing_mismatch");
    assert!(app.run.drawing.as_ref().unwrap().drawing.generated_layout());
}

#[test]
fn ltspice_model_notice() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App::default();
    let project = yacs::spice::Project::read(Path::new("../examples/ltspice/led.asc")).unwrap();
    app.open_spice(&project, dir.path()).unwrap();
    assert_eq!(app.message, "lt_hint");
    let drawing = &app.run.drawing.as_ref().unwrap().drawing;
    assert!(
        drawing
            .ltspice
            .as_ref()
            .unwrap()
            .iter()
            .any(|m| m.contains("20 pF"))
    );
    let q = &drawing.sheets[0].parts[3];
    assert_eq!(q.name, "Q1");
    assert_eq!(q.pins.len(), 3);
    assert!(
        q.pins
            .iter()
            .any(|p| p.net == "out" && p.current.as_deref() == Some("I(Q1.C)"))
    );
    let frame = Context::default().run(Default::default(), |ctx| app.show(ctx));
    assert!(frame.shapes.len() > 20);
}

#[test]
fn ltspice_nmos_bulk_and_saved_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("mos.asc");
    let raw = "Version 4
SHEET 1 800 600
SYMBOL nmos4 0 0 M0
SYMATTR InstName M1
SYMATTR Value NMOS
FLAG -48 0 D
FLAG 0 80 G
FLAG -48 96 0
FLAG -48 48 0
SYMBOL voltage 80 0 R0
SYMATTR InstName V1
SYMATTR Value 3
FLAG 80 16 G
FLAG 80 96 0
SYMBOL voltage 160 0 R0
SYMATTR InstName V2
SYMATTR Value 2
FLAG 160 16 D
FLAG 160 96 0";
    fs::write(&source, raw).unwrap();
    let output = dir.path().join("job");
    yacs::spice::Project::read(&source)
        .unwrap()
        .save(&output)
        .unwrap();
    fs::write(&source, raw.replace("FLAG -48 48 0", "FLAG -48 48 G")).unwrap();
    let err = yacs::spice::Project::read(&source).err().unwrap();
    assert!(format!("{err:#}").contains("bulk"));
    let job = Job::load(&output.join("simulation.yacs_sim")).unwrap();
    let channels = Channels::discover(job.clone()).unwrap();
    let viewer = Viewer::load(&job, &channels).unwrap();
    let m = &viewer.drawing.sheets[0].parts[0];
    assert_eq!(m.pins[0].net, "G");
    assert_eq!(m.pins[0].start, pos2(0., 16.));
    assert_eq!(m.pins[0].end.y, 16.);
    assert_eq!(m.pins[1].net, "D");
    assert_eq!(m.pins[2].net, "0");
}

/// Exercise actual pointer events, including the first and second node of a ΔV probe.
#[test]
fn delta_v_toolbar_measures_two_nodes_and_ground() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App::default();
    app.load_job(Path::new("../examples/divider/simulation.yacs_sim"))
        .unwrap();
    yacs::run(
        &app.run.project.job().unwrap(),
        dir.path(),
        &AtomicBool::new(false),
    )
    .unwrap();
    app.open(dir.path()).unwrap();
    app.reset_channels(crate::channels::Selection::Clear);
    app.desktop.panes.layout = crate::panes::Layout::Left;
    let ctx = Context::default();
    crate::design::setup(&ctx);
    let frame = |app: &mut crate::App, events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1080., 700.))),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    let click = |app: &mut crate::App, target: &str| {
        frame(app, vec![]);
        let output = frame(app, vec![]);
        let pos = if target == "ΔV" {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == target => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap()
        } else {
            let r = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == Color32::from_rgb(255, 255, 252) => Some(r.rect),
                    _ => None,
                })
                .unwrap();
            let sheet = &app.run.drawing.as_ref().unwrap().drawing.sheets[0];
            let bounds = sheet.bounds.expand(7.);
            let scale = (r.width() / bounds.width()).min(r.height() / bounds.height());
            let pin = sheet
                .parts
                .iter()
                .flat_map(|p| &p.pins)
                .find(|p| p.net == target)
                .unwrap();
            r.center() + (pin.start - bounds.center()) * scale
        };
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    for (a, b, expected) in [("in", "out", 2.5), ("out", "0", 2.5), ("0", "in", -5.)] {
        click(&mut app, "ΔV");
        assert!(app.run.drawing.as_ref().unwrap().mode == Mode::Difference);
        click(&mut app, a);
        assert_eq!(
            app.run.drawing.as_ref().unwrap().first,
            Some(format!("V({a})"))
        );
        let feedback = frame(&mut app, vec![]);
        assert!(feedback.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text().starts_with(&format!("+ V({a})")))));
        // A second click on the same electrical node must not discard the first point.
        click(&mut app, a);
        click(&mut app, b);
        let name = format!("V({a}) − V({b})");
        let curve = app
            .data
            .analog
            .iter()
            .find(|c| c.visible && c.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "missing {name}, hover: {}",
                    app.run.drawing.as_ref().unwrap().hover
                )
            });
        assert!((curve.points[0][1] - expected).abs() < 1e-10);
        assert!(!app.run.project.measurements.visible.index("V(0)").is_some());
        app.run.project.spec["recording"] = json!("selected");
        app.run.project.spec["output"]["analog"] = json!(["V(in)", "V(out)"]);
        let saved = app.run.project.job().unwrap();
        assert!(
            list(&saved.spec["voltage_differences"])
                .any(|p| p == &json!([format!("V({a})"), format!("V({b})")]))
        );
    }
}

#[test]
fn compact_toolbar_tools_are_not_duplicated_in_the_sheet_menu() {
    let ctx = Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App::default();
    app.preferences.selected = Some(Language::English);
    app.load_job(Path::new("../examples/mixed/simulation.yacs_sim"))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    yacs::run(
        &app.run.project.job().unwrap(),
        dir.path(),
        &AtomicBool::new(false),
    )
    .unwrap();
    app.open(dir.path()).unwrap();
    app.hide_left = false;
    app.desktop.panes.layout = crate::panes::Layout::Left;
    let visible = app.run.project.measurements.visible.clone();
    let frame = |app: &mut crate::App, events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(760., 500.))),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    let click = |app: &mut crate::App, key: &str| {
        frame(app, vec![]);
        let output = frame(app, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == key => {
                    let r = t.visual_bounding_rect();
                    assert!(s.clip_rect.expand(1.).contains_rect(r), "clipped {key}");
                    Some(r.center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {key}"));
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    click(&mut app, "0/1");
    assert!(app.run.drawing.as_ref().unwrap().mode == Mode::Logic);
    click(&mut app, "ΔV");
    let viewer = app.run.drawing.as_mut().unwrap();
    assert!(viewer.mode == Mode::Difference);
    viewer.click(
        Hit::Signal("V(clk)".into()),
        &mut app.run.project.measurements,
        &mut app.data,
    );
    assert!(viewer.first.is_some());
    frame(
        &mut app,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    let viewer = app.run.drawing.as_ref().unwrap();
    assert!(viewer.mode == Mode::Select && viewer.first.is_none());
    click(&mut app, "Schematic");
    frame(&mut app, vec![]);
    let menu = frame(&mut app, vec![]);
    let labels: Vec<_> = menu
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        })
        .collect();
    for tool in ["Select probe", "Probe logic", "Select"] {
        assert!(!labels.contains(&tool));
    }
    for tool in ["ΔV", "Fit sheet"] {
        assert_eq!(labels.iter().filter(|label| **label == tool).count(), 1);
    }
    click(&mut app, "Schematic");
    click(&mut app, "0/1");
    assert!(app.run.drawing.as_ref().unwrap().mode == Mode::Logic);
    click(&mut app, "V/A");
    assert!(app.run.drawing.as_ref().unwrap().mode == Mode::Auto);
    click(&mut app, "↖");
    assert!(ctx.fonts(|fonts| fonts.has_glyph(&FontId::proportional(15.), '↖')));
    assert!(app.run.drawing.as_ref().unwrap().mode == Mode::Select);
    assert_eq!(app.run.project.measurements.visible, visible);
}

#[test]
fn component_voltage_shortcuts_work_before_and_after_a_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App::default();
    app.load_job(Path::new("../examples/divider/simulation.yacs_sim"))
        .unwrap();
    app.reset_channels(crate::channels::Selection::Clear);
    app.run.project.measurements.channels.inspect("R1".into());
    app.desktop.panes.layout = crate::panes::Layout::Sheet;
    let ctx = Context::default();
    let frame = |app: &mut crate::App, modifiers, events| {
        ctx.run(
            RawInput {
                events,
                modifiers,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 800.))),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    let click = |app: &mut crate::App, button, modifiers| {
        frame(app, Modifiers::NONE, vec![]);
        let output = frame(app, Modifiers::NONE, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r) if r.stroke.color == Color32::from_rgb(0, 137, 166) => {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .unwrap();
        let hover = frame(app, modifiers, vec![Event::PointerMoved(pos)]);
        if modifiers.shift {
            for sign in ["+", "−"] {
                assert!(hover.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
                    if t.galley.text() == sign && t.visual_bounding_rect().center().distance(pos) < 160.)));
            }
        }
        for pressed in [true, false] {
            frame(
                app,
                modifiers,
                vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
            );
        }
    };
    click(&mut app, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(
        app.run.project.measurements.visible.to_value()["analog"],
        json!(["U(R1)"])
    );
    let path = dir.path().join("saved.yacs_sim");
    app.run.project.save_as(&path).unwrap();
    app.load_job(&path).unwrap();
    let job = app.run.project.job().unwrap();
    assert_eq!(job.spec["visible"]["analog"], json!(["U(R1)"]));
    assert!(!job.analog.contains(&"U(R1)".to_owned()));
    let results = dir.path().join("results");
    yacs::run(&job, &results, &AtomicBool::new(false)).unwrap();
    app.perform(crate::Action::ResultDir(results)).unwrap();
    app.run.project.measurements.channels.inspect("R1".into());
    assert_eq!(app.data.selection().to_value()["analog"], json!(["U(R1)"]));
    let curve = app.data.analog.iter().find(|c| c.visible).unwrap();
    assert_eq!(curve.quantity.unit(), "V");
    assert!(!curve.points.is_empty());
    assert!(curve.points.iter().all(|p| (p[1] - 2.5).abs() < 1e-10));
    let count = app.data.analog.len();
    click(&mut app, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(app.data.selection().to_value()["analog"], json!([]));
    click(&mut app, PointerButton::Middle, Modifiers::NONE);
    assert_eq!(app.data.selection().to_value()["analog"], json!(["U(R1)"]));
    assert_eq!(app.data.analog.len(), count);
    click(&mut app, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(app.data.selection().to_value()["analog"], json!([]));
    click(&mut app, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(
        app.data.selection().to_value()["analog"],
        json!(["I(R1.p)"])
    );

    // The published divider result contains V(out), but not V(in).
    app.perform(crate::Action::ResultDir(
        "../examples/divider/results".into(),
    ))
    .unwrap();
    let before = app.data.selection();
    app.run.project.measurements.channels.inspect("R1".into());
    click(&mut app, PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(app.data.selection(), before);
    assert_eq!(app.run.project.measurements.visible, before);
    assert!(app.run.drawing.as_ref().unwrap().hover.contains("U(R1)"));
    app.run.project.measurements.channels.inspect("R2".into());
    click(&mut app, PointerButton::Middle, Modifiers::NONE);
    let r2 = app.data.analog.iter().find(|c| c.name == "U(R2)").unwrap();
    assert!(r2.visible && (r2.points[0][1] - 2.5).abs() < 1e-10);
    assert!(
        app.data
            .analog
            .iter()
            .find(|c| c.name == "V(out)")
            .unwrap()
            .visible
    );
}

#[test]
fn component_voltages_use_pin_polarity_and_require_only_non_ground_nodes() {
    let mut job = Job::load(Path::new("../examples/diode-rc/simulation.yacs_sim")).unwrap();
    job.circuit["components"][1]["pins"] = json!({"p":"0","n":"out"});
    let channels = Channels::discover(job).unwrap();
    let mut data = Data::open(Path::new("../examples/divider/results")).unwrap();
    let visible = json!({"analog":["U(R1)", "U(D1)","U(C1)"],"digital":[]});
    data.apply_visibility(&SignalList::read(&visible), &channels);
    for (name, expected) in [("U(R1)", -2.5), ("U(D1)", 2.5), ("U(C1)", 2.5)] {
        let c = data.analog.iter().find(|c| c.name == name).unwrap();
        assert!(c.visible && (c.points[0][1] - expected).abs() < 1e-10);
    }
    let mut selected = json!({"recording":"selected", "output":{"analog":["V(out)"],"digital":[]}, "visible":visible});
    crate::channels::restrict_view(&mut selected, &channels);
    assert_eq!(selected["visible"], visible);
    selected["output"]["analog"] = json!(["I(D1.A)"]);
    crate::channels::restrict_view(&mut selected, &channels);
    assert_eq!(selected["visible"]["analog"], json!([]));
    let mut job = Job::load(Path::new("../examples/divider/simulation.yacs_sim")).unwrap();
    job.spec["visible"] = json!({"analog":["U(R1)"],"digital":[]});
    assert!(Job::from_spec(job.file, job.spec).is_err());
}

#[test]
fn right_click_and_selection_inspect_a_component_without_toggling_current() {
    let mut app = crate::App::default();
    app.load_job(Path::new("../examples/divider/simulation.yacs_sim"))
        .unwrap();
    let ctx = Context::default();
    let before = app.run.project.spec.clone();
    app.run.project.measurements.channels.selected = Some("R1".into());
    app.run.project.measurements.channels.properties = true;
    let mut frame = |events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 800.))),
                ..Default::default()
            },
            |ctx| app.show(ctx),
        )
    };
    frame(vec![]);
    let output = frame(vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.stroke.color == Color32::from_rgb(0, 137, 166) => {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap();
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "0/1"))
    );
    let visible = app.run.project.measurements.visible.clone();
    for button in [PointerButton::Secondary, PointerButton::Primary] {
        if button == PointerButton::Primary {
            app.run.drawing.as_mut().unwrap().select_tool();
        }
        app.run.project.measurements.channels.selected = None;
        for pressed in [true, false] {
            let _ = ctx.run(
                RawInput {
                    events: vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            );
        }
        assert_eq!(
            app.run.project.measurements.channels.selected.as_deref(),
            Some("R1")
        );
        assert_eq!(app.run.project.spec, before);
        assert_eq!(app.run.project.measurements.visible, visible);
    }
}

#[test]
fn schematic_context_opens_model_without_changing_probes() {
    let mut app = crate::App::default();
    app.load_job(Path::new("../examples/diode-rc/simulation.yacs_sim"))
        .unwrap();
    let ctx = Context::default();
    app.hide_left = false;
    app.run.project.measurements.channels.selected = Some("D1".into());
    app.run.project.measurements.channels.properties = true;
    let visible = app.run.project.measurements.visible.clone();
    let mut frame = |events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 800.))),
                ..Default::default()
            },
            |ctx| app.workspace(ctx, Language::English),
        )
    };
    frame(vec![]);
    let output = frame(vec![]);
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Model libraries"))
    );
    let pos = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.stroke.color == Color32::from_rgb(0, 137, 166) => {
                Some(r.rect.center())
            }
            _ => None,
        })
        .unwrap();
    let mut click = |pos, button| {
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        frame(vec![]);
        frame(vec![])
    };
    let menu = click(pos, PointerButton::Secondary);
    let edit = menu
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Edit model…" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    click(edit, PointerButton::Primary);
    assert!(app.editor.open);
    assert!(
        app.editor
            .title(Language::English)
            .contains("analog.yacs_lib")
    );
    assert_eq!(app.run.project.measurements.visible, visible);
}
