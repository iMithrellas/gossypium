//! Translate the semantic tree directly. No Markdown parsing or HTML passthrough.

use std::{collections::BTreeSet, fmt::Write};

use gossypium::{Alignment, LinkTarget, Manifest, MediaKind, Node, is_external_url};

use crate::{
    Renderer,
    html::{asset, component, escape_html as esc, heading_id, preview, route},
};

pub(crate) fn render(renderer: &Renderer, manifest: &Manifest, nodes: &[Node], out: &mut String) {
    Prose {
        renderer,
        manifest,
        out,
        scope: 0,
        embeds: 0,
        references: BTreeSet::new(),
    }
    .nodes(nodes);
}

struct Prose<'a> {
    renderer: &'a Renderer,
    manifest: &'a Manifest,
    out: &'a mut String,
    // A section can be embedded more than once, including inside other embeds.
    scope: usize,
    embeds: usize,
    references: BTreeSet<String>,
}

impl Prose<'_> {
    fn nodes(&mut self, nodes: &[Node]) {
        for node in nodes {
            self.node(node);
        }
    }

    fn wrap(&mut self, tag: &str, nodes: &[Node]) {
        write!(self.out, "<{tag}>").unwrap();
        self.nodes(nodes);
        write!(self.out, "</{tag}>").unwrap();
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Text { text } => self.out.push_str(&esc(text)),
            Node::Paragraph { children } => self.paragraph(children),
            Node::Heading {
                level,
                id,
                children,
            } => {
                let level = (*level).clamp(1, 6);
                let mut id = heading_id(id);
                if self.scope != 0 {
                    id = format!("g:embed-{}-{id}", self.scope).into();
                }
                write!(self.out, r#"<h{level} id="{}">"#, esc(&id)).unwrap();
                self.nodes(children);
                write!(self.out, "</h{level}>").unwrap();
            }
            Node::Emphasis { children } => self.wrap("em", children),
            Node::Strong { children } => self.wrap("strong", children),
            Node::Strikethrough { children } => self.wrap("del", children),
            Node::Code { text } => write!(self.out, "<code>{}</code>", esc(text)).unwrap(),
            Node::CodeBlock { language, text } => {
                self.out.push_str("<pre><code");
                if let Some(lang) = language.split_whitespace().next() {
                    write!(self.out, r#" class="language-{}""#, esc(lang)).unwrap();
                }
                write!(self.out, ">{}</code></pre>", esc(text)).unwrap();
            }
            Node::Quote { children } => self.wrap("blockquote", children),
            Node::Callout {
                label,
                title,
                fold,
                children,
            } => {
                let (tag, caption, open) = match fold {
                    None => ("aside", "p", ""),
                    Some(true) => ("details", "summary", " open"),
                    Some(false) => ("details", "summary", ""),
                };
                let title = if title.is_empty() { label } else { title };
                write!(
                    self.out,
                    r#"<{tag} class="callout" data-callout="{}"{open}><{caption} class="callout-title">{}</{caption}>"#,
                    esc(label), esc(title)
                ).unwrap();
                self.nodes(children);
                write!(self.out, "</{tag}>").unwrap();
            }
            Node::List {
                start: Some(start),
                children,
            } => {
                write!(self.out, r#"<ol start="{start}">"#).unwrap();
                self.nodes(children);
                self.out.push_str("</ol>");
            }
            Node::List {
                start: None,
                children,
            } => self.wrap("ul", children),
            Node::Item { children } => self.wrap("li", children),
            Node::TaskMarker { checked } => {
                let checked = if *checked { " checked" } else { "" };
                write!(
                    self.out,
                    r#"<input type="checkbox" aria-label="Task" disabled{checked}> "#
                )
                .unwrap();
            }
            Node::Table {
                alignments,
                children,
            } => self.table(alignments, children),
            Node::TableHead { children } => self.head(&[], children),
            Node::TableRow { children } => self.row(&[], children, false),
            Node::TableCell { children } => self.wrap("td", children),
            Node::Footnote { name, children } => {
                let key = self.note_key(name);
                write!(self.out, r#"<aside class="footnote" role="doc-footnote" id="g:note-{key}"><strong>[{}]</strong>"#, esc(name)).unwrap();
                self.nodes(children);
                if self.references.contains(&key) {
                    write!(self.out, r##" <a href="#g:ref-{}" role="doc-backlink" aria-label="Back to reference {}">↩</a>"##, component(&key), esc(name)).unwrap();
                }
                self.out.push_str("</aside>");
            }
            Node::FootnoteReference { name } => {
                let key = self.note_key(name);
                self.out.push_str("<sup");
                if self.references.insert(key.clone()) {
                    write!(self.out, r#" id="g:ref-{key}""#).unwrap();
                }
                write!(
                    self.out,
                    r##"><a href="#g:note-{}" role="doc-noteref">[{}]</a></sup>"##,
                    component(&key),
                    esc(name)
                )
                .unwrap();
            }
            // Preserve the Go reader's hard-wrapped dialogue and verse.
            Node::Break { .. } => self.out.push_str("<br>\n"),
            Node::Rule => self.out.push_str("<hr>"),
            Node::Link {
                target,
                title,
                lore,
                children,
            } => self.link(target, title, *lore, children),
            Node::Media {
                source,
                media,
                alt,
                title,
                width,
                height,
            } => {
                self.media(source, *media, alt, title, (*width, *height));
            }
            Node::Transclusion {
                document,
                heading,
                children,
            } => {
                let Some(info) = self.manifest.documents.get(document) else {
                    return;
                };
                write!(
                    self.out,
                    r#"<aside class="embed"><a class="source" href="{}">"#,
                    route(info, heading.as_deref())
                )
                .unwrap();
                self.out.push_str(&esc(&info.title));
                self.out.push_str("</a>");
                let outer = self.scope;
                self.embeds += 1;
                self.scope = self.embeds;
                self.nodes(children);
                self.scope = outer;
                self.out.push_str("</aside>");
            }
            Node::Custom {
                name,
                value,
                fallback,
            } => match self.renderer.extensions.get(name) {
                Some(render) => self.out.push_str(&render(value)),
                None => self
                    .out
                    .push_str(&esc(fallback.as_deref().unwrap_or(value))),
            },
        }
    }

    // Markdown can place a block embed on its own line inside a paragraph.
    // A browser would implicitly close <p> before <aside> and invent extra
    // paragraphs. Split at the embed and consume only the adjacent line breaks.
    fn paragraph(&mut self, children: &[Node]) {
        let mut start = 0;
        for (i, node) in children.iter().enumerate() {
            if matches!(node, Node::Transclusion { .. }) {
                let end = if i > start && matches!(children[i - 1], Node::Break { .. }) {
                    i - 1
                } else {
                    i
                };
                if end > start {
                    self.wrap("p", &children[start..end]);
                }
                self.node(node);
                start = i + 1;
                if matches!(children.get(start), Some(Node::Break { .. })) {
                    start += 1;
                }
            }
        }
        if start < children.len() {
            self.wrap("p", &children[start..]);
        }
    }

    fn note_key(&self, name: &str) -> String {
        format!("{}-{}", self.scope, component(name))
    }

    fn link(&mut self, target: &LinkTarget, title: &str, lore: bool, children: &[Node]) {
        let href = match target {
            LinkTarget::Document { id, heading } => self
                .manifest
                .documents
                .get(id)
                .map(|info| route(info, heading.as_deref())),
            LinkTarget::Asset { path } => asset(self.manifest, path),
            LinkTarget::External { url } => is_external_url(url, true).then(|| url.clone()),
        };
        let Some(href) = href else {
            self.nodes(children);
            return;
        };
        write!(self.out, r#"<a href="{}""#, esc(&href)).unwrap();
        if self.renderer.theme.lore && lore {
            self.out.push_str(r#" class="lore-link""#);
        }
        if let LinkTarget::Document { id, .. } = target {
            preview(self.out, &self.manifest.documents[id]);
        }
        if !title.is_empty() {
            write!(self.out, r#" title="{}""#, esc(title)).unwrap();
        }
        self.out.push('>');
        self.nodes(children);
        self.out.push_str("</a>");
    }

    fn media(
        &mut self,
        source: &str,
        kind: MediaKind,
        alt: &str,
        title: &str,
        size: (Option<u32>, Option<u32>),
    ) {
        let Some(src) = asset(self.manifest, source)
            .or_else(|| is_external_url(source, false).then(|| source.to_owned()))
        else {
            self.out.push_str(&esc(alt));
            return;
        };
        let tag = match kind {
            MediaKind::Image | MediaKind::AnimatedImage => "img",
            MediaKind::Video => "video",
            MediaKind::Audio => "audio",
        };
        write!(self.out, r#"<{tag} src="{}""#, esc(&src)).unwrap();
        if !title.is_empty() {
            write!(self.out, r#" title="{}""#, esc(title)).unwrap();
        }
        if kind != MediaKind::Audio {
            for (name, value) in [("width", size.0), ("height", size.1)] {
                if let Some(px) = value {
                    write!(self.out, r#" {name}="{px}""#).unwrap();
                }
            }
        }
        if tag == "img" {
            write!(
                self.out,
                r#" alt="{}" loading="lazy" decoding="async">"#,
                esc(alt)
            )
            .unwrap();
        } else {
            let label = if !alt.is_empty() {
                alt
            } else if !title.is_empty() {
                title
            } else {
                tag
            };
            write!(
                self.out,
                r#" controls preload="metadata" aria-label="{0}">{0}</{tag}>"#,
                esc(label)
            )
            .unwrap();
        }
    }

    fn table(&mut self, align: &[Alignment], children: &[Node]) {
        self.out.push_str(
            r#"<div class="table-wrap" role="region" aria-label="Table" tabindex="0"><table>"#,
        );
        let mut rows = children;
        if let Some((Node::TableHead { children: head }, body)) = children.split_first() {
            self.head(align, head);
            rows = body;
        }
        self.out.push_str("<tbody>");
        for row in rows {
            if let Node::TableRow { children } = row {
                self.row(align, children, false);
            } else {
                self.node(row);
            }
        }
        self.out.push_str("</tbody></table></div>");
    }

    fn head(&mut self, align: &[Alignment], cells: &[Node]) {
        self.out.push_str("<thead>");
        if let [Node::TableRow { children }] = cells {
            self.row(align, children, true);
        } else {
            self.row(align, cells, true);
        }
        self.out.push_str("</thead>");
    }

    fn row(&mut self, align: &[Alignment], cells: &[Node], header: bool) {
        self.out.push_str("<tr>");
        let (tag, scope) = if header {
            ("th", r#" scope="col""#)
        } else {
            ("td", "")
        };
        for (i, cell) in cells.iter().enumerate() {
            let class = match align.get(i) {
                Some(Alignment::Left) => r#" class="left""#,
                Some(Alignment::Center) => r#" class="center""#,
                Some(Alignment::Right) => r#" class="right""#,
                _ => "",
            };
            write!(self.out, "<{tag}{scope}{class}>").unwrap();
            if let Node::TableCell { children } = cell {
                self.nodes(children);
            } else {
                self.node(cell);
            }
            write!(self.out, "</{tag}>").unwrap();
        }
        self.out.push_str("</tr>");
    }
}
