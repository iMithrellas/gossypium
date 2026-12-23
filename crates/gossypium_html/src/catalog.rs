//! Build navigation once per snapshot. Interleaved groups share one branch
//! in the index. Previous and next always follow the manifest's exact order.

use std::collections::{BTreeMap, BTreeSet};

use gossypium::{BUNDLE_VERSION, Bundle, DocumentInfo, Section};

#[derive(Default)]
pub(crate) struct Catalog<'a> {
    pub chapters: Index<'a>,
    pub wiki: Index<'a>,
    pub backlinks: BTreeMap<&'a str, Vec<&'a DocumentInfo>>,
}

#[derive(Default)]
pub(crate) struct Index<'a> {
    pub pages: Vec<&'a DocumentInfo>,
    pub branches: BTreeMap<&'a [String], Branch<'a>>,
}

#[derive(Default)]
pub(crate) struct Branch<'a> {
    pub number: usize,
    pub entries: Vec<Entry<'a>>,
}

pub(crate) enum Entry<'a> {
    Group(&'a [String]),
    Page(usize),
}

impl<'a> Index<'a> {
    fn push(&mut self, info: &'a DocumentInfo) {
        let groups = info.groups.as_slice();
        for depth in 0..groups.len() {
            let path = &groups[..=depth];
            if !self.branches.contains_key(path) {
                self.branches
                    .entry(&groups[..depth])
                    .or_default()
                    .entries
                    .push(Entry::Group(path));
                let number = self.branches.len();
                self.branches.insert(
                    path,
                    Branch {
                        number,
                        entries: Vec::new(),
                    },
                );
            }
        }
        let position = self.pages.len();
        self.pages.push(info);
        self.branches
            .entry(groups)
            .or_default()
            .entries
            .push(Entry::Page(position));
    }
}

impl<'a> Catalog<'a> {
    pub fn new(bundle: &'a Bundle) -> Result<Self, String> {
        let manifest = &bundle.manifest;
        if manifest.version != BUNDLE_VERSION {
            return Err(format!("unsupported bundle version {}", manifest.version));
        }
        if manifest.order.len() != manifest.documents.len() {
            return Err("incomplete document order".into());
        }

        let mut catalog = Self::default();
        let mut routes = BTreeSet::new();
        for id in &manifest.order {
            let info = manifest
                .documents
                .get(id)
                .ok_or_else(|| format!("unknown document {id}"))?;
            let body = bundle
                .documents
                .get(id)
                .ok_or_else(|| format!("missing body for {id}"))?;
            if info.id != *id || body.id != *id || body.version != BUNDLE_VERSION {
                return Err(format!("inconsistent document or version for {id}"));
            }
            if info.slug.is_empty() || !info.slug.chars().all(|c| c.is_alphanumeric() || c == '-') {
                return Err(format!("unsafe document slug for {id}"));
            }
            if !routes.insert((info.section, info.slug.as_str())) {
                return Err(format!("duplicate route for {id} ({})", info.slug));
            }
            match info.section {
                Section::Chapter => catalog.chapters.push(info),
                Section::Wiki => catalog.wiki.push(info),
            }

            // Invert the graph in one pass. A link and embed from the same
            // source contribute only one backlink, just like Manifest::backlinks.
            for edge in manifest.links.get(id).into_iter().flatten() {
                if edge.target != *id && manifest.documents.contains_key(&edge.target) {
                    let sources = catalog.backlinks.entry(&edge.target).or_default();
                    if sources.last().is_none_or(|last| last.id != *id) {
                        sources.push(info);
                    }
                }
            }
        }
        Ok(catalog)
    }
}
