//! Development builds are snapshots. A single worker owns the incremental
//! compiler while it reads the vault. No filesystem work runs on Update.
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use gossypium::{Compilation, Compiler, Document, Error, Severity};

use crate::{CatalogAsset, Reader, ReaderAction, ReaderSet, media::MediaLibrary};

pub(crate) struct Vault {
    pub root: PathBuf,
    pub make_compiler: Box<dyn Fn() -> Compiler + Send + Sync>,
}

type Build = (Compiler, Result<Option<Compilation>, Error>);

#[derive(Resource)]
pub(crate) struct Development {
    root: PathBuf,
    compiler: Option<Compiler>,
    pending: Option<Task<Build>>,
    timer: Timer,
    force: bool,
    pub documents: BTreeMap<String, Document>,
}

pub(crate) fn install(app: &mut App, vault: &Vault) {
    app.insert_resource(Development {
        root: vault.root.clone(),
        compiler: Some((vault.make_compiler)()),
        pending: None,
        timer: Timer::from_seconds(0.5, TimerMode::Repeating),
        force: true,
        documents: default(),
    })
    .add_systems(Update, build.in_set(ReaderSet::Source));
}

fn build(
    mut source: ResMut<Development>,
    mut reader: ResMut<Reader>,
    mut media: ResMut<MediaLibrary>,
    mut catalogs: ResMut<Assets<CatalogAsset>>,
    mut actions: MessageReader<ReaderAction>,
    time: Res<Time<Real>>,
) {
    for action in actions.read() {
        if matches!(action, ReaderAction::Reload) {
            source.force = true;
        }
    }
    if let Some(task) = &mut source.pending {
        let Some((compiler, result)) = check_ready(task) else {
            return;
        };
        source.pending = None;
        source.compiler = Some(compiler);
        match result {
            Ok(Some(build)) if !build.has_errors() => {
                let snapshot = build.bundle;
                if let Some(id) = reader.current()
                    && source.documents.get(id) != snapshot.documents.get(id)
                {
                    reader.discard_body();
                }
                source.documents = snapshot.documents;
                media.raw = build
                    .assets
                    .into_iter()
                    .map(|(key, bytes)| (key, Arc::from(bytes)))
                    .collect();
                if reader
                    .catalog_handle()
                    .and_then(|handle| catalogs.get(handle))
                    .is_none_or(|old| old.0 != snapshot.manifest)
                {
                    reader.catalog = Some(catalogs.add(CatalogAsset(snapshot.manifest)));
                    reader.catalog_ready = false;
                }
                if reader.catalog_error.take().is_some() {
                    reader.dirty.frame = true;
                }
            }
            Ok(Some(build)) => {
                let message = build
                    .diagnostics
                    .iter()
                    .find(|diagnostic| diagnostic.severity == Severity::Error)
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "The vault did not compile.".into());
                report(&mut reader, message);
            }
            Err(error) => report(&mut reader, error.to_string()),
            Ok(None) => {}
        }
    }
    if (source.timer.tick(time.delta()).just_finished() || source.force)
        && let Some(mut compiler) = source.compiler.take()
    {
        let root = source.root.clone();
        // Reverting a broken edit can restore the compiler's previous exact
        // fingerprint. Confirm the valid snapshot before clearing an error.
        let force = std::mem::take(&mut source.force) || reader.catalog_error.is_some();
        source.pending = Some(AsyncComputeTaskPool::get().spawn(async move {
            let result = if force {
                compiler.compile(root).map(Some)
            } else {
                compiler.compile_if_changed(root)
            };
            (compiler, result)
        }));
    }
}

fn report(reader: &mut Reader, message: String) {
    if reader.catalog_error.as_ref() != Some(&message) {
        reader.catalog_error = Some(message);
        reader.dirty.frame = true;
    }
}
