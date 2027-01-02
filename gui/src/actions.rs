//! Dispatch desktop commands and coordinate project transitions.
use super::*;
use anyhow::{Result, ensure};
use yacs::input;
impl App {
    /// Publish only a fully loaded result, keeping live step history intact.
    pub(crate) fn install_results(&mut self, data: Data) {
        self.data = data;
        self.view = View::default();
        self.view.fit(&self.data);
        self.message.clear();
    }

    /// Opening a directory explicitly starts a new workspace history.
    pub(crate) fn open(&mut self, path: &Path) -> Result<()> {
        self.install_results(Data::open(path)?);
        self.run.attempts.clear();
        self.page = Page::Work;
        self.console = None;
        Ok(())
    }

    /// Confirm before replacing unsaved simulation settings.
    pub(crate) fn can_replace(&self) -> bool {
        let l = self.preferences.language();
        !self.run.project.modified()
            || rfd::MessageDialog::new()
                .set_title(l.t("job"))
                .set_description(l.t("discard_job"))
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                == rfd::MessageDialogResult::Ok
    }
    /// Reset the workspace after loading a validated job.
    pub(crate) fn load_job(&mut self, p: &Path) -> Result<()> {
        self.run.load(p)?;
        self.project_opened();
        Ok(())
    }

    /// Reset window state only after the new project has been installed.
    fn project_opened(&mut self) {
        self.previous = None;
        self.comparison = None;
        self.desktop.remember(&self.run.project.file);
        self.page = Page::Work;
        self.data = Data::default();
        self.view = View::default();
        self.hide_left = self.run.project.measurements.channel_count() > 0;
        self.console = None;
        self.message.clear();
        if self.step.is_some() {
            self.step = Some(2);
        }
    }
    /// Persist the imported circuit and show any model warnings.
    pub(crate) fn open_spice(
        &mut self,
        project: &yacs::spice::Project,
        target: &Path,
    ) -> Result<()> {
        project.save(target)?;
        self.load_job(&target.join("simulation.yacs_sim"))?;
        if project.uses_approximation() {
            self.message = if project.ltspice_layout().is_some() {
                "lt_hint"
            } else {
                "spice_models"
            }
            .into();
        }
        Ok(())
    }
    /// Route a command failure to the appropriate UI surface.
    pub(crate) fn action(&mut self, a: Action) {
        let critical = matches!(
            a,
            Action::Save
                | Action::Start
                | Action::TryCounter
                | Action::ImportFile(_, true)
                | Action::Import(true)
        );
        if let Err(e) = self.perform(a) {
            if critical {
                self.failure = Some(format!("{e:#}"));
            } else {
                self.message = format!("{e:#}");
            }
        }
    }
    /// Execute one command while respecting worker ownership.
    pub(crate) fn perform(&mut self, a: Action) -> Result<()> {
        use Action::*;
        let l = self.preferences.language();
        let dialog = |key| rfd::FileDialog::new().set_title(l.t(key).trim_end_matches('…'));
        ensure!(!self.run.busy() || matches!(a, Library(_)), "busy");
        match a {
            Home => {
                self.page = Page::Home;
                self.step = None;
                self.message.clear();
            }
            Gallery => self.page = Page::Gallery,
            Tour => {
                self.step = Some(1);
                self.page = Page::Home;
                self.help = false;
            }
            TryCounter => {
                if self.can_replace() {
                    self.load_job(&home::example_path("counter"))?;
                    self.step = None;
                    self.perform(Start)?;
                }
            }
            Example(id) => {
                if self.can_replace() {
                    self.load_job(&home::example_path(id))?;
                }
            }
            Open => {
                if let Some(p) = dialog("open_job")
                    .add_filter(l.t("job"), &[input::SIMULATION_EXT])
                    .pick_file()
                {
                    self.perform(Job(p))?;
                }
            }
            Job(p) => {
                if self.can_replace() {
                    self.load_job(&p)?;
                }
            }
            Save => {
                ensure!(self.run.project.duration.valid(), "invalid_duration");
                if let Some(mut p) = dialog("save_as")
                    .set_file_name("simulation.yacs_sim")
                    .add_filter(l.t("job"), &[input::SIMULATION_EXT])
                    .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension(input::SIMULATION_EXT);
                        ensure!(!p.exists(), "simulation_exists");
                    }
                    self.run.project.save_as(&p)?;
                    self.desktop.remember(&self.run.project.file);
                    self.message = "saved".into();
                }
            }
            EditorSource => {
                let src = schematic::editor_source()?;
                self.perform(ImportFile(src, false))?;
            }
            Attach => {
                if let Some(src) = dialog("attach_sheet")
                    .add_filter("KiCad", &["kicad_sch"])
                    .pick_file()
                {
                    let job = self.run.project.attach(&src)?;
                    self.run.drawing = Some(schematic::Viewer::load(
                        &job,
                        &self.run.project.measurements.channels,
                    )?);
                    self.run.drawing_issue.clear();
                    self.message.clear();
                }
            }
            Spice => {
                let mut formats = yacs::spice::EXTENSIONS.to_vec();
                formats.push("asc");
                if let Some(path) = dialog("import_spice")
                    .add_filter("SPICE / LTspice", &formats)
                    .add_filter("LTspice", &["asc"])
                    .add_filter("SPICE", yacs::spice::EXTENSIONS)
                    .pick_file()
                {
                    self.perform(ImportFile(path, false))?;
                }
            }
            Import(refresh) => {
                let mut picker = dialog(if refresh {
                    "refresh_circuit"
                } else {
                    "import_any"
                });
                if !refresh {
                    let mut extensions = vec!["kicad_sch", "xml", "asc"];
                    extensions.extend_from_slice(yacs::spice::EXTENSIONS);
                    picker = picker
                        .add_filter("KiCad / SPICE / LTspice", &extensions)
                        .add_filter("LTspice", &["asc"])
                        .add_filter("SPICE", yacs::spice::EXTENSIONS);
                }
                if let Some(path) = picker
                    .add_filter("KiCad", &["kicad_sch", "xml"])
                    .pick_file()
                {
                    self.perform(ImportFile(path, refresh))?;
                }
            }
            ImportFile(path, false) if yacs::spice::supports(&path) => {
                let project = yacs::spice::Project::read(&path)?;
                if self.can_replace()
                    && let Some(target) = dialog("project_folder").pick_folder()
                {
                    self.open_spice(&project, &target)?;
                }
            }
            ImportFile(path, true) => {
                let (preview, target) = self.run.project.preview_refresh(&path)?;
                let prompt = l
                    .t("confirm_replace")
                    .replace("{changes}", &preview.changes().join(", "))
                    .replace("{folder}", &target.display().to_string());
                if rfd::MessageDialog::new()
                    .set_title(l.t("refresh_circuit").trim_end_matches('…'))
                    .set_description(prompt)
                    .set_buttons(rfd::MessageButtons::OkCancel)
                    .show()
                    == rfd::MessageDialogResult::Ok
                {
                    let file = self.run.project.apply_refresh(preview)?;
                    self.run.replace(&file, true)?;
                    self.project_opened();
                }
            }
            ImportFile(path, false) => {
                if self.can_replace()
                    && let Some(target) = dialog("project_folder").pick_folder()
                {
                    let file = crate::project::Project::import_kicad(&path, &target)?;
                    self.load_job(&file)?;
                }
            }
            Results => {
                if let Some(dir) = dialog("results_hint").pick_folder() {
                    self.perform(ResultDir(dir))?;
                }
            }
            ResultDir(dir) => {
                if !self.can_replace() {
                    return Ok(());
                }
                self.open(&dir)?;
                self.previous = None;
                self.comparison = None;
                self.run = run::Run::default();
                if let Some(path) = self.data.meta["simulation"].as_str() {
                    let _ = self.run.load(&dir.join(path));
                }
                if !self.run.project.spec.is_null() {
                    self.run.project.measurements.apply_to(&mut self.data);
                }
                self.run.project.measurements.visible = self.data.selection();
                self.hide_left = false;
                self.step = self.step.map(|_| 6);
            }
            Reload => {
                self.open(&self.data.dir.clone())?;
                self.run.project.measurements.apply_to(&mut self.data);
            }
            Library(file) => self.editor.open_file(&file, l)?,
            Check => {
                self.run.project.job()?;
                if self.step == Some(2) {
                    self.set_step(3);
                } else {
                    self.message = "valid_job".into();
                }
            }
            Start => {
                self.run.launch(&self.results)?;
                if self.desktop.panes.layout == panes::Layout::Sheet
                    || self.run.project.measurements.channel_count() == 0
                        && self.desktop.panes.layout == panes::Layout::Plots
                {
                    self.desktop.panes.layout = panes::Layout::Left;
                }
                if self.run.state(&self.data) == run::RunState::Completed {
                    self.previous = Some(self.data.dir.clone());
                }
                self.comparison = None;
                self.data = Data::default();
                self.view = View::default();
                self.message.clear();
                self.console = None;
                self.step = self.step.map(|_| 5);
            }
            Recommend => self.reset_channels(channels::Selection::Restore),
            Drop(file) => {
                if file.is_dir() {
                    return self.perform(if file.join("metadata.json").is_file() {
                        ResultDir(file)
                    } else {
                        Job(file.join("simulation.yacs_sim"))
                    });
                }
                let ext = file
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                let action = match ext.as_str() {
                    _ if yacs::spice::supports(&file) => ImportFile(file, false),
                    "xml" | "kicad_sch" => ImportFile(file, false),
                    input::SIMULATION_EXT => Job(file),
                    input::MODEL_EXT | input::TOML_MODEL_EXT => Library(file),
                    input::CIRCUIT_EXT => anyhow::bail!("open_circuit_hint"),
                    "json" if file.ends_with("metadata.json") => {
                        ResultDir(file.parent().unwrap().into())
                    }
                    _ => anyhow::bail!("drop_hint"),
                };
                self.perform(action)?;
            }
        }
        Ok(())
    }
}

/// A failed reload must not reapply stale selections to the last good data.
#[test]
fn reload_preserves_view_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::default();
    app.open(Path::new("../examples/divider/results")).unwrap();
    app.data.dir = dir.path().into();
    app.data.analog[0].visible = true;
    let selection = app.data.selection();
    assert!(app.perform(Action::Reload).is_err());
    assert_eq!(app.data.selection(), selection);
}
