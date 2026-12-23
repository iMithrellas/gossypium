use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{
    BUNDLE_VERSION, Bundle, Document, Files, LinkTarget, MANIFEST_PATH, Manifest, Node,
    document_path,
};

/// File and bundle failures. Content diagnostics are returned by the compiler separately.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid bundle JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported bundle format {0}, expected {BUNDLE_VERSION}")]
    Version(u32),
    #[error("invalid content: {0}")]
    Invalid(String),
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>, Error> {
    fs::read(path).map_err(|source| Error::Io {
        path: path.into(),
        source,
    })
}

/// IDs double as single file stems and must remain safe across platforms.
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

pub(crate) fn valid_asset(path: &str) -> bool {
    path.strip_prefix("assets/")
        .and_then(|name| name.split_once('.'))
        .is_some_and(|(stem, ext)| {
            valid_id(stem) && !ext.is_empty() && ext.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

pub(crate) fn external(url: &str) -> bool {
    !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && ["https://", "http://", "mailto:"].iter().any(|scheme| {
            url.get(..scheme.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
        })
}

fn versioned<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_slice(bytes)?;
    if header.version != BUNDLE_VERSION {
        return Err(Error::Version(header.version));
    }
    Ok(serde_json::from_slice(bytes)?)
}

impl Manifest {
    /// Decode the catalog without opening documents or starting a Markdown parser.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let catalog: Self = versioned(bytes)?;
        let known = |id: &String| catalog.documents.contains_key(id);
        if catalog.documents.iter().any(|(id, info)| {
            !valid_id(id)
                || id != &info.id
                || info.slug.is_empty()
                || !info.slug.chars().all(|c| c.is_alphanumeric() || c == '-')
                || info
                    .assets
                    .iter()
                    .any(|key| !catalog.assets.contains_key(key))
        }) || catalog.assets.keys().any(|path| !valid_asset(path))
            || catalog.order.len() != catalog.documents.len()
            || catalog.order.iter().collect::<BTreeSet<_>>().len() != catalog.order.len()
            || !catalog.order.iter().all(known)
            || catalog
                .links
                .iter()
                .any(|(id, edges)| !known(id) || edges.iter().any(|edge| !known(&edge.target)))
            || catalog
                .search
                .0
                .values()
                .any(|postings| !postings.keys().all(known))
        {
            return Err(Error::Invalid(
                "inconsistent manifest or unsafe path".into(),
            ));
        }
        Ok(catalog)
    }
}

impl Document {
    /// Verify the format and the paths used by native media loaders.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        fn safe(node: &Node) -> bool {
            match node {
                Node::Media { source, .. } => {
                    valid_asset(source)
                        || (external(source) && !source.to_ascii_lowercase().starts_with("mailto:"))
                }
                Node::Link {
                    target, children, ..
                } => {
                    let valid = match target {
                        LinkTarget::Asset { path } => valid_asset(path),
                        LinkTarget::Document { id, .. } => valid_id(id),
                        LinkTarget::External { url } => external(url),
                    };
                    valid && children.iter().all(safe)
                }
                Node::Transclusion {
                    document, children, ..
                } => valid_id(document) && children.iter().all(safe),
                _ => node.children().iter().all(safe),
            }
        }
        let doc: Self = versioned(bytes)?;
        if !valid_id(&doc.id) || !doc.nodes.iter().all(safe) {
            return Err(Error::Invalid(
                "unsafe document ID, asset path or URL".into(),
            ));
        }
        Ok(doc)
    }
}

impl Bundle {
    /// Load all document bodies from a compiled directory. Media stays on disk.
    pub fn load(root: impl AsRef<Path>) -> Result<Self, Error> {
        let root = root.as_ref();
        let manifest = Manifest::from_bytes(&read(&root.join(MANIFEST_PATH))?)?;
        let mut documents = std::collections::BTreeMap::new();
        for id in manifest.documents.keys() {
            let doc = Document::from_bytes(&read(&root.join(document_path(id)))?)?;
            if doc.id != *id {
                return Err(Error::Invalid(format!("unexpected document ID for {id}")));
            }
            documents.insert(id.clone(), doc);
        }
        Ok(Self {
            manifest,
            documents,
        })
    }

    /// Serialize only the catalog and bodies. Use Compilation::bundle_files to include media.
    pub fn files(&self) -> Result<Files, Error> {
        let mut files = Files::new();
        files.insert(MANIFEST_PATH.into(), serde_json::to_vec(&self.manifest)?);
        for (id, doc) in &self.documents {
            if !valid_id(id) || id != &doc.id {
                return Err(Error::Invalid(format!("invalid document ID {id}")));
            }
            files.insert(document_path(id), serde_json::to_vec(doc)?);
        }
        Ok(files)
    }
}
