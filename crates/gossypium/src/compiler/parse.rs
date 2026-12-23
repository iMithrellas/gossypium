use std::{collections::BTreeSet, ops::Range, path::Path};

use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeWithOffset};
use serde_json::Value;

use super::filter::{
    Frontmatter, RemovedColumns, failure, failure_at, frontmatter, plain_field, sections,
};
use crate::{Diagnostic, DocumentInfo, Heading, Metadata, Profile, Section, bundle::valid_id};

/// Filename and heading normalization compatible with legacy links, including Unicode text.
pub fn slug(text: &str) -> String {
    let mut name = String::new();
    let mut separated = false;
    for c in text.trim().chars() {
        if c.is_alphanumeric() {
            if separated && !name.is_empty() {
                name.push('-');
            }
            name.extend(c.to_lowercase().filter(|c| c.is_alphanumeric()));
            separated = false;
        } else if c.is_whitespace() || c == '-' || c == '_' {
            separated = true;
        }
    }
    name
}

fn title_case(name: &str) -> String {
    name.split('-')
        .filter_map(|word| {
            let mut letters = word.chars();
            Some(letters.next()?.to_uppercase().collect::<String>() + letters.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn field<'a>(meta: &'a Metadata, name: &str) -> Option<&'a str> {
    meta.get(name)?
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn aliases(metadata: &Metadata) -> Vec<String> {
    ["aliases", "alias", "title", "id"]
        .iter()
        .filter_map(|key| metadata.get(*key))
        .flat_map(|value| match value {
            Value::Array(values) => values.as_slice(),
            scalar => std::slice::from_ref(scalar),
        })
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) type Spanned = (Event<'static>, Range<usize>);

/// Only a name lookup for suppressed links survives for an excluded document.
/// This type never participates in wire serialization.
pub(super) struct Parsed {
    pub aliases: Vec<String>,
    pub page: Option<Page>,
}

pub(super) struct Page {
    pub info: DocumentInfo,
    pub id_position: (usize, usize),
    pub metadata: Metadata,
    pub events: Vec<Spanned>,
    body: String,
    removed: RemovedColumns,
    starts: Vec<usize>,
    skipped: usize,
}

impl Page {
    pub fn location(&self, offset: usize) -> (usize, usize) {
        let row = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let column = self
            .body
            .get(self.starts[row]..offset)
            .map_or(1, |s| s.chars().count() + 1);
        let column = column + self.removed.before(row, offset - self.starts[row]);
        (self.skipped + row + 1, column)
    }
}

/// A display name is independent of the destination's publication status.
/// It must never include a vault directory, extension or heading selector.
pub(super) fn wiki_label(destination: &str) -> String {
    let path = destination.split('#').next().unwrap_or_default();
    let path = percent_decode_str(path.trim()).decode_utf8_lossy();
    let leaf = path.rsplit('/').next().unwrap_or_default();
    if super::source::markdown(leaf) {
        leaf.rsplit_once('.').map_or(leaf, |p| p.0).to_owned()
    } else {
        leaf.to_owned()
    }
}

fn headings(events: &mut Vec<Spanned>) -> (Option<String>, Vec<Heading>) {
    let mut headings = Vec::new();
    let mut title = None;
    let mut remove = 0;
    let mut used = BTreeSet::new();
    for (i, (event, _)) in events.iter().enumerate() {
        let Event::Start(Tag::Heading { level, id, .. }) = event else {
            continue;
        };
        let mut label = String::new();
        let mut bare_target = false;
        for (j, (part, _)) in events.iter().enumerate().skip(i + 1) {
            match part {
                // Pulldown repeats unaliased destinations as text. Do not copy
                // a hidden embed's path into a title, slug or outline before
                // the profile-specific catalog is available.
                Event::Start(Tag::Link {
                    link_type: LinkType::WikiLink { has_pothole: false },
                    dest_url,
                    ..
                }) => {
                    label.push_str(&wiki_label(dest_url));
                    bare_target = true;
                }
                Event::Start(Tag::Image {
                    link_type: LinkType::WikiLink { has_pothole: false },
                    ..
                }) => {
                    bare_target = true;
                }
                Event::End(TagEnd::Link | TagEnd::Image) => bare_target = false,
                _ if bare_target => {}
                // Titles and the outline are collected before the link graph exists.
                // Use the built-in readable text without invoking host validators twice.
                Event::Text(text) if text.contains("{{") => {
                    let mut nodes = Vec::new();
                    super::extensions::Extensions::default().parse(
                        text,
                        &mut nodes,
                        false,
                        |_, _| {},
                    );
                    crate::model::append_text(&nodes, &mut label);
                }
                Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) => {
                    label.push_str(text)
                }
                Event::SoftBreak | Event::HardBreak => label.push(' '),
                Event::End(TagEnd::Heading(_)) => {
                    if i == 0 && *level as u8 == 1 && !label.trim().is_empty() {
                        title = Some(label.trim().to_owned());
                        remove = j + 1;
                    } else {
                        let mut base = slug(id.as_deref().unwrap_or(&label));
                        if base.is_empty() {
                            base = "section".into();
                        }
                        let mut anchor = base.clone();
                        let mut n = 2;
                        while !used.insert(anchor.clone()) {
                            anchor = format!("{base}-{n}");
                            n += 1;
                        }
                        headings.push(Heading {
                            level: *level as u8,
                            id: anchor,
                            title: label.trim().into(),
                        });
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    events.drain(..remove);
    (title, headings)
}

fn summary(
    path: &str,
    header: &Frontmatter,
    title: Option<String>,
    headings: Vec<Heading>,
) -> Result<DocumentInfo, Diagnostic> {
    let meta = &header.fields;
    for key in ["title", "arc"] {
        if field(meta, key).is_some_and(|s| !plain_field(s)) {
            return Err(failure_at(
                path,
                header.position(key),
                "navigation-metadata",
                format!(
                    "use plain text for {key}. Put links, comments and conditional sections in the body"
                ),
            ));
        }
    }
    let hash = blake3::hash(path.as_bytes()).to_hex();
    let id = match meta.get("id") {
        None => format!("doc-{}", &hash[..24]),
        Some(Value::String(s)) if valid_id(s) => s.clone(),
        _ => {
            return Err(failure_at(
                path,
                header.position("id"),
                "document-id",
                "id must contain 1–128 ASCII letters, numbers, underscores or hyphens",
            ));
        }
    };
    let stem = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let mut name = slug(stem);
    if name.is_empty() {
        name = format!("page-{}", &hash[..12]);
    }
    let title = title
        .or_else(|| field(meta, "title").map(String::from))
        .unwrap_or_else(|| {
            if slug(stem).is_empty() {
                stem.to_owned()
            } else {
                title_case(&name)
            }
        });
    let mut groups: Vec<String> = path.split('/').map(str::to_owned).collect();
    groups.pop();
    let root = groups
        .first()
        .map(|name| name.to_lowercase())
        .unwrap_or_default();
    let story = matches!(root.as_str(), "story" | "chapter" | "chapters");
    if story || root == "wiki" {
        groups.remove(0);
    }
    let section = if story || field(meta, "type").is_some_and(|s| s.eq_ignore_ascii_case("chapter"))
    {
        if let Some(arc) = field(meta, "arc")
            && groups.first().is_none_or(|g| g != arc)
        {
            if groups.is_empty() {
                groups.push(arc.to_owned());
            } else {
                groups[0] = arc.to_owned();
            }
        }
        Section::Chapter
    } else {
        Section::Wiki
    };
    let order = meta
        .get("order")
        .or_else(|| meta.get("chapter"))
        .and_then(|n| n.as_i64().or_else(|| n.as_str()?.parse().ok()))
        .unwrap_or(0);
    Ok(DocumentInfo {
        id,
        title,
        slug: name,
        section,
        groups,
        order,
        preview: String::new(),
        headings,
        assets: vec![],
    })
}

pub(super) fn parse(path: &str, bytes: &[u8], profile: &Profile) -> Result<Parsed, Diagnostic> {
    let source = std::str::from_utf8(bytes).map_err(|error| {
        let line = bytes[..error.valid_up_to()]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        failure(path, line, "encoding", "save this Markdown file as UTF-8")
    })?;
    let (header, body, skipped) = frontmatter(path, source)?;
    let aliases = aliases(&header.fields);
    if !profile.allows(&header.fields) {
        return Ok(Parsed {
            aliases,
            page: None,
        });
    }
    let (body, removed) = sections(path, body, skipped, profile)?;
    let mut starts = vec![0];
    starts.extend(body.match_indices('\n').map(|(i, _)| i + 1));
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_HEADING_ATTRIBUTES;
    // Both backends treat inline HTML as literal text. Normalize it before merging
    // so application delimiters such as <<term>> can span an HTML token.
    let parser = Parser::new_ext(&body, options)
        .into_offset_iter()
        .map(|(event, range)| {
            let event = match event {
                Event::InlineHtml(text) => Event::Text(text),
                other => other,
            };
            (event, range)
        });
    let mut depth = 0;
    let mut events = Vec::new();
    for (event, range) in TextMergeWithOffset::new(parser) {
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        if depth > 48 {
            return Err(failure(
                path,
                skipped + starts.partition_point(|&n| n <= range.start),
                "nesting",
                "reduce Markdown nesting to 48 levels or fewer",
            ));
        }
        events.push((event.into_static(), range));
    }
    let (title, headings) = headings(&mut events);
    let info = summary(path, &header, title, headings)?;
    let metadata = profile.exported(&header.fields);
    Ok(Parsed {
        aliases,
        page: Some(Page {
            info,
            id_position: header.position("id"),
            metadata,
            events,
            body,
            removed,
            starts,
            skipped,
        }),
    })
}
