//! Publish validated project files and undo a partial multi-file update on I/O errors.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

/// Stage complete imports including private drawing files before touching the destination.
pub(crate) fn create(dir: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let staging = tempfile::tempdir()?;
    build(staging.path())?;
    crate::check(&crate::input::Job::load(
        &staging.path().join("simulation.yacs_sim"),
    )?)?;
    fs::create_dir_all(dir)?;
    ensure!(
        fs::read_dir(dir)?.next().is_none(),
        crate::InputKind::Destination.detail("choose an empty import directory")
    );
    let mut files = Vec::new();
    for entry in fs::read_dir(staging.path())? {
        let entry = entry?;
        let mut file = NamedTempFile::new_in(dir)?;
        std::io::copy(&mut fs::File::open(entry.path())?, file.as_file_mut())?;
        files.push((dir.join(entry.file_name()), file));
    }
    // Publish the entry point last so readers cannot open a partial project.
    files.sort_by_key(|(path, _)| path.ends_with("simulation.yacs_sim"));
    publish(files, false)
}

/// Retain a copy of each previous version until the complete revision is in place.
pub(crate) fn publish(files: Vec<(PathBuf, NamedTempFile)>, replace: bool) -> Result<()> {
    let mut undo = Vec::new();
    let result = (|| -> Result<()> {
        for (path, file) in files {
            let backup = if replace && path.try_exists()? {
                ensure!(
                    path.symlink_metadata()?.is_file(),
                    "not a regular file: {}",
                    path.display()
                );
                let mut backup = NamedTempFile::new_in(path.parent().context("missing folder")?)?;
                std::io::copy(&mut fs::File::open(&path)?, backup.as_file_mut())?;
                file.persist(&path)?;
                Some(backup)
            } else {
                file.persist_noclobber(&path)?;
                None
            };
            undo.push((path, backup));
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for (path, backup) in undo.into_iter().rev() {
            if let Some(backup) = backup {
                if let Err(e) = backup.persist(&path) {
                    let saved = e.file.into_temp_path().keep();
                    failures.push(format!(
                        "{}: {} (backup: {saved:?})",
                        path.display(),
                        e.error
                    ));
                }
            } else if let Err(e) = fs::remove_file(&path) {
                failures.push(format!("{}: {e}", path.display()));
            }
        }
        if !failures.is_empty() {
            return Err(error.context(format!("rollback failed: {}", failures.join(", "))));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A collision on the second file must restore the first and preserve unrelated files.
    #[test]
    fn rollback_on_late_collision() {
        for replace in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let first = dir.path().join("first");
            if replace {
                fs::write(&first, "original").unwrap();
            }
            let blocked = dir.path().join("blocked");
            fs::create_dir(&blocked).unwrap();
            let file = || NamedTempFile::new_in(dir.path()).unwrap();
            assert!(
                publish(
                    vec![(first.clone(), file()), (blocked.clone(), file())],
                    replace
                )
                .is_err()
            );
            assert!(blocked.is_dir());
            if replace {
                assert_eq!(fs::read_to_string(first).unwrap(), "original");
            } else {
                assert!(!first.exists());
            }
        }
    }
}
