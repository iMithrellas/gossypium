use bevy::{
    asset::{AssetLoadFailedEvent, AssetLoader, AssetPath, LoadContext, io::Reader as AssetReader},
    prelude::*,
    reflect::TypePath,
};
use gossypium::{Document, Manifest, document_path};

use crate::Reader;

/// Lightweight index. Loading it creates no document or media dependencies.
#[derive(Asset, Debug, TypePath)]
pub struct CatalogAsset(pub Manifest);

/// An independently loaded, version-checked document body.
#[derive(Asset, Debug, TypePath)]
pub struct DocumentAsset(pub Document);

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("could not read documentation asset: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Content(#[from] gossypium::Error),
}

#[derive(Default, TypePath)]
pub struct CatalogLoader;

impl AssetLoader for CatalogLoader {
    type Asset = CatalogAsset;
    type Settings = ();
    type Error = LoadError;

    async fn load(
        &self,
        reader: &mut dyn AssetReader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(CatalogAsset(Manifest::from_bytes(&bytes)?))
    }

    fn extensions(&self) -> &[&str] {
        &["gossypium"]
    }
}

#[derive(Default, TypePath)]
pub struct DocumentLoader;

impl AssetLoader for DocumentLoader {
    type Asset = DocumentAsset;
    type Settings = ();
    type Error = LoadError;

    async fn load(
        &self,
        reader: &mut dyn AssetReader,
        _: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let document = Document::from_bytes(&bytes)?;
        if context.path().path().file_stem().and_then(|s| s.to_str()) != Some(document.id.as_str())
        {
            return Err(gossypium::Error::Invalid(format!(
                "document ID {} does not match {}",
                document.id,
                context.path()
            ))
            .into());
        }
        Ok(DocumentAsset(document))
    }

    fn extensions(&self) -> &[&str] {
        &["gdoc"]
    }
}

/// Resolve against the index's directory and preserve named asset sources.
/// The caller supplies only paths checked by the core bundle reader.
pub(crate) fn sibling(index: &AssetPath<'static>, relative: &str) -> AssetPath<'static> {
    index.resolve_embed(&AssetPath::from_path(std::path::Path::new(relative)))
}

pub(crate) fn load_catalog(mut reader: ResMut<Reader>, server: Res<AssetServer>) {
    if let Some(path) = &reader.index {
        reader.catalog = Some(server.load(path.clone()));
    }
}

pub(crate) fn sync_catalog(
    mut reader: ResMut<Reader>,
    catalogs: Res<Assets<CatalogAsset>>,
    mut events: MessageReader<AssetEvent<CatalogAsset>>,
    mut failures: MessageReader<AssetLoadFailedEvent<CatalogAsset>>,
) {
    let Some(id) = reader.catalog.as_ref().map(Handle::id) else {
        return;
    };
    let mut changed = !reader.catalog_ready;
    for event in events.read() {
        changed |= event.is_modified(id) || event.is_removed(id);
    }
    if changed {
        if let Some(catalog) = catalogs.get(id) {
            reader.reconcile(&catalog.0);
        } else if reader.catalog_ready {
            reader.catalog_ready = false;
            reader.catalog_error = Some("The documentation catalog was removed.".into());
            reader.discard_body();
            reader.hide_preview();
            reader.dirty.index = true;
            reader.dirty.frame = true;
        }
    }
    for failure in failures.read().filter(|event| event.id == id) {
        reader.catalog_error = Some(format!("{}: {}", failure.path, failure.error));
        reader.dirty.frame = true;
    }
}

pub(crate) fn sync_document(
    mut reader: ResMut<Reader>,
    server: Res<AssetServer>,
    catalogs: Res<Assets<CatalogAsset>>,
    #[cfg(not(feature = "markdown"))] bodies: Res<Assets<DocumentAsset>>,
    #[cfg(feature = "markdown")] mut bodies: ResMut<Assets<DocumentAsset>>,
    #[cfg(feature = "markdown")] vault: Option<Res<crate::markdown::Development>>,
    mut events: MessageReader<AssetEvent<DocumentAsset>>,
    mut failures: MessageReader<AssetLoadFailedEvent<DocumentAsset>>,
) {
    if !reader.catalog_ready {
        return;
    }
    if reader.document.is_none()
        && reader.open
        && let Some(id) = reader.current()
        // Assets can be replaced before their events arrive. Always verify
        // the ID against the live catalog immediately before forming a path.
        && reader.catalog_handle().and_then(|handle| catalogs.get(handle))
            .is_some_and(|catalog| catalog.0.documents.contains_key(id))
    {
        reader.document = match &reader.index {
            Some(index) => Some(server.load(sibling(index, &document_path(id)))),
            #[cfg(feature = "markdown")]
            None => vault
                .as_ref()
                .and_then(|source| source.documents.get(id))
                .map(|body| bodies.add(DocumentAsset(body.clone()))),
            #[cfg(not(feature = "markdown"))]
            None => None,
        };
    }
    let Some(id) = reader.document.as_ref().map(Handle::id) else {
        return;
    };
    // The catalog and the body are independent Bevy assets. Recheck a
    // resident body on catalog replacement too, whichever asset arrived first.
    let mut changed =
        (!reader.document_ready && reader.document_error.is_none()) || reader.dirty.page;
    for event in events.read() {
        changed |= (!reader.document_ready && event.is_added(id))
            || event.is_modified(id)
            || event.is_removed(id);
    }
    if changed {
        if let Some(body) = bodies.get(id) {
            let Some(catalog) = reader
                .catalog_handle()
                .and_then(|handle| catalogs.get(handle))
            else {
                return;
            };
            reader.document_error = if reader.current() == Some(body.0.id.as_str()) {
                catalog
                    .0
                    .check_document(&body.0)
                    .err()
                    .map(|error| error.to_string())
            } else {
                Some("The active document ID does not match its catalog entry.".into())
            };
            reader.document_ready = reader.document_error.is_none();
            reader.dirty.page = true;
            reader.dirty.frame = true;
            reader.hide_preview();
        } else if reader.document_ready {
            reader.document_ready = false;
            reader.document_error = Some("The active document was removed.".into());
            reader.dirty.page = true;
            reader.dirty.frame = true;
            reader.hide_preview();
        }
    }
    for failure in failures.read().filter(|event| event.id == id) {
        reader.document_error = Some(format!("{}: {}", failure.path, failure.error));
        reader.dirty.frame = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_keeps_the_named_asset_source_and_index_directory() {
        let index = AssetPath::parse("books://editions/en/index.gossypium");
        assert_eq!(
            sibling(&index, &document_path("tools")),
            AssetPath::parse("books://editions/en/documents/tools.gdoc")
        );
        assert_eq!(
            sibling(&index, "assets/plate.png"),
            AssetPath::parse("books://editions/en/assets/plate.png")
        );
    }
}
