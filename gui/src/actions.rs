//! Dispatch desktop commands and coordinate project transitions.
use super::*;
use anyhow::{Result, ensure};
use yacs::input;
impl App {
    /// Open a result directory and reset the time window.
    pub(crate) fn open(&mut self, path: &Path) {
        match Data::open(path) {
            Ok(d) => {
                self.data = d;
                self.view = View::default();
                self.view.fit(&self.data);
                self.run.attempts.clear();
                self.page = Page::Work;
                self.message.clear();
                self.console = None;
            }
            Err(e) => self.message = format!("{e:#}"),
        }
    }
    /// Confirm before replacing unsaved simulation settings.
    pub(crate) fn can_replace(&self) -> bool {
        let l = self.preferences.language();
        self.run.spec == self.run.original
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
        self.previous = None;
        self.comparison = None;
        self.desktop.remember(&self.run.file);
        self.page = Page::Work;
        self.data = Data::default();
        self.view = View::default();
        self.hide_left = self.run.channel_count() > 0;
        self.console = None;
        self.message.clear();
        if self.step.is_some() {
            self.step = Some(2);
        }
        Ok(())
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
        ensure!(self.run.worker.is_none() || matches!(a, Library(_)), "busy");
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
                ensure!(self.run.duration.valid(), "invalid_duration");
                if let Some(mut p) = dialog("save_as")
                    .set_file_name("simulation.yacs_sim")
                    .add_filter(l.t("job"), &[input::SIMULATION_EXT])
                    .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension(input::SIMULATION_EXT);
                        ensure!(!p.exists(), "simulation_exists");
                    }
                    self.run.save_as(&p)?;
                    self.run.file = p.canonicalize()?;
                    self.run.spec = yacs::input::read(&self.run.file, "simulation")?;
                    self.run.original = self.run.spec.clone();
                    self.desktop.remember(&self.run.file);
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
                    let job = self.run.job()?;
                    let dir = job
                        .circuit_file
                        .parent()
                        .ok_or_else(|| anyhow::anyhow!("no_project"))?;
                    ensure!(
                        job.circuit_file.ends_with("circuit.yacs_ckt")
                            && dir.join("kicad-base.json").is_file(),
                        "no_project"
                    );
                    yacs::kicad::attach(&src, dir)?;
                    self.run.drawing = Some(schematic::Viewer::load(&job, &self.run.channels)?);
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
            ImportFile(path, refresh) => {
                if (refresh || self.can_replace())
                    && let Some(file) = self.run.import(&path, refresh, l)?
                {
                    if refresh {
                        let pending = self.run.spec.clone();
                        let duration = self.run.duration.clone();
                        let mut visible = self.run.visible.clone();
                        let previous = self.run.drawing.take();
                        self.load_job(&file)?;
                        if let (Some(new), Some(old)) = (&mut self.run.drawing, previous) {
                            new.restore(old);
                        }
                        for kind in ["analog", "digital"] {
                            if let Some(names) = visible[kind].as_array_mut() {
                                names.retain(|name| self.run.channels.contains(text(name)));
                            }
                        }
                        self.run.visible = visible;
                        self.run.plots = view::Plots::load(&pending);
                        self.run.channels.buses = bus::load(&pending);
                        self.run.channels.update_recording(&pending);
                        self.run.spec = pending;
                        self.run.duration = duration;
                        self.run.restrict_visibility();
                    } else {
                        self.load_job(&file)?;
                    }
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
                self.open(&dir);
                if self.message.is_empty() {
                    self.previous = None;
                    self.comparison = None;
                    self.run = run::Run::default();
                    if let Some(path) = self.data.meta["simulation"].as_str() {
                        let _ = self.run.load(&dir.join(path));
                    }
                    if !self.run.spec.is_null() {
                        self.data
                            .apply_visibility(&self.run.visible, &self.run.channels);
                    }
                    self.run.visible = self.data.selection();
                    self.hide_left = false;
                    self.step = self.step.map(|_| 6);
                }
            }
            Reload => {
                self.open(&self.data.dir.clone());
                self.data
                    .apply_visibility(&self.run.visible, &self.run.channels);
            }
            Library(file) => self.editor.open_file(&file, l)?,
            Check => {
                self.run.job()?;
                if self.step == Some(2) {
                    self.set_step(3);
                } else {
                    self.message = "valid_job".into();
                }
            }
            Start => {
                self.run.launch(&self.results)?;
                if self.desktop.panes.layout == panes::Layout::Sheet
                    || self.run.channel_count() == 0
                        && self.desktop.panes.layout == panes::Layout::Plots
                {
                    self.desktop.panes.layout = panes::Layout::Left;
                }
                if self.data.meta["status"] == "completed" {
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
