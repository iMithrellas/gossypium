//! Discovery is separate from loading. Large or excluded attachments are never opened
//! until a published node needs their bytes.
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use walkdir::WalkDir;

use crate::{Error, Files, MediaKind, bundle::read};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Stamp {
    Memory(blake3::Hash),
    File {
        path: PathBuf,
        size: u64,
        modified: SystemTime,
        #[cfg(unix)]
        change: (i64, i64),
    },
}

pub(super) struct Input<'a> {
    pub stamp: Stamp,
    memory: Option<&'a [u8]>,
}

impl Input<'_> {
    pub fn bytes(&self) -> Result<Cow<'_, [u8]>, Error> {
        match &self.stamp {
            Stamp::Memory(_) => Ok(Cow::Borrowed(self.memory.unwrap_or_default())),
            Stamp::File { path, .. } => read(path).map(Cow::Owned),
        }
    }
}

pub(super) type Sources<'a> = BTreeMap<String, Input<'a>>;

pub(super) fn markdown(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
    })
}

pub(super) fn media(name: &str) -> Option<MediaKind> {
    Some(
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "avif" | "bmp" | "ico" | "tiff" | "tif" => {
                MediaKind::Image
            }
            "gif" | "apng" => MediaKind::AnimatedImage,
            "mp3" | "ogg" | "oga" | "wav" | "flac" | "m4a" | "opus" | "aac" => MediaKind::Audio,
            "mp4" | "m4v" | "ogv" | "webm" | "mov" => MediaKind::Video,
            _ => return None,
        },
    )
}

pub(super) fn memory(files: &Files) -> Result<Sources<'_>, Error> {
    let mut sources = Sources::new();
    for (name, data) in files {
        if name.contains(['\\', '\0'])
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(Error::Invalid(format!(
                "expected a relative vault path, got {name:?}"
            )));
        }
        if name.split('/').any(|part| part.starts_with('.'))
            || !(markdown(name) || media(name).is_some())
        {
            continue;
        }
        sources.insert(
            name.clone(),
            Input {
                stamp: Stamp::Memory(blake3::hash(data)),
                memory: Some(data),
            },
        );
    }
    Ok(sources)
}

pub(super) fn discover(root: &Path) -> Result<Sources<'static>, Error> {
    let root = root.canonicalize().map_err(|source| Error::Io {
        path: root.to_owned(),
        source,
    })?;
    if !root.is_dir() {
        return Err(Error::Invalid(format!(
            "vault {} must be a directory",
            root.display()
        )));
    }
    let mut sources = Sources::new();
    for entry in WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
    {
        let entry = entry.map_err(|e| Error::Invalid(format!("cannot scan vault: {e}")))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.into_path();
        let name = path
            .strip_prefix(&root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| Error::Invalid(format!("invalid vault path {}", path.display())))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        if !(markdown(&name) || media(&name).is_some()) {
            continue;
        }
        let io = |source| Error::Io {
            path: path.clone(),
            source,
        };
        let metadata = fs::symlink_metadata(&path).map_err(&io)?;
        if !metadata.is_file() {
            continue;
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let stamp = Stamp::File {
            size: metadata.len(),
            modified: metadata.modified().map_err(io)?,
            path,
            #[cfg(unix)]
            change: (metadata.ctime(), metadata.ctime_nsec()),
        };
        sources.insert(
            name,
            Input {
                stamp,
                memory: None,
            },
        );
    }
    Ok(sources)
}
