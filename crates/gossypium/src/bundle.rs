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

/// Whether a local media reference is a single file under the bundle's assets directory.
pub fn is_asset_path(path: &str) -> bool {
    path.strip_prefix("assets/")
        .and_then(|name| name.split_once('.'))
        .is_some_and(|(stem, ext)| {
            valid_id(stem) && !ext.is_empty() && ext.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

/// Accept HTTP(S) destinations, plus nonempty mailto links when allowed.
/// This checks the publication scheme policy. A host decides whether to open
/// a URL or fetch its contents.
pub fn is_external_url(url: &str, allow_mail: bool) -> bool {
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    if allow_mail && scheme.eq_ignore_ascii_case("mailto") {
        return !rest.is_empty();
    }
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && rest
            .strip_prefix("//")
            .is_some_and(|s| !s.is_empty() && !s.starts_with(['/', '?', '#']))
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
        catalog.validate()?;
        Ok(catalog)
    }

    /// Check the version, routes, reading order, graph, search postings and media
    /// inventory before using an application-constructed or edited catalog.
    /// [`Self::from_bytes`] already does this for a decoded manifest.
    pub fn validate(&self) -> Result<(), Error> {
        if self.version != BUNDLE_VERSION {
            return Err(Error::Version(self.version));
        }
        let mut routes = BTreeSet::new();
        let mut assets = BTreeSet::new();
        for (id, info) in &self.documents {
            if !valid_id(id) || id != &info.id {
                return Err(Error::Invalid(format!("invalid catalog ID {id:?}")));
            }
            if info.slug.is_empty()
                || !info.slug.chars().all(|c| c.is_alphanumeric() || c == '-')
                || !routes.insert((info.section, &info.slug))
            {
                return Err(Error::Invalid(format!(
                    "invalid or duplicate route for {id}"
                )));
            }
            assets.extend(&info.assets);
        }
        if assets.into_iter().ne(self.assets.keys())
            || self.assets.keys().any(|path| !is_asset_path(path))
        {
            return Err(Error::Invalid(
                "inconsistent or unsafe media inventory".into(),
            ));
        }
        let known = |id: &String| self.documents.contains_key(id);
        if self.order.len() != self.documents.len()
            || self.order.iter().collect::<BTreeSet<_>>().len() != self.order.len()
            || !self.order.iter().all(known)
        {
            return Err(Error::Invalid("inconsistent reading order".into()));
        }
        if self
            .links
            .iter()
            .any(|(id, edges)| !known(id) || edges.iter().any(|edge| !known(&edge.target)))
        {
            return Err(Error::Invalid("unlisted document in link graph".into()));
        }
        for postings in self.search.0.values() {
            if postings.is_empty() || postings.values().any(|&weight| weight == 0) {
                return Err(Error::Invalid("empty or zero-weight search posting".into()));
            }
            if !postings.keys().all(known) {
                return Err(Error::Invalid("unlisted document in search index".into()));
            }
        }
        Ok(())
    }

    /// Check a decoded or application-generated body against this publication.
    /// This does not load any neighboring pages or media.
    pub fn check_document(&self, document: &Document) -> Result<(), Error> {
        let info = self
            .documents
            .get(&document.id)
            .ok_or_else(|| Error::Invalid(format!("unlisted document {}", document.id)))?;
        let mut dependencies = BTreeSet::new();
        document.check(&mut |node| match node {
            Node::Media { source, media, .. } if is_asset_path(source) => {
                dependencies.insert(source);
                self.assets.get(source) == Some(media)
            }
            Node::Link {
                target: LinkTarget::Asset { path },
                ..
            } => {
                dependencies.insert(path);
                self.assets.contains_key(path)
            }
            Node::Transclusion { document: id, .. }
            | Node::Link {
                target: LinkTarget::Document { id, .. },
                ..
            } => self.documents.contains_key(id),
            _ => true,
        })?;
        if dependencies != info.assets.iter().collect() {
            return Err(Error::Invalid(format!(
                "incorrect media dependencies for {}",
                document.id
            )));
        }
        Ok(())
    }
}

impl Document {
    /// Verify the format and the paths used by native media loaders.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let doc: Self = versioned(bytes)?;
        doc.check(&mut |_| true)?;
        Ok(doc)
    }

    fn check<'a>(&'a self, listed: &mut impl FnMut(&'a Node) -> bool) -> Result<(), Error> {
        fn safe<'a>(node: &'a Node, listed: &mut impl FnMut(&'a Node) -> bool) -> bool {
            let valid = match node {
                Node::Media { source, .. } => {
                    is_asset_path(source) || is_external_url(source, false)
                }
                Node::Link { target, .. } => match target {
                    LinkTarget::Asset { path } => is_asset_path(path),
                    LinkTarget::Document { id, .. } => valid_id(id),
                    LinkTarget::External { url } => is_external_url(url, true),
                },
                Node::Transclusion { document, .. } => valid_id(document),
                _ => true,
            };
            valid && listed(node) && node.children().iter().all(|child| safe(child, listed))
        }
        if self.version != BUNDLE_VERSION {
            return Err(Error::Version(self.version));
        }
        if !valid_id(&self.id) || !self.nodes.iter().all(|node| safe(node, listed)) {
            return Err(Error::Invalid(format!(
                "unsafe or unlisted reference or ID in document {}",
                self.id
            )));
        }
        Ok(())
    }
}

impl Bundle {
    /// Load all document bodies from a compiled directory. Media stays on disk.
    pub fn load(root: impl AsRef<Path>) -> Result<Self, Error> {
        let root = root.as_ref();
        let manifest = Manifest::from_bytes(&read(&root.join(MANIFEST_PATH))?)?;
        let mut documents = std::collections::BTreeMap::new();
        for id in manifest.documents.keys() {
            let doc: Document = versioned(&read(&root.join(document_path(id)))?)?;
            if doc.id != *id {
                return Err(Error::Invalid(format!("unexpected document ID for {id}")));
            }
            manifest.check_document(&doc)?;
            documents.insert(id.clone(), doc);
        }
        Ok(Self {
            manifest,
            documents,
        })
    }

    /// Serialize only the catalog and bodies. Use Compilation::bundle_files to include media.
    pub fn files(&self) -> Result<Files, Error> {
        self.manifest.validate()?;
        if self.documents.keys().ne(self.manifest.documents.keys()) {
            return Err(Error::Invalid(
                "document files do not match the manifest".into(),
            ));
        }
        let mut files = Files::new();
        files.insert(MANIFEST_PATH.into(), serde_json::to_vec(&self.manifest)?);
        for (id, doc) in &self.documents {
            if !valid_id(id) || id != &doc.id {
                return Err(Error::Invalid(format!("invalid document ID {id}")));
            }
            self.manifest.check_document(doc)?;
            files.insert(document_path(id), serde_json::to_vec(doc)?);
        }
        Ok(files)
    }
}
