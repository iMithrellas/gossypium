use std::collections::BTreeMap;
use std::path::Path;

use super::{
    parse::{Page, Parsed, slug},
    source::{markdown, media},
};
use crate::Section;

#[derive(Clone, Copy)]
pub(super) enum Target<'a> {
    Page(&'a Page),
    File(&'a str),
    Hidden,
    Missing,
    Ambiguous,
    Outside,
}

#[derive(Default)]
pub(super) struct Catalog<'a> {
    paths: BTreeMap<String, Vec<&'a str>>,
    names: BTreeMap<String, Vec<&'a str>>,
    targets: BTreeMap<&'a str, Target<'a>>,
}

fn without_extension(name: &str) -> &str {
    if markdown(name) {
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    } else {
        name
    }
}

fn lookup_key(path: &str) -> String {
    without_extension(path).to_lowercase()
}

fn normalized(base: &str, name: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in base.split('/').chain(name.split('/')) {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            _ if part.contains(['\\', ':', '\0']) => return None,
            _ => parts.push(part),
        }
    }
    Some(lookup_key(&parts.join("/")))
}

impl<'a> Catalog<'a> {
    fn add_name(&mut self, key: String, path: &'a str) {
        if key.is_empty() {
            return;
        }
        let items = self.names.entry(key).or_default();
        if !items.contains(&path) {
            items.push(path);
        }
    }

    pub fn add_page(&mut self, path: &'a str, parsed: &'a Parsed) {
        self.paths.entry(lookup_key(path)).or_default().push(path);
        if let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) {
            self.add_name(slug(stem), path);
        }
        for alias in &parsed.aliases {
            self.add_name(slug(alias), path);
        }
        let target = if let Some(ref page) = parsed.page {
            self.add_name(slug(&page.info.title), path);
            self.add_name(slug(&page.info.id), path);
            Target::Page(page)
        } else {
            Target::Hidden
        };
        self.targets.insert(path, target);
    }

    pub fn add_asset(&mut self, path: &'a str) {
        self.paths
            .entry(path.to_lowercase())
            .or_default()
            .push(path);
        if let Some(name) = path.rsplit('/').next() {
            self.add_name(name.to_lowercase(), path);
        }
        self.targets.insert(path, Target::File(path));
    }

    fn choose(&self, candidates: &[&'a str]) -> Target<'a> {
        let mut visible = candidates
            .iter()
            .filter_map(|path| self.targets.get(path).copied())
            .filter(|t| !matches!(t, Target::Hidden));
        let Some(first) = visible.next() else {
            return Target::Hidden;
        };
        let Some(second) = visible.next() else {
            return first;
        };
        // Preserve the Go resolver's chapter priority when exactly one chapter
        // and one wiki page share a basename. Other collisions need a path.
        if visible.next().is_none()
            && let (Target::Page(a), Target::Page(b)) = (first, second)
            && a.info.section != b.info.section
            && a.info.slug == b.info.slug
        {
            return if a.info.section == Section::Chapter {
                first
            } else {
                second
            };
        }
        Target::Ambiguous
    }

    pub fn resolve(&self, source: &str, name: &str, wiki: bool) -> Target<'a> {
        if name.is_empty() {
            return self.targets[source];
        }
        let base = source.rsplit_once('/').map_or("", |(dir, _)| dir);
        let explicit = name.starts_with('/') || name.starts_with("./") || name.starts_with("../");
        let primary = if name.starts_with('/') || (wiki && name.contains('/') && !explicit) {
            ""
        } else {
            base
        };
        let Some(key) = normalized(primary, name) else {
            return Target::Outside;
        };
        if let Some(paths) = self.paths.get(&key) {
            return self.choose(paths);
        }
        if explicit {
            return Target::Missing;
        }
        let fallback = if primary.is_empty() { base } else { "" };
        if let Some(key) = normalized(fallback, name)
            && let Some(paths) = self.paths.get(&key)
        {
            return self.choose(paths);
        }
        if name.contains('/') {
            return Target::Missing;
        }
        let key = if media(name).is_some() {
            name.to_lowercase()
        } else {
            slug(without_extension(name))
        };
        self.names
            .get(&key)
            .map_or(Target::Missing, |paths| self.choose(paths))
    }
}
