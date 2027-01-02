use super::*;
/// Verify that duration toolbar converts minutes and hours and rejects bad input.
#[test]
fn duration_toolbar_converts_minutes_and_hours_and_rejects_bad_input() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::Example("counter")).unwrap();
    let labels = click(&ctx, &mut app, &["µs"]);
    for unit in ["ps", "ns", "µs", "ms", "s", "Minuten", "Stunden"] {
        assert!(labels.contains_key(unit), "missing {unit}");
    }
    click(&ctx, &mut app, &["Minuten", "1"]);
    replace_text(&ctx, &mut app, "1,5");
    assert_eq!(app.run.project.spec["analysis"]["stop"], "90 s");
    click(&ctx, &mut app, &["min", "Stunden"]);
    assert_eq!(app.run.project.spec["analysis"]["stop"], "5400 s");
    click(&ctx, &mut app, &["1,5"]);
    replace_text(&ctx, &mut app, "0");
    assert_eq!(
        app.perform(crate::Action::Start).unwrap_err().to_string(),
        "invalid_duration"
    );
    assert!(!app.run.busy());
    replace_text(&ctx, &mut app, "0.5");
    assert_eq!(app.run.project.spec["analysis"]["stop"], "1800 s");
}

/// Verify that example opens ready to run and duration updates the job.
#[test]
fn example_opens_ready_to_run_and_duration_updates_the_job() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        ..Default::default()
    };
    app.perform(crate::Action::Example("counter")).unwrap();
    assert!(app.step.is_none() && app.dialog.is_none() && app.hide_left);
    let labels = click(&ctx, &mut app, &[]);
    for absent in [
        "Simulation prüfen",
        "Simulationseinstellungen…",
        "YACS",
        "Einführung beenden",
    ] {
        assert!(!labels.contains_key(absent));
    }
    app.run.project.automatic = true;
    let dir = tempfile::tempdir().unwrap();
    app.results = dir.path().to_owned();
    click(&ctx, &mut app, &["1"]);
    replace_text(&ctx, &mut app, "500");
    click(&ctx, &mut app, &["µs", "ns"]);
    assert_eq!(app.run.project.spec["analysis"]["stop"], "500 ns");
    assert!((app.run.project.job().unwrap().max_step - 5e-9).abs() < 1e-18);
    assert_eq!(app.run.project.original["analysis"]["stop"], "1 us");
    let dialog = click(&ctx, &mut app, &["⚙  Einstellungen"]);
    assert!(app.dialog.is_some());
    assert!(!dialog.contains_key("Endzeit"));
    click(
        &ctx,
        &mut app,
        &["Abbrechen", "Messkanäle (9)", "Alle abwählen"],
    );
    assert_eq!(app.run.project.measurements.channel_count(), 0);
    click(&ctx, &mut app, &["▶ Simulieren"]);
    let start = std::time::Instant::now();
    while app.run.busy() {
        assert!(start.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(20));
        click(&ctx, &mut app, &[]);
    }
    assert_eq!(app.data.meta["status"], "completed");
    assert!(
        app.data
            .analog
            .iter()
            .all(|c| !c.visible && !c.points.is_empty())
    );
    assert!(
        app.data
            .digital
            .iter()
            .all(|c| !c.visible && !c.events.is_empty())
    );
    let result = app.data.dir.clone();
    click(&ctx, &mut app, &["V(clk)"]);
    assert_eq!(app.run.project.measurements.channel_count(), 1);
    assert!(
        app.data
            .analog
            .iter()
            .any(|c| c.visible && c.name == "V(clk)")
    );
    assert_eq!(app.data.dir, result);
    click(&ctx, &mut app, &["Auswahl zurücksetzen"]);
    assert_eq!(app.run.project.measurements.channel_count(), 9);
}

/// Verify that one click demo runs without the tour.
#[test]
fn one_click_demo_runs_without_the_tour() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::App {
        preferences: Preferences::load(None, "de"),
        results: dir.path().to_owned(),
        ..Default::default()
    };
    app.desktop.panes.layout = crate::panes::Layout::Sheet;
    click(
        &ctx,
        &mut app,
        &["▶ Beispiel ausprobieren – TTL-Zähler mit LED"],
    );
    let start = std::time::Instant::now();
    while app.run.busy() {
        assert!(start.elapsed().as_secs() < 30);
        std::thread::sleep(std::time::Duration::from_millis(20));
        click(&ctx, &mut app, &[]);
    }
    assert!(app.step.is_none() && app.dialog.is_none() && app.failure.is_none());
    assert_eq!(app.data.meta["status"], "completed");
    assert_eq!(app.desktop.panes.layout, crate::panes::Layout::Left);
    assert!(app.data.analog.len() > 5 && app.data.digital.len() > 4);
    assert_eq!(
        app.data.selection(),
        crate::channels::initial(&app.run.project.original)
    );
}

/// Verify that simulation settings use the window width and keep actions visible.
#[test]
fn simulation_settings_use_the_window_width_and_keep_actions_visible() {
    use eframe::egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
    for locale in ["de", "en"] {
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, locale),
            ..Default::default()
        };
        app.load_job(Path::new("../examples/divider/simulation.yacs_sim"))
            .unwrap();
        app.simulation_settings();
        let lang = app.preferences.language();
        for size in [
            vec2(1180., 650.),
            vec2(760., 500.),
            vec2(540., 650.),
            vec2(1600., 900.),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let mut frame = || {
                ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| app.show(ctx),
                )
            };
            frame();
            frame();
            let output = frame();
            let bounds = |key: &str| {
                let label = lang.t(key);
                let (rect, clip) = output
                    .shapes
                    .iter()
                    .rev()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == label => {
                            Some((t.visual_bounding_rect(), s.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label} at {size:?}"));
                assert!(
                    screen.intersect(clip).expand(1.).contains_rect(rect),
                    "{label} clipped at {size:?} {rect:?} {clip:?}"
                );
                rect
            };
            let parameters = bounds("job");
            bounds("auto_step");
            let recording = bounds("recording");
            let apply = bounds("apply");
            bounds("record_selected");
            bounds("choose_output");
            bounds("dismiss");
            bounds("OK");
            if size.x >= 760. {
                assert!(recording.left() > parameters.left() + 300.);
                assert!((recording.top() - parameters.top()).abs() < 5.);
                assert!(apply.right() - parameters.left() > 0.75 * size.x.min(1180.));
            } else {
                assert!(recording.top() > parameters.bottom());
                assert!((recording.left() - parameters.left()).abs() < 5.);
            }
        }
    }
}

/// Verify that recording dialog is independent of visible traces.
#[test]
fn recording_dialog_is_independent_of_visible_traces() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "en"),
        ..Default::default()
    };
    app.load_job(Path::new("../examples/divider/simulation.yacs_sim"))
        .unwrap();
    let initial = app.run.project.job().unwrap().analog;
    let settings = "⚙  Settings";
    let selected = "Record selected signals only";
    click(
        &ctx,
        &mut app,
        &[settings, selected, "Deselect all", "Cancel"],
    );
    assert_eq!(app.run.project.job().unwrap().analog, initial);
    click(
        &ctx,
        &mut app,
        &[settings, selected, "Deselect all", "V(out)", "OK"],
    );
    assert!(app.dialog.is_none());
    assert_eq!(app.run.project.job().unwrap().analog, ["V(out)"]);
    assert!(!app.run.project.measurements.channels.records("I(R1.p)"));
    app.reset_channels(crate::channels::Selection::Clear);
    assert_eq!(app.run.project.job().unwrap().analog, ["V(out)"]);
    app.reset_channels(crate::channels::Selection::Restore);
    assert_eq!(app.run.project.measurements.channel_count(), 1);
    click(&ctx, &mut app, &[settings, "Record all signals", "OK"]);
    assert_eq!(app.run.project.job().unwrap().analog, initial);
}

/// Verify that simulation dialog applies only confirmed edits.
#[test]
fn simulation_dialog_applies_only_confirmed_edits() {
    let ctx = eframe::egui::Context::default();
    crate::design::setup(&ctx);
    let mut app = crate::App {
        preferences: Preferences::load(None, "en"),
        ..Default::default()
    };
    app.load_job(Path::new("../examples/rc/simulation.yacs_sim"))
        .unwrap();
    let original = app.run.project.spec.clone();
    let settings = "⚙  Settings";
    let automatic = "Automatic maximum step size";
    click(&ctx, &mut app, &[settings, automatic, "Cancel"]);
    assert!(!app.run.project.automatic && app.dialog.is_none());
    assert_eq!(app.run.project.spec, original);
    click(&ctx, &mut app, &[settings, automatic, "Apply"]);
    assert!(app.run.project.automatic && app.dialog.is_some());
    click(&ctx, &mut app, &[automatic, "Cancel"]);
    assert!(app.run.project.automatic && app.dialog.is_none());
    click(&ctx, &mut app, &[settings, automatic, "OK"]);
    assert!(!app.run.project.automatic && app.dialog.is_none());
}
