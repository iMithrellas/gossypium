//! Bevy watches individual files. A CLI build replaces the directory, so an
//! OS watcher can stay attached to the retired tree. Check the index identity
//! on a worker and ask Bevy to reload only the two active assets on replacement.
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use bevy::{
    asset::{
        AssetMode, AssetPath,
        io::{AssetSourceId, file::FileAssetReader},
    },
    prelude::*,
    tasks::{IoTaskPool, Task, futures::check_ready},
};

use crate::{ReaderAction, ReaderSet};

#[derive(PartialEq)]
struct Stamp {
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn stamp(path: &Path) -> Option<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata().ok()?;
    Some(Stamp {
        modified: metadata.modified().ok()?,
        #[cfg(unix)]
        identity: (metadata.dev(), metadata.ino()),
    })
}

#[derive(Resource)]
struct Watch {
    index: PathBuf,
    previous: Option<Stamp>,
    pending: Option<Task<Option<Stamp>>>,
    timer: Timer,
}

pub(crate) fn install(app: &mut App, index: &AssetPath<'_>) {
    if !matches!(index.source(), AssetSourceId::Default)
        || index.is_unapproved()
        || !app.world().resource::<AssetServer>().watching_for_changes()
    {
        return;
    }
    let Some(assets) = app.get_added_plugins::<AssetPlugin>().into_iter().next() else {
        return;
    };
    if !matches!(assets.mode, AssetMode::Unprocessed) {
        return;
    }
    let index = FileAssetReader::new(&assets.file_path)
        .root_path()
        .join(index.path());
    app.insert_resource(Watch {
        previous: stamp(&index),
        index,
        pending: None,
        timer: Timer::from_seconds(0.5, TimerMode::Repeating),
    })
    .add_systems(Update, poll.in_set(ReaderSet::Source));
}

fn poll(mut watch: ResMut<Watch>, time: Res<Time<Real>>, mut actions: MessageWriter<ReaderAction>) {
    if let Some(task) = &mut watch.pending {
        let Some(next) = check_ready(task) else {
            return;
        };
        watch.pending = None;
        // A non-atomic deployment may briefly have no index at all.
        if next.is_some() && next != watch.previous {
            watch.previous = next;
            actions.write(ReaderAction::Reload);
        }
    }
    if watch.timer.tick(time.delta()).just_finished() {
        let path = watch.index.clone();
        watch.pending = Some(IoTaskPool::get().spawn(async move { stamp(&path) }));
    }
}
