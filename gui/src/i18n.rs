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
    pub(crate) fn load(file: Option<PathBuf>, locale: &str) -> Self {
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
}
