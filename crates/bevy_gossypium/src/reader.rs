use std::collections::BTreeSet;

use bevy::{asset::AssetPath, prelude::*};
use gossypium::{LinkTarget, Manifest, Section};

use crate::{CatalogAsset, DocumentAsset};

/// A section or a complete group path within that section.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Group {
    pub section: Section,
    pub path: Vec<String>,
}

/// The host, a controller mapping and the built-in controls all use this API.
/// Commands referring to unknown IDs never initiate a filesystem request.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum ReaderAction {
    Open(String),
    Follow(LinkTarget),
    Back,
    Forward,
    Previous,
    Next,
    Toggle,
    /// Leave search first, otherwise hide the reader.
    Dismiss,
    ToggleLore,
    ToggleIndex,
    ToggleGroup(Group),
    StartSearch,
    Search(String),
    SelectResult(isize),
    Confirm,
    /// Scroll the article by this many logical pixels.
    Scroll(f32),
    /// Move by viewport-sized increments with a little reading overlap.
    Page(isize),
    Top,
    End,
    ToggleFold(Entity),
    /// Dispatch an activation to a custom binding or a media element.
    Activate(Entity),
    /// Re-request the catalog and active body using their Bevy asset paths.
    Reload,
}

#[derive(Clone, Debug)]
pub(crate) struct Visit {
    pub id: String,
    pub heading: Option<String>,
    pub offset: f32,
}

impl Visit {
    pub fn new(id: String, heading: Option<String>) -> Self {
        Self {
            id,
            heading,
            offset: 0.,
        }
    }
}

#[derive(Default)]
pub(crate) struct Dirty {
    pub frame: bool,
    pub index: bool,
    pub page: bool,
    pub preview: bool,
}

impl Dirty {
    pub fn all() -> Self {
        Self {
            frame: true,
            index: true,
            page: true,
            preview: true,
        }
    }
}

pub(crate) enum ScrollTo {
    Offset(f32),
    End,
    Anchor(String),
}

/// Read-only state for HUDs, host navigation and diagnostics. Send [`ReaderAction`]
/// messages to change it. Handles keep only the catalog and current body resident.
#[derive(Resource)]
pub struct Reader {
    pub(crate) index: Option<AssetPath<'static>>,
    pub(crate) catalog: Option<Handle<CatalogAsset>>,
    pub(crate) document: Option<Handle<DocumentAsset>>,
    pub(crate) catalog_ready: bool,
    pub(crate) document_ready: bool,
    pub(crate) catalog_error: Option<String>,
    pub(crate) document_error: Option<String>,
    pub(crate) open: bool,
    pub(crate) lore: bool,
    pub(crate) show_index: bool,
    pub(crate) collapsed: BTreeSet<Group>,
    pub(crate) searching: bool,
    pub(crate) query: String,
    pub(crate) results: Vec<String>,
    pub(crate) selected: usize,
    pub(crate) preview: Option<(Entity, String)>,
    pub(crate) scroll_to: Option<ScrollTo>,
    pub(crate) reset_index: bool,
    pub(crate) reveal_result: bool,
    pub(crate) dirty: Dirty,
    current: Option<Visit>,
    back: Vec<Visit>,
    forward: Vec<Visit>,
}

impl Reader {
    pub(crate) fn new(
        index: Option<AssetPath<'static>>,
        start: Option<String>,
        open: bool,
        lore: bool,
    ) -> Self {
        Self {
            index,
            catalog: None,
            document: None,
            catalog_ready: false,
            document_ready: false,
            catalog_error: None,
            document_error: None,
            open,
            lore,
            show_index: true,
            collapsed: default(),
            searching: false,
            query: default(),
            results: default(),
            selected: 0,
            preview: None,
            scroll_to: None,
            reset_index: false,
            reveal_result: false,
            dirty: Dirty::all(),
            current: start.map(|id| Visit::new(id, None)),
            back: default(),
            forward: default(),
        }
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_ref().map(|visit| visit.id.as_str())
    }

    pub fn heading(&self) -> Option<&str> {
        self.current.as_ref()?.heading.as_deref()
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn lore_enabled(&self) -> bool {
        self.lore
    }
    pub fn index_visible(&self) -> bool {
        self.show_index
    }
    pub fn is_searching(&self) -> bool {
        self.searching
    }
    pub fn is_collapsed(&self, group: &Group) -> bool {
        self.collapsed.contains(group)
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn results(&self) -> &[String] {
        &self.results
    }

    pub fn selected_result(&self) -> Option<&str> {
        self.results.get(self.selected).map(String::as_str)
    }

    pub fn preview(&self) -> Option<&str> {
        self.preview.as_ref().map(|(_, text)| text.as_str())
    }

    pub fn catalog_handle(&self) -> Option<&Handle<CatalogAsset>> {
        self.catalog.as_ref()
    }

    pub fn document_handle(&self) -> Option<&Handle<DocumentAsset>> {
        self.document.as_ref()
    }

    pub fn catalog_ready(&self) -> bool {
        self.catalog_ready
    }
    pub fn document_ready(&self) -> bool {
        self.document_ready
    }

    /// The last load or development compilation failure. A failed reload can
    /// leave a previous successful document visible.
    pub fn error(&self) -> Option<&str> {
        self.catalog_error
            .as_deref()
            .or(self.document_error.as_deref())
    }

    pub(crate) fn hide_preview(&mut self) {
        if self.preview.take().is_some() {
            self.dirty.preview = true;
        }
    }

    pub(crate) fn set_open(&mut self, open: bool) {
        if open != self.open {
            self.open = open;
            self.hide_preview();
            self.dirty.frame = true;
        }
    }

    pub(crate) fn set_search(&mut self, query: Option<String>, manifest: Option<&Manifest>) {
        self.hide_preview();
        self.dirty.frame |= self.searching != query.is_some();
        self.searching = query.is_some();
        if self.searching {
            self.show_index = true;
        }
        self.query = query.unwrap_or_default();
        self.update_results(manifest);
    }

    fn update_results(&mut self, manifest: Option<&Manifest>) {
        self.results.clear();
        if let Some(manifest) = manifest
            && !self.query.trim().is_empty()
        {
            self.results.extend(
                manifest
                    .search(&self.query)
                    .into_iter()
                    .map(|info| info.id.clone()),
            );
        }
        self.selected = 0;
        self.reveal_result = false;
        self.dirty.index = true;
        self.reset_index = true;
    }

    pub(crate) fn discard_body(&mut self) {
        self.document = None;
        self.document_ready = false;
        self.document_error = None;
        self.dirty.page = true;
    }

    /// Remove departed IDs, including those still on the history stacks.
    pub(crate) fn reconcile(&mut self, manifest: &Manifest) {
        let known = |v: &Visit| manifest.documents.contains_key(&v.id);
        self.back.retain(known);
        self.forward.retain(known);
        if !self.current.as_ref().is_some_and(known) {
            self.current = manifest
                .order
                .first()
                .cloned()
                .map(|id| Visit::new(id, None));
            self.scroll_to = Some(ScrollTo::Offset(0.));
            self.discard_body();
        }
        self.catalog_ready = true;
        self.catalog_error = None;
        self.hide_preview();
        self.update_results(Some(manifest));
        self.dirty = Dirty::all();
    }

    pub(crate) fn neighbor(&self, manifest: &Manifest, delta: isize) -> Option<String> {
        let current = self.current()?;
        let i = manifest.order.iter().position(|id| id == current)?;
        manifest.order.get(i.checked_add_signed(delta)?).cloned()
    }

    pub(crate) fn navigate(&mut self, target: Visit, offset: f32, manifest: Option<&Manifest>) {
        if let Some(manifest) = manifest {
            if !manifest.documents.contains_key(&target.id) {
                return;
            }
        } else {
            // Startup commands can arrive before the first asynchronous catalog load.
            self.current = Some(target.clone());
        }
        if self.searching {
            self.set_search(None, manifest);
        }
        if let Some(visit) = &mut self.current
            && (visit.id != target.id || visit.heading != target.heading)
        {
            visit.offset = offset;
            self.back.push(visit.clone());
            self.forward.clear();
        }
        let scroll = match &target.heading {
            Some(heading) => ScrollTo::Anchor(heading.clone()),
            None => ScrollTo::Offset(0.),
        };
        self.select(target, scroll);
    }

    pub(crate) fn history(&mut self, backwards: bool, offset: f32) {
        let (from, to) = if backwards {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        if let Some(target) = from.pop() {
            if let Some(visit) = &mut self.current {
                visit.offset = offset;
                to.push(visit.clone());
            }
            let scroll = ScrollTo::Offset(target.offset);
            self.select(target, scroll);
        }
    }

    fn select(&mut self, target: Visit, scroll: ScrollTo) {
        if self.current() != Some(target.id.as_str()) {
            self.discard_body();
        }
        self.set_open(true);
        self.current = Some(target);
        self.scroll_to = Some(scroll);
        self.hide_preview();
        self.dirty.frame = true;
        self.dirty.index = true;
    }
}
