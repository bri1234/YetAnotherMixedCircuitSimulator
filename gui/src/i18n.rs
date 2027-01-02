//! Language selection and embedded desktop translations.
use eframe::egui::Ui;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};

/// UI text indexed by stable identifiers shared across translations.
type Catalog = BTreeMap<String, String>;
static ENGLISH: LazyLock<Catalog> = LazyLock::new(|| {
    toml::from_str(include_str!("../locales/en.toml")).expect("English UI catalog")
});
static GERMAN: LazyLock<Catalog> = LazyLock::new(|| {
    toml::from_str(include_str!("../locales/de.toml")).expect("German UI catalog")
});

/// A resolved language for one frame, independent of the simulation worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    German,
}
impl Language {
    /// Accept regional BCP 47 tags and common Unix locale names.
    fn from_locale(locale: &str) -> Self {
        if locale
            .split(['-', '_', '.', '@'])
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("de"))
        {
            Self::German
        } else {
            Self::English
        }
    }
    fn catalog(self) -> &'static Catalog {
        match self {
            Self::German => &GERMAN,
            Self::English => &ENGLISH,
        }
    }

    /// Menu entries and toolbar buttons share the same short description.
    pub fn tip(self, key: &str) -> &'static str {
        let id = format!("hover_{key}");
        self.catalog()
            .get(&id)
            .or_else(|| ENGLISH.get(&id))
            .map(String::as_str)
            .unwrap_or_else(|| {
                debug_assert!(false, "missing tooltip: {id}");
                ""
            })
    }

    /// Return the original text for unknown diagnostic codes and external messages.
    pub fn t(self, key: &str) -> &str {
        lookup(self.catalog(), key)
    }
}
/// Use English when a translation is missing or empty.
fn lookup<'a>(catalog: &'a Catalog, key: &'a str) -> &'a str {
    catalog
        .get(key)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| ENGLISH.get(key))
        .map(String::as_str)
        .unwrap_or(key)
}

/// User preference stored separately from circuit and solver settings.
pub struct Preferences {
    pub(crate) selected: Option<Language>,
    system: Language,
    file: Option<PathBuf>,
    pub(crate) save_failed: bool,
}
impl Default for Preferences {
    /// Read the OS language once and apply any saved override.
    fn default() -> Self {
        let file = dirs::config_dir().map(|p| p.join("YetAnotherCircuitSim").join("language"));
        Self::load(file, &sys_locale::get_locale().unwrap_or_default())
    }
}
impl Preferences {
    /// Unknown or unreadable preferences revert to automatic selection.
    fn load(file: Option<PathBuf>, locale: &str) -> Self {
        let saved = file.as_ref().and_then(|path| fs::read_to_string(path).ok());
        let selected = match saved.as_deref().map(str::trim) {
            Some("de") => Some(Language::German),
            Some("en") => Some(Language::English),
            _ => None,
        };
        Self {
            selected,
            system: Language::from_locale(locale),
            file,
            save_failed: false,
        }
    }
    /// Resolve automatic selection without changing the saved choice.
    pub fn language(&self) -> Language {
        self.selected.unwrap_or(self.system)
    }
    /// Apply changes immediately even when the configuration folder is read-only.
    pub(crate) fn select(&mut self, choice: Option<Language>) {
        self.selected = choice;
        let code = match choice {
            None => "auto",
            Some(Language::English) => "en",
            Some(Language::German) => "de",
        };
        self.save_failed = self
            .file
            .as_deref()
            .is_none_or(|path| save(path, code).is_err());
    }
    /// Show native language names so the switch is usable in either language.
    pub fn picker(&self, ui: &mut Ui, selected: &mut Option<Language>) {
        ui.horizontal_wrapped(|ui| {
            ui.label(self.language().t("language"));
            ui.radio_value(selected, None, self.language().t("automatic"));
            ui.radio_value(selected, Some(Language::German), "Deutsch");
            ui.radio_value(selected, Some(Language::English), "English");
        });
        if self.save_failed {
            ui.colored_label(
                eframe::egui::Color32::GOLD,
                self.language().t("save_language_failed"),
            );
        }
    }
}
/// Replace the small preference file atomically.
fn save(path: &Path, code: &str) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    writeln!(tmp, "{code}")?;
    tmp.persist(path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Cover Windows and Unix locale forms as well as missing translations.
    #[test]
    fn fallback() {
        for name in ["de-DE", "de_AT.UTF-8", "DE", "de-CH"] {
            assert_eq!(Language::from_locale(name), Language::German);
        }
        for name in ["en-US", "fr-FR", "C", ""] {
            assert_eq!(Language::from_locale(name), Language::English);
        }
        assert_eq!(lookup(&Catalog::new(), "settings"), "Settings");
        assert_eq!(Language::German.t("NEW_CODE"), "NEW_CODE");
    }
    /// Simulate a restart with a new system language and a saved preference.
    #[test]
    fn remember() {
        let dir = tempfile::tempdir().unwrap();
        let file = Some(dir.path().join("settings/language"));
        let mut preferences = Preferences::load(file.clone(), "de-DE");
        assert_eq!(preferences.language(), Language::German);
        preferences.select(Some(Language::English));
        assert_eq!(preferences.language(), Language::English);
        let mut loaded = Preferences::load(file.clone(), "de-DE");
        assert_eq!(loaded.language(), Language::English);
        loaded.select(None);
        assert_eq!(loaded.language(), Language::German);
        assert_eq!(Preferences::load(file, "en-GB").selected, None);
    }
    /// Both shipped catalogs must cover every label and preserve format arguments.
    #[test]
    fn catalogs() {
        assert_eq!(
            ENGLISH.keys().collect::<Vec<_>>(),
            GERMAN.keys().collect::<Vec<_>>()
        );
        for (key, value) in ENGLISH.iter() {
            assert!(!value.is_empty() && !GERMAN[key].is_empty());
            for token in ["{folder}", "{changes}", "{step}", "{count}"] {
                assert_eq!(
                    value.matches(token).count(),
                    GERMAN[key].matches(token).count(),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn workspace_and_editor_labels_fit_small_windows() {
        use eframe::egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
        for locale in ["de", "en"] {
            let mut app = crate::App {
                preferences: Preferences::load(None, locale),
                ..Default::default()
            };
            app.load_job(Path::new("../examples/counter/simulation.yacs_sim"))
                .unwrap();
            let lang = app.preferences.language();
            for size in [vec2(760., 500.), vec2(1180., 650.)] {
                let ctx = Context::default();
                crate::design::setup(&ctx);
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for editor in [false, true] {
                    let mut frame = || {
                        ctx.run(
                            RawInput {
                                screen_rect: Some(screen),
                                ..Default::default()
                            },
                            |ctx| {
                                if editor {
                                    app.editor.show(ctx, lang, &[])
                                } else {
                                    app.show(ctx)
                                }
                            },
                        )
                    };
                    frame();
                    let output = frame();
                    let keys: &[&str] = if editor {
                        &["open_library", "undo", "save"]
                    } else {
                        &[
                            "menu_file",
                            "menu_tools",
                            "start",
                            "duration",
                            if locale == "de" {
                                "⚙  Einstellungen"
                            } else {
                                "⚙  Settings"
                            },
                            "F5",
                            "1",
                            "µs",
                            if locale == "de" {
                                "Messkanäle (9)"
                            } else {
                                "Channels (9)"
                            },
                            "fit_sheet",
                        ]
                    };
                    for key in keys {
                        let label = lang.t(key);
                        assert!(output.shapes.iter().any(|s| {
                            matches!(&s.shape, Shape::Text(t) if t.galley.text() == label &&
                                s.clip_rect.intersect(screen).expand(1.).contains_rect(t.visual_bounding_rect()))
                        }), "{label} missing or clipped at {size:?}");
                    }
                }
            }
        }
    }

    fn click(
        ctx: &eframe::egui::Context,
        app: &mut crate::App,
        controls: &[&str],
    ) -> BTreeMap<String, eframe::egui::Pos2> {
        use eframe::egui::{Event, Modifiers, PointerButton, RawInput, Shape};

        let mut frame = |events| {
            let input = RawInput {
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.show(ctx))
                .shapes
                .into_iter()
                .filter_map(|s| {
                    if let Shape::Text(t) = s.shape {
                        Some((
                            t.galley.text().to_owned(),
                            t.visual_bounding_rect().center(),
                        ))
                    } else {
                        None
                    }
                })
                .collect::<BTreeMap<_, _>>()
        };
        frame(vec![]);
        let mut labels = frame(vec![]);
        for key in controls {
            let pos = *labels
                .get(*key)
                .unwrap_or_else(|| panic!("missing {key}: {:?}", labels.keys()));
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            frame(vec![]);
            labels = frame(vec![]);
        }
        labels
    }

    #[test]
    fn hover_explains_buttons_and_menu_items_without_starting_a_run() {
        use eframe::egui::{Context, Event, RawInput, Shape};
        for locale in ["de", "en"] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            let mut app = crate::App {
                preferences: Preferences::load(None, locale),
                ..Default::default()
            };
            app.perform(crate::Action::Example("counter")).unwrap();
            let l = app.preferences.language();
            for (menu, key) in [(false, "start"), (true, "validate_job")] {
                let controls = [l.t("job")];
                let labels = click(&ctx, &mut app, if menu { &controls } else { &[] });
                let pos = labels[l.t(key)];
                // egui derives movement from recent pointer samples.
                let time = ctx.input(|i| i.time) + 0.3;
                for i in 0..4 {
                    let _ = ctx.run(
                        RawInput {
                            time: Some(time + i as f64 * 0.02),
                            events: vec![Event::PointerMoved(
                                pos - eframe::egui::vec2(0., (3 - i) as f32 * 2.),
                            )],
                            ..Default::default()
                        },
                        |ctx| app.show(ctx),
                    );
                }
                let mut visible = false;
                for delay in [0.2, 1., 1.1, 1.2] {
                    let output = ctx.run(
                        RawInput {
                            time: Some(time + delay),
                            ..Default::default()
                        },
                        |ctx| app.show(ctx),
                    );
                    visible |= output.shapes.iter().any(
                        |s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == l.tip(key)),
                    );
                }
                assert!(visible, "missing tooltip for {key} ({locale})");
                assert!(app.run.worker.is_none() && app.message.is_empty());
            }
        }
    }

    #[test]
    fn sidebar_toggle_close_and_view_menu_stay_in_sync() {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::Example("counter")).unwrap();
        for right in [false, true] {
            app.desktop.reverse = right;
            let open = click(&ctx, &mut app, &["Messkanäle (9)"]);
            assert!(!app.hide_left);
            assert!(open.contains_key("Alle abwählen"));
            click(&ctx, &mut app, &["×"]);
            assert!(app.hide_left);
            click(&ctx, &mut app, &["Ansicht", "Messkanäle"]);
            assert!(!app.hide_left);
            click(&ctx, &mut app, &["Messkanäle (9)"]);
            assert!(app.hide_left);
            assert_eq!(app.run.channel_count(), 9);
        }
        assert!(ctx.fonts(|fonts| fonts.has_glyph(&eframe::egui::FontId::proportional(15.), '⚙')));
    }

    #[test]
    fn properties_panel_filters_parts_independently_of_the_channels() {
        use eframe::egui::{Context, Pos2, RawInput, Rect, vec2};
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::Example("counter")).unwrap();
        let initial = app.run.visible.clone();
        let resize = |app: &mut crate::App, size| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            );
        };
        resize(&mut app, vec2(1300., 800.));
        let channels = click(&ctx, &mut app, &["Messkanäle (9)"]);
        assert!(!channels.contains_key("TTL-Zähler mit LED"));
        assert!(!channels.contains_key("Bauteile und Anschlüsse"));
        let both = click(&ctx, &mut app, &["Ansicht", "Eigenschaften"]);
        assert!(both["Messkanal suchen"].x < 300.);
        assert!(both["Bauteile und Anschlüsse"].x > 1000.);
        click(&ctx, &mut app, &["Bauteil, Modell oder Wert"]);
        replace_text(&ctx, &mut app, "r1");
        let labels = click(&ctx, &mut app, &["R1   resistor"]);
        assert!(!labels.contains_key("C1   capacitor"));
        assert!(labels.contains_key("Im Schaltplan zeigen"));
        assert!(labels["Anschlüsse"].y > labels["R1   resistor"].y);
        assert!(labels.contains_key("1 kOhm"));
        assert_eq!(app.run.channels.selected.as_deref(), Some("R1"));
        assert_eq!(app.run.channels.filter(), "");
        resize(&mut app, vec2(760., 500.));
        let narrow = click(&ctx, &mut app, &[]);
        assert!(narrow.contains_key("Bauteile und Anschlüsse"));
        assert!(!narrow.contains_key("Messkanal suchen"));
        let channels = click(&ctx, &mut app, &["Messkanäle (9)"]);
        assert!(channels.contains_key("Messkanal suchen"));
        assert!(!channels.contains_key("Bauteile und Anschlüsse"));
        assert_eq!(app.run.visible, initial);
    }

    fn replace_text(ctx: &eframe::egui::Context, app: &mut crate::App, value: &str) {
        use eframe::egui::{Event, Key, Modifiers, RawInput};
        let _ = ctx.run(
            RawInput {
                events: vec![
                    Event::Key {
                        key: Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    },
                    Event::Text(value.to_owned()),
                ],
                ..Default::default()
            },
            |ctx| app.show(ctx),
        );
    }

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
        assert_eq!(app.run.spec["analysis"]["stop"], "90 s");
        click(&ctx, &mut app, &["min", "Stunden"]);
        assert_eq!(app.run.spec["analysis"]["stop"], "5400 s");
        click(&ctx, &mut app, &["1,5"]);
        replace_text(&ctx, &mut app, "0");
        assert_eq!(
            app.perform(crate::Action::Start).unwrap_err().to_string(),
            "invalid_duration"
        );
        assert!(app.run.worker.is_none());
        replace_text(&ctx, &mut app, "0.5");
        assert_eq!(app.run.spec["analysis"]["stop"], "1800 s");
    }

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
        app.run.automatic = true;
        let dir = tempfile::tempdir().unwrap();
        app.results = dir.path().to_owned();
        click(&ctx, &mut app, &["1"]);
        replace_text(&ctx, &mut app, "500");
        click(&ctx, &mut app, &["µs", "ns"]);
        assert_eq!(app.run.spec["analysis"]["stop"], "500 ns");
        assert!((app.run.job().unwrap().max_step - 5e-9).abs() < 1e-18);
        assert_eq!(app.run.original["analysis"]["stop"], "1 us");
        let dialog = click(&ctx, &mut app, &["⚙  Einstellungen"]);
        assert!(app.dialog.is_some());
        assert!(!dialog.contains_key("Endzeit"));
        click(
            &ctx,
            &mut app,
            &["Abbrechen", "Messkanäle (9)", "Alle abwählen"],
        );
        assert_eq!(app.run.channel_count(), 0);
        click(&ctx, &mut app, &["▶ Simulieren"]);
        let start = std::time::Instant::now();
        while app.run.worker.is_some() {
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
        assert_eq!(app.run.channel_count(), 1);
        assert!(
            app.data
                .analog
                .iter()
                .any(|c| c.visible && c.name == "V(clk)")
        );
        assert_eq!(app.data.dir, result);
        click(&ctx, &mut app, &["Auswahl zurücksetzen"]);
        assert_eq!(app.run.channel_count(), 9);
    }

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
        while app.run.worker.is_some() {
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
            crate::channels::initial(&app.run.original)
        );
    }

    #[test]
    fn result_actions_are_in_the_file_and_view_menus() {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::ResultDir(
            "../examples/divider/results".into(),
        ))
        .unwrap();
        let labels = click(&ctx, &mut app, &[]);
        for key in [
            "Meldungen  0",
            "Warnungen  0",
            "Simulationsprotokoll",
            "Laufstatistik",
        ] {
            assert!(labels.contains_key(key));
        }
        for key in ["Ergebnisse neu laden", "Neu laden", "Schrittdiagnose"] {
            assert!(!labels.contains_key(key));
        }

        app.desktop.panes.layout = crate::panes::Layout::Sheet;
        let toggle = ["Ansicht", "Schrittdiagnose"];
        click(&ctx, &mut app, &toggle);
        assert!(app.run.diagnostics);
        assert_eq!(app.desktop.panes.layout, crate::panes::Layout::Left);
        click(&ctx, &mut app, &toggle);
        assert!(!app.run.diagnostics);

        let visible = app.data.selection();
        app.data.stats = serde_json::Value::Null;
        click(&ctx, &mut app, &["Datei", "Ergebnisse neu laden"]);
        assert!(app.data.stats.is_object());
        assert_eq!(app.data.selection(), visible);
    }

    #[test]
    fn run_statistics_toggle_and_show_only_available_measurements() {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.open(Path::new("../examples/divider/results"));
        let tab = "Laufstatistik";
        let labels = click(&ctx, &mut app, &[tab]);
        assert_eq!(app.console, Some("statistics"));
        assert!(labels.contains_key("2.0000 ms"));
        assert!(labels.contains_key("1.0000 ms"));
        assert!(labels["Akzeptierte Schritte"].x > labels["Berechnungsdauer"].x);
        click(&ctx, &mut app, &[tab]);
        assert_eq!(app.console, None);
        app.open(Path::new("../examples/digital/results"));
        let labels = click(&ctx, &mut app, &[tab]);
        assert!(labels.contains_key("—"));
        assert!(labels.contains_key("4"));
        assert!(!labels.contains_key("null"));
        click(&ctx, &mut app, &["Simulationsprotokoll"]);
        assert_eq!(app.console, Some("log"));
        app.data.stats = serde_json::Value::Null;
        click(&ctx, &mut app, &[tab]);
        assert_eq!(app.console, Some("log"));
    }

    #[test]
    fn run_statistics_fit_the_smallest_window() {
        use eframe::egui::{Context, Pos2, RawInput, Rect, Shape, vec2};
        for locale in ["de", "en"] {
            let ctx = Context::default();
            crate::design::setup(&ctx);
            let mut app = crate::App {
                preferences: Preferences::load(None, locale),
                ..Default::default()
            };
            app.open(Path::new("../examples/divider/results"));
            let l = app.preferences.language();
            app.console = Some("statistics");
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(760., 500.));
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
            for key in [
                "statistics",
                "runtime",
                "simulated_time",
                "min_step",
                "max_step",
                "accepted",
                "rejected",
                "iterations",
                "convergence_failures",
                "events",
            ] {
                let name = l.t(key);
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                    Shape::Text(t) if t.galley.text() == name && screen.intersect(s.clip_rect).expand(1.).contains_rect(t.visual_bounding_rect())
                )), "missing or clipped {name}");
            }
        }
    }

    #[test]
    fn result_layouts_keep_traces_in_view() {
        use crate::panes::Layout;
        use eframe::egui::{Color32, Context, Pos2, RawInput, Rect, Shape, vec2};
        for locale in ["de", "en"] {
            let mut app = crate::App {
                preferences: Preferences::load(None, locale),
                ..Default::default()
            };
            app.perform(crate::Action::ResultDir(
                "../examples/divider/results".into(),
            ))
            .unwrap();
            for size in [vec2(760., 500.), vec2(1180., 650.), vec2(1600., 900.)] {
                let ctx = Context::default();
                crate::design::setup(&ctx);
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for mode in [Layout::Above, Layout::Left, Layout::Plots] {
                    app.desktop.panes.layout = mode;
                    let mut paint = || {
                        ctx.run(
                            RawInput {
                                screen_rect: Some(screen),
                                ..Default::default()
                            },
                            |ctx| app.show(ctx),
                        )
                    };
                    paint();
                    let output = paint();
                    let button = |label: &str| {
                        output
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                Shape::Text(t) if t.galley.text() == label => {
                                    Some(t.visual_bounding_rect())
                                }
                                _ => None,
                            })
                            .unwrap_or_else(|| panic!("missing {label} at {size:?}"))
                    };
                    let l = app.preferences.language();
                    assert!(screen.contains_rect(button(l.t("hide_all_traces"))));
                    let channels = button(&format!(
                        "{} ({})",
                        l.t("channels"),
                        app.run.channel_count()
                    ));
                    // Font metrics determine whether the caption fits in narrow windows.
                    let settings = if size.x == 760.
                        && output
                            .shapes
                            .iter()
                            .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "⚙"))
                    {
                        button("⚙")
                    } else {
                        button(&format!("⚙  {}", l.t("settings")))
                    };
                    assert!(screen.contains_rect(settings) && channels.right() < settings.left());
                    assert!((settings.center().y - button(l.t("start")).center().y).abs() < 5.);
                    let rows = output
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            Shape::Rect(r) if r.fill == Color32::from_rgb(15, 24, 35) => {
                                Some(s.clip_rect.intersect(r.rect))
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(rows.len(), 2, "{size:?} {mode:?}");
                    assert!(
                        rows.iter().all(|row| row.width() > 265.
                            && row.height() > 57.
                            && screen.contains_rect(*row)),
                        "{locale} {size:?} {mode:?} {rows:?}"
                    );
                    if size.x >= 1180. {
                        for key in ["plan_left", "plan_above", "plots_only", "sheet_only"] {
                            let name = app.preferences.language().t(key);
                            assert!(output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == name && screen.contains_rect(t.visual_bounding_rect()))), "{name} {size:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn drag_overlay_split_and_save_analog_plots() {
        use eframe::egui::{
            Color32, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
        };
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::ResultDir(
            "../examples/divider/results".into(),
        ))
        .unwrap();
        app.desktop.panes.layout = crate::panes::Layout::Plots;
        app.hide_left = true;
        let cursors = app.view.cursor;
        let selection = app.data.selection();
        let frame = |app: &mut crate::App, events| {
            ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 680.))),
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            )
        };
        let rows = |out: &eframe::egui::FullOutput| {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == Color32::from_rgb(15, 24, 35) => Some(r.rect),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let label = |out: &eframe::egui::FullOutput, key: &str| {
            out.shapes
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == key => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let mouse = |pos, button, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let primary = PointerButton::Primary;
        let drag = |app: &mut crate::App, from, to, hint: &str| {
            frame(app, mouse(from, primary, true));
            let preview = frame(app, vec![Event::PointerMoved(to)]);
            assert!(
                preview
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text().contains(hint))),
                "missing preview {hint}"
            );
            frame(app, mouse(to, primary, false));
            frame(app, vec![])
        };
        frame(&mut app, vec![]);
        let initial = frame(&mut app, vec![]);
        assert_eq!(rows(&initial).len(), 2);
        let merged = drag(
            &mut app,
            label(&initial, "V(out)"),
            rows(&initial)[1].center(),
            "Hier zusammen anzeigen",
        );
        assert_eq!(rows(&merged).len(), 1);
        assert_eq!(
            app.run.spec["plot_groups"],
            serde_json::json!([["I(R1.p)", "V(out)"]])
        );
        assert_eq!(app.view.cursor, cursors);
        assert_eq!(app.data.selection(), selection);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("overlay.yacs_sim");
        app.run.save_as(&path).unwrap();
        app.run.load(&path).unwrap();
        assert_eq!(rows(&frame(&mut app, vec![])).len(), 1);
        let split = drag(
            &mut app,
            label(&merged, "V(out)"),
            rows(&merged)[0].center_top() + vec2(0., 2.),
            "Hier eigenes Diagramm",
        );
        assert_eq!(rows(&split).len(), 2);
        assert_eq!(
            app.run.spec["plot_groups"],
            serde_json::json!([["V(out)"], ["I(R1.p)"]])
        );
        let merged = drag(
            &mut app,
            label(&split, "I(R1.p)"),
            rows(&split)[0].center(),
            "Hier zusammen anzeigen",
        );
        let open_menu = |app: &mut crate::App, at| {
            frame(app, mouse(at, PointerButton::Secondary, true));
            frame(app, mouse(at, PointerButton::Secondary, false));
            frame(app, vec![])
        };
        let menu = open_menu(&mut app, label(&merged, "V(out)"));
        let at = label(&menu, "In eigenes Diagramm verschieben");
        for down in [true, false] {
            frame(&mut app, mouse(at, primary, down));
        }
        let split = frame(&mut app, vec![]);
        assert_eq!(rows(&split).len(), 2);
        let menu = open_menu(&mut app, label(&split, "V(out)"));
        let at = label(&menu, "In anderes Diagramm verschieben");
        frame(&mut app, vec![Event::PointerMoved(at)]);
        frame(&mut app, vec![]);
        let submenu = frame(&mut app, vec![]);
        let target = label(&submenu, "I(R1.p)");
        assert_ne!(target, label(&split, "I(R1.p)"));
        for down in [true, false] {
            frame(&mut app, mouse(target, primary, down));
        }
        let merged = frame(&mut app, vec![]);
        assert_eq!(rows(&merged).len(), 1);
        assert!(label(&merged, "2.50 V").x < rows(&merged)[0].center().x);
        assert!(label(&merged, "2.50 mA").x > rows(&merged)[0].center().x);
        let close = label(&merged, "×");
        for down in [true, false] {
            frame(&mut app, mouse(close, primary, down));
        }
        assert!(!app.data.analog[0].visible && app.data.analog[1].visible);
        app.perform(crate::Action::Recommend).unwrap();
        assert_eq!(rows(&frame(&mut app, vec![])).len(), 1);
        assert_eq!(app.view.cursor, cursors);
        assert_eq!(app.data.selection(), selection);
    }

    #[test]
    fn edit_a_bus_on_existing_results_without_rerunning() {
        use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};
        let ctx = Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::ResultDir(
            "../examples/digital/results".into(),
        ))
        .unwrap();
        app.reset_channels(crate::channels::Selection::Clear);
        let labels = click(&ctx, &mut app, &["+ Bus", "a", "b"]);
        let pointer = |app: &mut crate::App, pos, button, pressed: Option<bool>| {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = pressed {
                events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| app.show(ctx),
            );
        };
        let primary = PointerButton::Primary;
        pointer(&mut app, labels["a"], primary, Some(true));
        pointer(&mut app, labels["b"], primary, None);
        pointer(&mut app, labels["b"], primary, Some(false));
        click(&ctx, &mut app, &["Erstellen"]);
        assert_eq!(app.run.channels.buses[0].bits, ["b", "a"]);
        assert_eq!(app.data.digital[3].at(0., 0, 2), "0x1");
        assert!(app.data.digital[..3].iter().all(|c| !c.visible));

        let menu = |app: &mut crate::App| {
            app.reset_channels(crate::channels::Selection::Clear);
            let pos = click(&ctx, app, &[])["Bus"];
            for pressed in [true, false] {
                pointer(app, pos, PointerButton::Secondary, Some(pressed));
            }
        };
        menu(&mut app);
        click(
            &ctx,
            &mut app,
            &["Bus bearbeiten", "Reihenfolge umkehren", "Übernehmen"],
        );
        assert_eq!(app.data.digital[3].at(0., 0, 2), "0x2");
        menu(&mut app);
        click(&ctx, &mut app, &["Bus löschen"]);
        assert_eq!(app.data.digital.len(), 3);
        assert!(app.run.channels.buses.is_empty());
        assert!(app.run.spec.get("display_buses").is_none());
    }

    #[test]
    fn counter_bus_from_recorded_bits_can_be_saved_and_hidden() {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        app.perform(crate::Action::Example("counter")).unwrap();
        app.hide_left = false;
        let output = app.run.job().unwrap().digital;
        let labels = click(&ctx, &mut app, &["+ Bus", "Erstellen"]);
        assert!(labels.contains_key("U1.Q[3:0]"));
        let bus = &app.run.channels.buses[0];
        assert_eq!(bus.bits, ["U1.Q0", "U1.Q1", "U1.Q2", "U1.Q3"]);
        assert_eq!(app.run.job().unwrap().digital, output);
        click(&ctx, &mut app, &["Dez"]);
        assert_eq!(app.run.channels.buses[0].radix, 10);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bus.yacs_sim");
        app.run.save_as(&file).unwrap();
        app.run.load(&file).unwrap();
        let job = app.run.job().unwrap();
        let results = dir.path().join("output");
        yacs::run(&job, &results, &std::sync::atomic::AtomicBool::new(false)).unwrap();
        app.data = crate::Data::open(&results).unwrap();
        app.data
            .apply_visibility(&app.run.visible, &app.run.channels);
        let bus = app.data.digital.last().unwrap();
        assert_eq!(bus.name, "U1.Q[3:0]");
        assert!(bus.visible);
        assert!(bus.events.iter().any(|e| e.2 == "0010"));
        assert_eq!(bus.radix(2), 10);
        assert_eq!(app.data.selection(), app.run.visible);
        app.reset_channels(crate::channels::Selection::Clear);
        assert!(!app.data.digital.last().unwrap().visible);
        assert_eq!(app.run.channel_count(), 0);
        app.reset_channels(crate::channels::Selection::Restore);
        assert!(app.data.digital.last().unwrap().visible);
    }

    #[test]
    fn hide_all_traces_clears_the_plot_without_losing_recordings() {
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        let dir = Path::new("../examples/divider/results");
        app.perform(crate::Action::ResultDir(dir.into())).unwrap();
        app.desktop.panes.layout = crate::panes::Layout::Plots;
        app.hide_left = true;
        app.comparison = Some(crate::Data::open(dir).unwrap());
        app.data.digital = crate::Data::open(Path::new("../examples/digital/results"))
            .unwrap()
            .digital;
        app.data.component_voltage("U(R2)", &app.run.channels);
        app.data.set_visible("U(R2)", true);
        app.data.difference(0, 2);
        app.run.visible = app.data.selection();
        assert_eq!(app.data.analog.len(), 4);
        let original = app.run.spec.clone();
        let cursors = app.view.cursor;
        let labels = click(&ctx, &mut app, &["Alle ausblenden"]);
        assert!(labels.contains_key(Language::German.t("no_traces")));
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
        assert_eq!(app.run.channel_count(), 0);
        assert_eq!(app.run.visible, app.data.selection());
        assert_eq!(app.run.spec, original);
        assert_eq!(app.view.cursor, cursors);
        app.perform(crate::Action::Recommend).unwrap();
        assert!(app.data.analog[0].visible);
    }

    #[test]
    fn close_trace_keeps_samples_selection_and_cursors_in_sync() {
        for fixture in ["divider", "digital"] {
            let ctx = eframe::egui::Context::default();
            crate::design::setup(&ctx);
            let dir = Path::new("../examples").join(fixture).join("results");
            let mut app = crate::App::default();
            app.perform(crate::Action::ResultDir(dir.clone())).unwrap();
            app.desktop.panes.layout = crate::panes::Layout::Plots;
            app.hide_left = true;
            let original = app.data.selection();
            let cursors = app.view.cursor;
            let count = app.run.channel_count();
            let last_visible = |d: &crate::Data| {
                if fixture == "divider" {
                    let c = d.analog.last().unwrap();
                    assert!(!c.points.is_empty());
                    c.visible
                } else {
                    let c = d.digital.last().unwrap();
                    assert!(!c.events.is_empty());
                    c.visible
                }
            };
            // The last × belongs to the last comparison row, then to its current signal.
            app.comparison = Some(crate::Data::open(&dir).unwrap());
            click(&ctx, &mut app, &["×"]);
            assert!(!last_visible(app.comparison.as_ref().unwrap()));
            assert!(last_visible(&app.data));
            assert_eq!(app.run.visible, original);
            click(&ctx, &mut app, &["×"]);
            assert!(!last_visible(&app.data));
            assert_eq!(app.run.channel_count(), count - 1);
            assert_eq!(app.run.visible, app.data.selection());
            assert_eq!(app.view.cursor, cursors);
            app.perform(crate::Action::Recommend).unwrap();
            assert!(last_visible(&app.data));
            assert_eq!(app.data.selection(), original);
        }
    }

    #[test]
    fn switch_layout_and_compare_without_changing_probes_or_cursors() {
        use crate::panes::Layout;
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        let mut app = crate::App {
            preferences: Preferences::load(None, "de"),
            ..Default::default()
        };
        let dir = Path::new("../examples/divider/results");
        app.perform(crate::Action::ResultDir(dir.into())).unwrap();
        app.previous = Some(dir.into());
        let cursors = app.view.cursor;
        let spec = app.run.spec.clone();
        let initial = click(&ctx, &mut app, &[]);
        for key in ["Modelleditor", "Programmeinstellungen…"] {
            assert!(!initial.contains_key(key));
        }
        for (label, mode) in [
            ("Plan oben", Layout::Above),
            ("Nur Schaltplan", Layout::Sheet),
            ("Nur Kurven", Layout::Plots),
            ("Plan links", Layout::Left),
        ] {
            let labels = click(&ctx, &mut app, &[label]);
            assert_eq!(app.desktop.panes.layout, mode);
            assert_eq!(
                labels.contains_key("Zeitachse zurücksetzen"),
                mode != Layout::Sheet
            );
            assert_eq!(
                labels.contains_key("Blatt einpassen"),
                mode != Layout::Plots
            );
        }
        let labels = click(&ctx, &mut app, &["Ansicht", "Mit vorigem Lauf vergleichen"]);
        assert!(labels.contains_key("Vorher · V(out)"));
        assert_eq!(app.view.cursor, cursors);
        assert_eq!(app.run.spec, spec);
    }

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
        let initial = app.run.job().unwrap().analog;
        let settings = "⚙  Settings";
        let selected = "Record selected signals only";
        click(
            &ctx,
            &mut app,
            &[settings, selected, "Deselect all", "Cancel"],
        );
        assert_eq!(app.run.job().unwrap().analog, initial);
        click(
            &ctx,
            &mut app,
            &[settings, selected, "Deselect all", "V(out)", "OK"],
        );
        assert!(app.dialog.is_none());
        assert_eq!(app.run.job().unwrap().analog, ["V(out)"]);
        assert!(!app.run.channels.records("I(R1.p)"));
        app.reset_channels(crate::channels::Selection::Clear);
        assert_eq!(app.run.job().unwrap().analog, ["V(out)"]);
        app.reset_channels(crate::channels::Selection::Restore);
        assert_eq!(app.run.channel_count(), 1);
        click(&ctx, &mut app, &[settings, "Record all signals", "OK"]);
        assert_eq!(app.run.job().unwrap().analog, initial);
    }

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
        let original = app.run.spec.clone();
        let settings = "⚙  Settings";
        let automatic = "Automatic maximum step size";
        click(&ctx, &mut app, &[settings, automatic, "Cancel"]);
        assert!(!app.run.automatic && app.dialog.is_none());
        assert_eq!(app.run.spec, original);
        click(&ctx, &mut app, &[settings, automatic, "Apply"]);
        assert!(app.run.automatic && app.dialog.is_some());
        click(&ctx, &mut app, &[automatic, "Cancel"]);
        assert!(app.run.automatic && app.dialog.is_none());
        click(&ctx, &mut app, &[settings, automatic, "OK"]);
        assert!(!app.run.automatic && app.dialog.is_none());
    }

    /// Drive the real settings controls through egui without touching user settings.
    #[test]
    fn switch_in_open_job() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("language");
        let mut app = crate::App {
            preferences: Preferences::load(Some(file.clone()), "de-AT"),
            ..Default::default()
        };
        app.run
            .load(Path::new("../examples/counter/simulation.yacs_sim"))
            .unwrap();
        app.open(Path::new("../examples/digital/results"));
        let saved = app.view.cursor;
        let ctx = eframe::egui::Context::default();
        crate::design::setup(&ctx);
        click(
            &ctx,
            &mut app,
            &["Bearbeiten", "Programmeinstellungen…", "English"],
        );
        assert!(!file.exists());
        let labels = click(&ctx, &mut app, &["Übernehmen"]);
        for key in [
            "Application settings",
            "Simulation",
            "Channels (9)",
            "Completed",
            "Apply",
        ] {
            assert!(
                labels.contains_key(key),
                "missing {key}: {:?}",
                labels.keys()
            );
        }
        click(&ctx, &mut app, &["Deutsch", "Cancel"]);
        assert_eq!(fs::read_to_string(file).unwrap().trim(), "en");
        assert_eq!(saved, app.view.cursor);
        assert!(app.dialog.is_none());
    }
}
