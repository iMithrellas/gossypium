//! Profile-specific incremental compilation.
mod catalog;
mod expand;
mod extensions;
mod filter;
mod lower;
mod parse;
mod source;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use crate::{BUNDLE_VERSION, Compilation, Diagnostic, Document, Error, Files, Profile};
use catalog::Catalog;
use extensions::Extensions;
use lower::Resolver;
use parse::Parsed;
use source::{Sources, Stamp};

pub use extensions::Semantic;
pub use parse::slug;

struct CacheEntry {
    stamp: Stamp,
    parsed: Result<Parsed, Diagnostic>,
}

/// One compiler per audience. Keep it alive across edits to reuse previously parsed sources.
/// There is no on-disk cache and nothing in a vault is modified.
#[derive(Default)]
pub struct Compiler {
    profile: Profile,
    extensions: Extensions,
    cache: BTreeMap<String, CacheEntry>,
    last_scan: Option<BTreeMap<String, Stamp>>,
}

impl Compiler {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            ..Self::default()
        }
    }

    /// The immutable policy bound to this compiler's parse cache.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Compile a directory. Inspect `Compilation::diagnostics` before publishing.
    pub fn compile(&mut self, root: impl AsRef<Path>) -> Result<Compilation, Error> {
        self.build(&source::discover(root.as_ref())?)
    }

    /// Return None for a previously seen snapshot. Includes directory, attachment and
    /// Markdown edits. A changed snapshot re-resolves links against all visible pages.
    pub fn compile_if_changed(
        &mut self,
        root: impl AsRef<Path>,
    ) -> Result<Option<Compilation>, Error> {
        let sources = source::discover(root.as_ref())?;
        if self.last_scan.as_ref().is_some_and(|last| {
            last.len() == sources.len()
                && sources
                    .iter()
                    .all(|(path, input)| last.get(path) == Some(&input.stamp))
        }) {
            return Ok(None);
        }
        self.build(&sources).map(Some)
    }

    /// Compile in-memory files using relative, forward-slash vault keys.
    pub fn compile_sources(&mut self, files: &Files) -> Result<Compilation, Error> {
        self.build(&source::memory(files)?)
    }

    fn invalidate(&mut self) {
        self.last_scan = None;
    }

    fn build(&mut self, sources: &Sources<'_>) -> Result<Compilation, Error> {
        let mut output = Compilation::default();
        self.cache.retain(|path, _| sources.contains_key(path));
        let mut catalog = Catalog::default();
        for (path, input) in sources {
            if !source::markdown(path) {
                catalog.add_asset(path);
                continue;
            }
            if self
                .cache
                .get(path)
                .is_some_and(|entry| entry.stamp == input.stamp)
            {
                output.stats.reused += 1;
                continue;
            }
            let parsed = parse::parse(path, &input.bytes()?, &self.profile);
            self.cache.insert(
                path.clone(),
                CacheEntry {
                    stamp: input.stamp.clone(),
                    parsed,
                },
            );
            output.stats.parsed += 1;
        }
        let mut paths = BTreeMap::<String, String>::new();
        let mut slugs = BTreeSet::new();
        let mut pages = Vec::new();
        for (path, item) in &self.cache {
            let parsed = match &item.parsed {
                Ok(page) => page,
                Err(error) => {
                    output.diagnostics.push(error.clone());
                    continue;
                }
            };
            catalog.add_page(path, parsed);
            let Some(page) = parsed.page.as_ref() else {
                continue;
            };
            let mut info = page.info.clone();
            if let Some(other) = paths.get(&info.id) {
                output.diagnostics.push(filter::failure_at(
                    path,
                    page.id_position,
                    "duplicate-id",
                    format!(
                        "id {:?} is already used by {other}. Choose a unique id",
                        info.id
                    ),
                ));
                continue;
            }
            paths.insert(info.id.clone(), path.clone());
            if !slugs.insert((info.section, info.slug.clone())) {
                info.slug.push('-');
                info.slug
                    .push_str(&blake3::hash(info.id.as_bytes()).to_hex()[..10]);
                while !slugs.insert((info.section, info.slug.clone())) {
                    info.slug.push('2');
                }
            }
            output
                .bundle
                .manifest
                .documents
                .insert(info.id.clone(), info);
            pages.push((path, page));
        }
        let mut resolver = Resolver {
            catalog,
            sources,
            extensions: &self.extensions,
            asset_paths: BTreeMap::new(),
            assets: Files::new(),
            locations: BTreeMap::new(),
            diagnostics: output.diagnostics,
        };
        for (path, page) in pages {
            let nodes = resolver.lower(path, page)?;
            let id = page.info.id.clone();
            let document = Document {
                version: BUNDLE_VERSION,
                id: id.clone(),
                metadata: page.metadata.clone(),
                nodes,
            };
            output.bundle.documents.insert(id, document);
        }
        output.assets = resolver.assets;
        output.diagnostics = resolver.diagnostics;
        expand::finish(&mut output, &paths, &resolver.locations);
        output.diagnostics.sort();
        output.diagnostics.dedup();
        self.last_scan = Some(
            sources
                .iter()
                .map(|(path, file)| (path.clone(), file.stamp.clone()))
                .collect(),
        );
        Ok(output)
    }
}
