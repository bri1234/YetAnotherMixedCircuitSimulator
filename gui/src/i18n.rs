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
    /// Return the original text for unknown diagnostic codes and external messages.
    pub fn t(self, key: &str) -> &str {
        let catalog = match self {
            Self::German => &*GERMAN,
            Self::English => &*ENGLISH,
        };
        lookup(catalog, key)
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
                            if size.x < 985. {
                                "configure"
                            } else {
                                "simulation_settings"
                            },
                            if size.x < 985. {
                                "check_short"
                            } else {
                                "validate_job"
                            },
                            if size.x < 985. {
                                "start_short"
                            } else {
                                "start"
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
        let settings = "Simulation settings…";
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
            "Channels",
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
