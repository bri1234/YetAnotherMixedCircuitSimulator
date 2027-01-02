//! Editable model text, validation, undo history and atomic persistence.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use yacs::input;

/// Preserve the exact source representation even when the current edit is invalid.
#[derive(Default)]
pub(super) struct Document {
    pub file: PathBuf,
    pub original: String,
    pub raw: String,
    pub parsed: Value,
    pub error: String,
    pub changed_table: bool,
    history: VecDeque<(String, bool)>,
}

impl Document {
    /// Build a complete replacement before discarding the active draft.
    pub fn load(file: &Path) -> Result<Self> {
        let (raw, parsed) = input::read_source(file, "model")?;
        Ok(Self {
            file: file.into(),
            original: raw.clone(),
            raw,
            parsed,
            ..Default::default()
        })
    }

    /// The save baseline includes comments and whitespace.
    pub fn modified(&self) -> bool {
        self.raw != self.original
    }

    /// Only actual edits create undo points.
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Decide how the library is serialized.
    pub(super) fn toml(&self) -> bool {
        self.file
            .extension()
            .is_some_and(|x| x == input::TOML_MODEL_EXT)
    }
    /// Revalidate the exact serialized text, keeping invalid table values editable.
    fn validate(&mut self) {
        match input::parse_document(&self.raw, "model", self.toml()) {
            Ok(parsed) => {
                self.parsed = parsed;
                self.error.clear();
            }
            Err(e) => self.error = format!("{e:#}"),
        }
    }
    /// Replace the file atomically, rejecting concurrent edits and invalid documents.
    pub(super) fn save(&mut self) -> Result<()> {
        input::parse_document(&self.raw, "model", self.toml())?;
        ensure!(
            fs::read_to_string(&self.file)? == self.original,
            "external_edit"
        );
        let mut temp =
            tempfile::NamedTempFile::new_in(self.file.parent().context("missing_folder")?)?;
        temp.write_all(self.raw.as_bytes())?;
        temp.as_file_mut().sync_all()?;
        temp.persist(&self.file)?;
        self.original = self.raw.clone();
        self.changed_table = false;
        Ok(())
    }
    /// Apply a table edit, retaining the draft if a constraint fails.
    pub(super) fn edit(&mut self, path: &str, row: usize, pair: [f64; 2]) -> Result<()> {
        let table = self.parsed.pointer_mut(path).context("missing_table")?;
        table["points"][row] = json!(pair);
        let raw = if self.toml() {
            toml::to_string_pretty(&self.parsed)?
        } else {
            serde_json::to_string_pretty(&self.parsed)?
        };
        self.change(raw);
        self.changed_table = true;
        Ok(())
    }

    /// Store the old string by moving it and evict the oldest snapshot in constant time.
    pub fn change(&mut self, new: String) {
        if new == self.raw {
            return;
        }
        if self.history.len() == 100 {
            self.history.pop_front();
        }
        self.history
            .push_back((std::mem::replace(&mut self.raw, new), self.changed_table));
        self.validate();
    }

    /// Restore the previous text and its table editing state, including invalid drafts.
    pub fn undo(&mut self) {
        let Some((raw, changed_table)) = self.history.pop_back() else {
            return;
        };
        self.raw = raw;
        self.changed_table = changed_table;
        self.validate();
        if !self.error.is_empty() {
            // A schema-invalid table can still be displayed and corrected.
            let parsed = if self.toml() {
                toml::from_str::<Value>(&self.raw).ok()
            } else {
                serde_json::from_str::<Value>(&self.raw).ok()
            };
            if let Some(parsed) = parsed {
                self.parsed = parsed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rejected save must not overwrite an external change or destroy undo history.
    #[test]
    fn concurrent_edit_keeps_local_history() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("model.yacs_lib");
        fs::copy("../examples/models/analog.yacs_lib", &file).unwrap();
        let mut d = Document::load(&file).unwrap();
        d.change(d.raw.clone());
        assert!(!d.can_undo());
        d.change(format!("  {}", d.raw));
        fs::write(&file, "external").unwrap();
        assert_eq!(d.save().unwrap_err().to_string(), "external_edit");
        d.undo();
        assert!(!d.modified() && !d.can_undo());
        assert_eq!(fs::read_to_string(file).unwrap(), "external");
    }
}
