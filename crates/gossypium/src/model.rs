//! Published content. Source filenames, raw frontmatter and diagnostics are deliberately absent.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::SearchIndex;

/// Format of both index.gossypium and each .gdoc.
pub const BUNDLE_VERSION: u32 = 1;
/// The only required entry point to a bundle.
pub const MANIFEST_PATH: &str = "index.gossypium";
/// Typed, JSON-compatible custom frontmatter.
pub type Metadata = BTreeMap<String, serde_json::Value>;
/// Vault-independent, forward-slash relative paths mapped to file contents.
pub type Files = BTreeMap<String, Vec<u8>>;

/// Relative file name for an ID obtained from a verified manifest.
pub fn document_path(id: &str) -> String {
    format!("documents/{id}.gdoc")
}

/// Catalog suitable for lazy asset loading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub documents: BTreeMap<String, DocumentInfo>,
    /// IDs in reading order. Group labels are stored in the corresponding summaries.
    pub order: Vec<String>,
    /// Direct relationships by source ID.
    pub links: BTreeMap<String, Vec<Relation>>,
    /// Keyed by relative bundle path.
    pub assets: BTreeMap<String, MediaKind>,
    pub search: SearchIndex,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            version: BUNDLE_VERSION,
            documents: BTreeMap::new(),
            order: Vec::new(),
            links: BTreeMap::new(),
            assets: BTreeMap::new(),
            search: SearchIndex::default(),
        }
    }
}

impl Manifest {
    /// All sources referring to this document, once each, in reading order.
    pub fn backlinks(&self, id: &str) -> Vec<&DocumentInfo> {
        self.order
            .iter()
            .filter(|source| {
                source.as_str() != id
                    && self
                        .links
                        .get(*source)
                        .is_some_and(|links| links.iter().any(|link| link.target == id))
            })
            .filter_map(|source| self.documents.get(source))
            .collect()
    }

    /// Rank visible titles and full text by all matching query terms.
    pub fn search(&self, query: &str) -> Vec<&DocumentInfo> {
        self.search
            .query(query)
            .into_iter()
            .filter_map(|id| self.documents.get(id))
            .collect()
    }
}

/// A materialized bundle. Media bytes are separate so a reader can stream them on demand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bundle {
    pub manifest: Manifest,
    pub documents: BTreeMap<String, Document>,
}

/// Lightweight navigation and preview data for a single document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub id: String,
    pub title: String,
    pub slug: String,
    pub section: Section,
    /// Parent groups, outermost first. The first chapter group names its arc.
    pub groups: Vec<String>,
    pub order: i64,
    pub preview: String,
    pub headings: Vec<Heading>,
    /// Relative bundle paths required to display this document, including embedded content.
    pub assets: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Chapter,
    Wiki,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Relation {
    pub target: String,
    pub kind: RelationKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    Link,
    Embed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub id: String,
    pub metadata: Metadata,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    AnimatedImage,
    Audio,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkTarget {
    Document { id: String, heading: Option<String> },
    External { url: String },
    Asset { path: String },
}

/// Content shared by all backends. Strings are plain text, never trusted markup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    Text {
        text: String,
    },
    Paragraph {
        children: Vec<Node>,
    },
    Heading {
        level: u8,
        id: String,
        children: Vec<Node>,
    },
    Emphasis {
        children: Vec<Node>,
    },
    Strong {
        children: Vec<Node>,
    },
    Strikethrough {
        children: Vec<Node>,
    },
    Code {
        text: String,
    },
    CodeBlock {
        language: String,
        text: String,
    },
    Quote {
        children: Vec<Node>,
    },
    /// None means fixed, Some(true) starts open, Some(false) starts closed.
    Callout {
        label: String,
        title: String,
        fold: Option<bool>,
        children: Vec<Node>,
    },
    List {
        start: Option<u64>,
        children: Vec<Node>,
    },
    Item {
        children: Vec<Node>,
    },
    TaskMarker {
        checked: bool,
    },
    Table {
        alignments: Vec<Alignment>,
        children: Vec<Node>,
    },
    TableHead {
        children: Vec<Node>,
    },
    TableRow {
        children: Vec<Node>,
    },
    TableCell {
        children: Vec<Node>,
    },
    Footnote {
        name: String,
        children: Vec<Node>,
    },
    FootnoteReference {
        name: String,
    },
    Break {
        hard: bool,
    },
    Rule,
    Link {
        target: LinkTarget,
        title: String,
        lore: bool,
        children: Vec<Node>,
    },
    /// Source is a relative bundle asset path or an explicit HTTP(S) URL.
    Media {
        source: String,
        media: MediaKind,
        alt: String,
        title: String,
        width: Option<u32>,
        height: Option<u32>,
    },
    Transclusion {
        document: String,
        heading: Option<String>,
        children: Vec<Node>,
    },
    Custom {
        name: String,
        value: String,
        /// Readable text for search, previews and consumers without a renderer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<String>,
    },
}

impl Node {
    /// The ordered child list, empty for leaves.
    pub fn children(&self) -> &[Node] {
        match self {
            Self::Paragraph { children }
            | Self::Heading { children, .. }
            | Self::Emphasis { children }
            | Self::Strong { children }
            | Self::Strikethrough { children }
            | Self::Quote { children }
            | Self::Callout { children, .. }
            | Self::List { children, .. }
            | Self::Item { children }
            | Self::Table { children, .. }
            | Self::TableHead { children }
            | Self::TableRow { children }
            | Self::TableCell { children }
            | Self::Footnote { children, .. }
            | Self::Link { children, .. }
            | Self::Transclusion { children, .. } => children,
            _ => &[],
        }
    }

    #[cfg(feature = "compiler")]
    pub(crate) fn children_mut(&mut self) -> &mut [Node] {
        match self {
            Self::Paragraph { children }
            | Self::Heading { children, .. }
            | Self::Emphasis { children }
            | Self::Strong { children }
            | Self::Strikethrough { children }
            | Self::Quote { children }
            | Self::Callout { children, .. }
            | Self::List { children, .. }
            | Self::Item { children }
            | Self::Table { children, .. }
            | Self::TableHead { children }
            | Self::TableRow { children }
            | Self::TableCell { children }
            | Self::Footnote { children, .. }
            | Self::Link { children, .. }
            | Self::Transclusion { children, .. } => children,
            _ => &mut [],
        }
    }
}

/// Readable text for previews, indexing, simple renderers and accessibility labels.
pub fn plain_text(nodes: &[Node]) -> String {
    let mut text = String::new();
    append_text(nodes, &mut text);
    text.trim().to_owned()
}

pub(crate) fn append_text(nodes: &[Node], text: &mut String) {
    for node in nodes {
        match node {
            Node::Text { text: s } | Node::Code { text: s } => text.push_str(s),
            Node::Media { alt, .. } => text.push_str(alt),
            Node::Custom {
                value, fallback, ..
            } => text.push_str(fallback.as_deref().unwrap_or(value)),
            Node::CodeBlock { text: s, .. } => {
                text.push_str(s);
                text.push('\n');
            }
            Node::Break { .. } | Node::Rule => text.push('\n'),
            Node::Callout {
                title, children, ..
            } => {
                text.push_str(title);
                text.push('\n');
                append_text(children, text);
            }
            Node::Paragraph { .. }
            | Node::Heading { .. }
            | Node::Item { .. }
            | Node::TableCell { .. }
            | Node::Transclusion { .. } => {
                append_text(node.children(), text);
                text.push('\n');
            }
            _ => append_text(node.children(), text),
        }
    }
}
