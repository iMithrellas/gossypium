//! Translate parser events into the public AST only after the visible catalog is complete.
use std::collections::BTreeMap;

use percent_encoding::percent_decode_str;
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag};

use super::{
    catalog::{Catalog, Target},
    extensions::Extensions,
    parse::{Page, Spanned, slug, wiki_label},
    source::{Sources, media},
};
use crate::{
    Alignment, Diagnostic, Error, Files, LinkTarget, MediaKind, Node, Severity, is_external_url,
    plain_text,
};

pub(super) type Locations = BTreeMap<(String, String), (usize, usize)>;

pub(super) struct Resolver<'a> {
    pub catalog: Catalog<'a>,
    pub sources: &'a Sources<'a>,
    pub extensions: &'a Extensions,
    pub asset_paths: BTreeMap<String, String>,
    pub assets: Files,
    pub locations: Locations,
    pub diagnostics: Vec<Diagnostic>,
}

impl Resolver<'_> {
    pub fn lower(&mut self, path: &str, page: &Page) -> Result<Vec<Node>, Error> {
        let mut reader = Reader {
            page,
            path,
            resolver: self,
            next_heading: 0,
        };
        reader.nodes(&mut page.events.iter(), true)
    }

    fn asset(&mut self, path: &str) -> Result<String, Error> {
        if let Some(asset) = self.asset_paths.get(path) {
            return Ok(asset.clone());
        }
        let bytes = self.sources[path].bytes()?;
        let extension = path
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let name = format!("assets/{}.{extension}", blake3::hash(&bytes).to_hex());
        self.assets
            .entry(name.clone())
            .or_insert_with(|| bytes.into_owned());
        self.asset_paths.insert(path.into(), name.clone());
        Ok(name)
    }
}

struct Reader<'a, 'r, 'v> {
    page: &'a Page,
    path: &'a str,
    resolver: &'r mut Resolver<'v>,
    next_heading: usize,
}

impl Reader<'_, '_, '_> {
    fn nodes(
        &mut self,
        events: &mut std::slice::Iter<'_, Spanned>,
        autolink: bool,
    ) -> Result<Vec<Node>, Error> {
        let mut out = Vec::new();
        while let Some((event, range)) = events.next() {
            let at = range.start;
            match event {
                Event::End(_) => break,
                Event::Text(text) => {
                    let diagnostics = &mut self.resolver.diagnostics;
                    self.resolver
                        .extensions
                        .parse(text, &mut out, autolink, |delta, message| {
                            let (line, column) = self.page.location(at + delta);
                            diagnostics.push(Diagnostic {
                                path: self.path.into(),
                                line,
                                column,
                                severity: Severity::Error,
                                code: "semantic-node",
                                message,
                            });
                        });
                }
                Event::Start(Tag::CodeBlock(style)) => {
                    let language = match style {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().unwrap_or("").into()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    let mut text = String::new();
                    for (event, _) in events.by_ref() {
                        match event {
                            Event::Text(s) => text.push_str(s),
                            Event::End(_) => break,
                            _ => {}
                        }
                    }
                    out.push(Node::CodeBlock { language, text });
                }
                Event::Start(tag) => {
                    let children = self.nodes(
                        events,
                        autolink && !matches!(tag, Tag::Link { .. } | Tag::Image { .. }),
                    )?;
                    if matches!(tag, Tag::Paragraph | Tag::HtmlBlock) {
                        split_paragraph(children, &mut out);
                    } else {
                        let node = self.container(at, tag, children)?;
                        // A suppressed unlabelled embed contributes no
                        // element or empty paragraph to the visible tree.
                        if !matches!(&node, Node::Text { text } if text.is_empty()) {
                            out.push(node);
                        }
                    }
                }
                Event::Code(text) => out.push(Node::Code {
                    text: text.to_string(),
                }),
                Event::Html(text)
                | Event::InlineHtml(text)
                | Event::InlineMath(text)
                | Event::DisplayMath(text) => out.push(Node::Text {
                    text: text.to_string(),
                }),
                Event::SoftBreak | Event::HardBreak => out.push(Node::Break {
                    hard: matches!(event, Event::HardBreak),
                }),
                Event::Rule => out.push(Node::Rule),
                Event::FootnoteReference(name) => out.push(Node::FootnoteReference {
                    name: name.to_string(),
                }),
                Event::TaskListMarker(checked) => out.push(Node::TaskMarker { checked: *checked }),
            }
        }
        Ok(out)
    }

    fn container(&mut self, at: usize, tag: &Tag<'_>, children: Vec<Node>) -> Result<Node, Error> {
        Ok(match tag {
            Tag::Heading { level, .. } => {
                let id = self.page.info.headings[self.next_heading].id.clone();
                self.next_heading += 1;
                Node::Heading {
                    level: *level as u8,
                    id,
                    children,
                }
            }
            Tag::Emphasis => Node::Emphasis { children },
            Tag::Strong => Node::Strong { children },
            Tag::Strikethrough => Node::Strikethrough { children },
            Tag::BlockQuote(Some(kind)) => Node::Callout {
                label: format!("{kind:?}").to_lowercase(),
                title: format!("{kind:?}"),
                fold: None,
                children,
            },
            Tag::BlockQuote(None) => callout(children),
            Tag::List(start) => Node::List {
                start: *start,
                children,
            },
            Tag::Item => Node::Item { children },
            Tag::Table(columns) => Node::Table {
                alignments: columns
                    .iter()
                    .map(|alignment| match alignment {
                        pulldown_cmark::Alignment::None => Alignment::None,
                        pulldown_cmark::Alignment::Left => Alignment::Left,
                        pulldown_cmark::Alignment::Center => Alignment::Center,
                        pulldown_cmark::Alignment::Right => Alignment::Right,
                    })
                    .collect(),
                children,
            },
            Tag::TableHead => Node::TableHead { children },
            Tag::TableRow => Node::TableRow { children },
            Tag::TableCell => Node::TableCell { children },
            Tag::FootnoteDefinition(name) => Node::Footnote {
                name: name.to_string(),
                children,
            },
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                title,
                ..
            } => self.reference(
                at,
                *link_type,
                matches!(tag, Tag::Image { .. }),
                dest_url,
                title,
                children,
            )?,
            // Disabled parser extensions should never erase their content.
            _ => Node::Paragraph { children },
        })
    }

    fn warning(&mut self, at: usize, code: &'static str, message: impl Into<String>) {
        let (line, column) = self.page.location(at);
        self.resolver.diagnostics.push(Diagnostic {
            path: self.path.into(),
            line,
            column,
            severity: Severity::Warning,
            code,
            message: message.into(),
        });
    }

    fn reference(
        &mut self,
        at: usize,
        ty: LinkType,
        embed: bool,
        dest: &str,
        title: &str,
        mut children: Vec<Node>,
    ) -> Result<Node, Error> {
        let lore = matches!(ty, LinkType::WikiLink { .. });
        let mut label = plain_text(&children);
        let dest = dest.trim();
        // In Markdown tables the alias separator must be escaped as \|.
        // Pulldown includes the escaping backslash in this destination.
        let dest = if matches!(ty, LinkType::WikiLink { has_pothole: true }) {
            dest.strip_suffix('\\').unwrap_or(dest)
        } else {
            dest
        };
        if lore && label.is_empty() {
            label = dest.into();
            children.push(Node::Text {
                text: label.clone(),
            });
        }
        let url = if ty == LinkType::Email {
            format!("mailto:{dest}")
        } else {
            dest.to_owned()
        };
        if is_external_url(&url, true) {
            if embed {
                if url.to_ascii_lowercase().starts_with("mailto:") {
                    self.warning(
                        at,
                        "unsafe-url",
                        "media must use an HTTP(S) URL or a vault path",
                    );
                    return Ok(Node::Text { text: label });
                }
                let media = media(url.split(['?', '#']).next().unwrap_or_default())
                    .unwrap_or(MediaKind::Image);
                return Ok(media_node(url, media, label, title, lore));
            }
            return Ok(Node::Link {
                target: LinkTarget::External { url },
                title: title.into(),
                lore,
                children,
            });
        }
        let (name, fragment) = dest.split_once('#').unwrap_or((dest, ""));
        let name = percent_decode_str(name.trim()).decode_utf8_lossy();
        let fragment = percent_decode_str(fragment.trim()).decode_utf8_lossy();
        // An embed has no user-visible target string. A degraded wikilink
        // keeps the authored display text, never an inferred title or path.
        let plain = || {
            let text = if matches!(ty, LinkType::WikiLink { has_pothole: false }) {
                if embed {
                    String::new()
                } else {
                    wiki_label(dest)
                }
            } else {
                label.clone()
            };
            Node::Text { text }
        };
        let target = match self.resolver.catalog.resolve(self.path, &name, lore) {
            Target::Hidden => return Ok(plain()),
            Target::Missing => {
                self.warning(
                    at,
                    "missing-reference",
                    format!("cannot resolve {dest:?}. Check the vault path, filename or alias"),
                );
                return Ok(plain());
            }
            Target::Outside => {
                self.warning(at, "unsafe-url", format!("invalid path or URL {dest:?}. Use a path inside the vault or an HTTP(S) link"));
                return Ok(plain());
            }
            Target::Ambiguous => {
                self.warning(
                    at,
                    "ambiguous-reference",
                    format!("multiple matches for {dest:?}. Qualify it with a directory"),
                );
                return Ok(plain());
            }
            Target::File(path) => {
                let source = self.resolver.asset(path)?;
                if embed && let Some(kind) = media(path) {
                    return Ok(media_node(source, kind, label, title, lore));
                }
                LinkTarget::Asset { path: source }
            }
            Target::Page(page) => {
                let id = page.info.id.clone();
                let heading = if fragment.is_empty() {
                    None
                } else {
                    let key = slug(&fragment);
                    if let Some(found) = page
                        .info
                        .headings
                        .iter()
                        .find(|h| h.id == key || slug(&h.title) == key)
                    {
                        Some(found.id.clone())
                    } else if slug(&page.info.title) == key {
                        None
                    } else {
                        self.warning(at, "missing-heading", format!("no visible heading {fragment:?} in {name:?}. Check the text after #"));
                        return Ok(plain());
                    }
                };
                if embed {
                    self.resolver.locations.insert(
                        (self.page.info.id.clone(), id.clone()),
                        self.page.location(at),
                    );
                    return Ok(Node::Transclusion {
                        document: id,
                        heading,
                        children: Vec::new(),
                    });
                }
                LinkTarget::Document { id, heading }
            }
        };
        Ok(Node::Link {
            target,
            title: title.into(),
            lore,
            children,
        })
    }
}

fn media_node(source: String, media: MediaKind, mut alt: String, title: &str, wiki: bool) -> Node {
    let (mut width, mut height) = (None, None);
    if wiki {
        let (w, h) = alt.split_once('x').unwrap_or((&alt, ""));
        width = w.parse::<u32>().ok().filter(|v| *v > 0);
        if width.is_some() {
            height = h.parse::<u32>().ok().filter(|v| *v > 0);
            alt.clear();
        }
    }
    Node::Media {
        source,
        media,
        alt,
        title: title.into(),
        width,
        height,
    }
}

fn split_paragraph(children: Vec<Node>, out: &mut Vec<Node>) {
    let mut inline = Vec::new();
    for child in children {
        if matches!(child, Node::Transclusion { .. }) {
            if !inline.is_empty() {
                out.push(Node::Paragraph {
                    children: std::mem::take(&mut inline),
                });
            }
            out.push(child);
        } else {
            inline.push(child);
        }
    }
    if !inline.is_empty() {
        out.push(Node::Paragraph { children: inline });
    }
}

fn callout(mut children: Vec<Node>) -> Node {
    let Some(Node::Paragraph { children: first }) = children.first_mut() else {
        return Node::Quote { children };
    };
    let end = first
        .iter()
        .position(|node| matches!(node, Node::Break { .. }))
        .unwrap_or(first.len());
    let line = plain_text(&first[..end]);
    let Some((label, rest)) = line
        .strip_prefix("[!")
        .and_then(|line| line.split_once(']'))
    else {
        return Node::Quote { children };
    };
    if label.is_empty()
        || !label
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Node::Quote { children };
    }
    let (fold, text) = match rest.as_bytes().first() {
        Some(b'+') => (Some(true), &rest[1..]),
        Some(b'-') => (Some(false), &rest[1..]),
        _ => (None, rest),
    };
    let title = if text.trim().is_empty() {
        label
    } else {
        text.trim()
    }
    .to_owned();
    first.drain(..(end + 1).min(first.len()));
    if first.is_empty() {
        children.remove(0);
    }
    Node::Callout {
        label: label.to_lowercase(),
        title,
        fold,
        children,
    }
}
