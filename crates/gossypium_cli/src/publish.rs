use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use gossypium::Files;
use tempfile::TempDir;

use crate::Settings;

// A publication owns the entire directory. This constant carries no profile,
// source path, inventory or other information about the vault.
const MARKER: &str = ".gossypium-output";
const SIGNATURE: &[u8] = b"Gossypium output directory v1\n";

// Resolve symlinks in existing parents *before* creating missing directories.
// An unresolved ".." after a missing component is deliberately ambiguous.
fn resolve_parent(mut path: &Path) -> Result<PathBuf> {
    let mut missing = Vec::new();
    loop {
        match path.canonicalize() {
            Ok(mut parent) => {
                for part in missing.into_iter().rev() {
                    parent.push(part);
                }
                return Ok(parent);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                ensure!(
                    !path.is_symlink(),
                    "broken output symlink {}",
                    path.display()
                );
                missing.push(path.file_name().context("unresolved output parent")?);
                path = path.parent().context("missing output parent")?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn destination(settings: &Settings) -> Result<PathBuf> {
    let vault = settings.content.canonicalize()?;
    let path = &settings.output;
    let name = path
        .file_name()
        .context("output must name a dedicated directory")?;
    let parent = resolve_parent(path.parent().context("output needs a parent directory")?)?;
    let output = parent.join(name);
    ensure!(
        !output.starts_with(&vault)
            && !vault.starts_with(&output)
            && !settings.content.starts_with(path),
        "output and content must be disjoint directories"
    );
    let config = settings.config_path();
    ensure!(
        !env::current_dir()?.canonicalize()?.starts_with(&output)
            && !config.starts_with(path)
            && !config
                .canonicalize()
                .is_ok_and(|config| config.starts_with(&output)),
        "output cannot contain the working directory or configuration"
    );
    for ancestor in parent.ancestors() {
        ensure!(
            !ancestor.join(MARKER).try_exists()?,
            "output cannot be nested in another publication ({})",
            ancestor.display()
        );
    }
    Ok(output)
}

// Refuse symlinks, ordinary files and directories that could contain someone
// else's work. An empty directory is safe for the first publication.
fn replaceable(output: &Path) -> Result<bool> {
    match fs::symlink_metadata(output) {
        Ok(meta) => ensure!(
            meta.is_dir(),
            "output must be a real directory, never a symlink"
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    if fs::read_dir(output)?.next().transpose()?.is_some() {
        let marker = output.join(MARKER);
        ensure!(
            marker
                .symlink_metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() == SIGNATURE.len() as u64)
                && fs::read(&marker)? == SIGNATURE,
            "refusing to replace nonempty output without a valid {MARKER} marker"
        );
    }
    Ok(true)
}

fn write_files(root: &Path, files: &Files) -> Result<()> {
    fs::create_dir(root)?;
    fs::write(root.join(MARKER), SIGNATURE)?;
    for (name, bytes) in files {
        ensure!(
            !name.contains(['\\', ':'])
                && !name.chars().any(char::is_control)
                && name.split('/').all(|part| !matches!(part, "" | "." | "..")),
            "unsafe generated path {name:?}"
        );
        let file = root.join(name);
        fs::create_dir_all(file.parent().context("missing file parent")?)?;
        // Never silently overwrite a colliding file on case-insensitive hosts.
        fs::File::create_new(&file)?.write_all(bytes)?;
    }
    Ok(())
}

pub(super) fn publish(settings: &Settings, files: &Files) -> Result<()> {
    let output = destination(settings)?;
    let parent = output.parent().context("output needs a parent directory")?;
    fs::create_dir_all(parent)?;
    replaceable(&output)?;

    let mut builder = tempfile::Builder::new();
    builder.prefix(".gossypium-stage-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(parent)?;
    let next = stage.path().join("next");
    write_files(&next, files)?;
    let existing = replaceable(&output)?;
    install(stage, &next, &output, existing)
}

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn install(stage: TempDir, next: &Path, output: &Path, existing: bool) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};

    let flags = if existing {
        RenameFlags::EXCHANGE
    } else {
        RenameFlags::NOREPLACE
    };
    // A single directory exchange makes every new page, body and asset visible
    // together. The old tree is now inside the private temporary directory.
    renameat_with(CWD, next, CWD, output, flags)
        .context("cannot atomically install publication")?;
    stage
        .close()
        .context("published, but could not clean up the previous output")
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
fn install(stage: TempDir, next: &Path, output: &Path, existing: bool) -> Result<()> {
    // Platforms without directory exchange need two renames. Retain the last
    // successful publication even if both installation and rollback fail.
    let previous = stage.path().join("previous");
    if existing {
        fs::rename(output, &previous)?;
    }
    if let Err(error) = fs::rename(next, output) {
        if existing && let Err(rollback) = fs::rename(&previous, output) {
            let backup = stage.keep();
            anyhow::bail!(
                "installation failed ({error}), rollback failed ({rollback}), backup in {}",
                backup.display()
            );
        }
        return Err(error.into());
    }
    stage
        .close()
        .context("published, but could not clean up the previous output")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Overrides;

    #[test]
    fn staging_failure_never_changes_the_live_directory() {
        let project = tempfile::tempdir().unwrap();
        let base = project.path();
        let config = base.join("project.toml");
        fs::write(&config, "").unwrap();
        let vault = base.join("content");
        fs::create_dir(&vault).unwrap();
        let settings = Settings::load(Overrides {
            config: Some(config),
            content: Some(vault),
            ..Overrides::default()
        })
        .unwrap();
        let first = Files::from([("index.html".into(), b"first publication".to_vec())]);
        publish(&settings, &first).unwrap();

        // Simulate colliding files from a renderer and paths escaping staging.
        for invalid in [
            "index.html/child",
            "../../escape",
            "dist/../x",
            "C:\\outside",
            "/absolute",
        ] {
            let mut next = first.clone();
            next.insert(invalid.into(), b"invalid".to_vec());
            assert!(publish(&settings, &next).is_err());
            assert_eq!(
                fs::read(settings.output.join("index.html")).unwrap(),
                b"first publication"
            );
            assert!(!base.join("escape").exists());
            assert_eq!(fs::read_dir(base).unwrap().count(), 3);
        }
    }
}
