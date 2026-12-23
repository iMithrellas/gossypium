//! Translate semantic blocks into Bevy layout nodes. Inline formatting shares
//! a text layout so wrapping, shaping, hit testing and font fallback all use
//! Bevy's normal text pipeline.
use bevy::{prelude::*, text::LineHeight};
use gossypium::{Alignment, Document, LinkTarget, Manifest, Node as Semantic, plain_text};

use crate::{
    Binding, Reader, ReaderAction, ReaderButton, ReaderMedia, ReaderTheme, ReaderTooltip,
    extensions::Renderers,
    media::MediaLibrary,
    ui::{preview, section_name, visible},
};

/// Identifies the active document subtree. Its entity survives data-provider
/// changes, searches and preview updates.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RenderedDocument(pub String);

/// Heading or footnote destination. Including the source document disambiguates
/// identical heading IDs in transclusions.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub document: String,
    pub id: String,
}

#[derive(Component)]
pub(crate) struct FoldBody {
    pub label: Entity,
    title: String,
}

impl FoldBody {
    pub fn caption(&self, open: bool) -> String {
        format!("{}  {}", if open { "-" } else { "+" }, self.title)
    }
}

pub(crate) struct Article<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub reader: &'a Reader,
    pub theme: &'a ReaderTheme,
    pub manifest: &'a Manifest,
    pub media: &'a MediaLibrary,
    pub renderers: &'a Renderers,
    pub server: &'a AssetServer,
    pub images: &'a mut Assets<Image>,
    pub scope: usize,
    pub embeds: usize,
}

#[derive(Clone)]
struct Style {
    font: TextFont,
    color: Color,
    justify: Justify,
    strike: bool,
    code: bool,
    link: Option<(LinkTarget, ReaderTooltip)>,
}

impl Style {
    fn body(theme: &ReaderTheme) -> Self {
        Self {
            font: theme.body(),
            color: theme.text,
            justify: Justify::Start,
            strike: false,
            code: false,
            link: None,
        }
    }
}

/// A block may be interrupted by nested blocks or host widgets. The next span
/// lazily starts a new Text entity after the interruption.
struct Flow<'a> {
    parent: Entity,
    document: &'a str,
    run: Option<Entity>,
}

fn column(gap: f32) -> Node {
    Node {
        min_width: px(0),
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.,
        row_gap: px(gap),
        ..default()
    }
}

impl Article<'_, '_, '_> {
    pub fn render(&mut self, viewport: Entity, document: &Document) {
        let theme = self.theme;
        let manifest = self.manifest;
        // A newly replaced manifest may be visible before Bevy delivers its
        // change event. Never attach a stale body to a different catalog.
        let Some(info) = manifest.documents.get(&document.id) else {
            return;
        };
        let root = self
            .commands
            .spawn((
                RenderedDocument(document.id.clone()),
                Node {
                    width: percent(100),
                    max_width: px(theme.article_width),
                    padding: UiRect::all(px(theme.article_padding)),
                    ..column(theme.block_gap)
                },
                ChildOf(viewport),
            ))
            .id();
        let trail = std::iter::once(section_name(info.section))
            .chain(info.groups.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("   /   ");
        self.label(root, trail, theme.secondary);

        if !matches!(document.nodes.first(), Some(Semantic::Heading { level: 1, children, .. })
            if plain_text(children) == info.title)
        {
            self.commands.spawn((
                Text::new(&info.title),
                theme.heading(1),
                TextColor(theme.heading),
                TextLayout::linebreak(LineBreak::WordOrCharacter),
                ChildOf(root),
            ));
        }
        self.nodes(root, &document.id, &document.nodes, &Style::body(theme));

        let backlinks = manifest.backlinks(&document.id);
        if !backlinks.is_empty() {
            self.rule(root);
            self.label(root, "Referenced by", theme.secondary);
            for source in backlinks {
                let entity = self.label(root, &source.title, theme.link);
                self.commands.entity(entity).insert((
                    ReaderButton(ReaderAction::Open(source.id.clone())),
                    preview(source),
                    Underline,
                    Pickable::default(),
                ));
            }
        }
    }

    fn label(&mut self, parent: Entity, title: impl Into<String>, color: Color) -> Entity {
        self.commands
            .spawn((
                Text::new(title),
                self.theme.control(),
                TextColor(color),
                TextLayout::linebreak(LineBreak::WordOrCharacter),
                Node {
                    flex_shrink: 0.,
                    ..default()
                },
                ChildOf(parent),
            ))
            .id()
    }

    fn rule(&mut self, parent: Entity) {
        self.commands.spawn((
            Node {
                width: percent(100),
                height: px(1),
                flex_shrink: 0.,
                ..default()
            },
            BackgroundColor(self.theme.rule),
            ChildOf(parent),
        ));
    }

    fn inset(&mut self, parent: Entity, edge: Color) -> Entity {
        self.commands
            .spawn((
                Node {
                    border: UiRect::left(px(3)),
                    padding: UiRect::all(px(14)),
                    ..column(self.theme.block_gap * 0.7)
                },
                BackgroundColor(self.theme.panel),
                BorderColor::all(edge),
                ChildOf(parent),
            ))
            .id()
    }

    fn run(&mut self, flow: &mut Flow, style: &Style) -> Entity {
        *flow.run.get_or_insert_with(|| {
            self.commands
                .spawn((
                    Text::default(),
                    style.font.clone(),
                    TextColor(style.color),
                    LineHeight::RelativeToFont(self.theme.line_height),
                    TextLayout::new(style.justify, LineBreak::WordOrCharacter),
                    Node {
                        min_width: px(0),
                        flex_shrink: 0.,
                        ..default()
                    },
                    ChildOf(flow.parent),
                ))
                .id()
        })
    }

    fn span(&mut self, flow: &mut Flow, style: &Style, value: impl Into<String>) -> Entity {
        let parent = self.run(flow, style);
        let mut entity = self.commands.spawn((
            TextSpan::new(value),
            style.font.clone(),
            TextColor(style.color),
            LineHeight::RelativeToFont(self.theme.line_height),
            ChildOf(parent),
        ));
        if style.strike {
            entity.insert(Strikethrough);
        }
        if style.code {
            entity.insert(TextBackgroundColor(self.theme.inset));
        }
        if let Some((target, tooltip)) = &style.link {
            entity.insert((
                ReaderButton(ReaderAction::Follow(target.clone())),
                tooltip.clone(),
                Underline,
                Pickable::default(),
            ));
        }
        entity.id()
    }

    fn link(&self, style: &Style, target: &LinkTarget, title: &str) -> Style {
        let tooltip = match target {
            LinkTarget::Document { id, .. } => {
                let Some(info) = self.manifest.documents.get(id) else {
                    return style.clone();
                };
                preview(info)
            }
            LinkTarget::External { url } => ReaderTooltip(url.clone()),
            LinkTarget::Asset { path } => {
                if !self.manifest.assets.contains_key(path) {
                    return style.clone();
                }
                ReaderTooltip(if title.is_empty() {
                    path.clone()
                } else {
                    title.to_owned()
                })
            }
        };
        Style {
            color: self.theme.link,
            link: Some((target.clone(), tooltip)),
            ..style.clone()
        }
    }

    fn nodes(&mut self, parent: Entity, document: &str, nodes: &[Semantic], style: &Style) {
        self.emit(
            &mut Flow {
                parent,
                document,
                run: None,
            },
            nodes,
            style,
        );
    }

    fn emit(&mut self, flow: &mut Flow, nodes: &[Semantic], style: &Style) {
        use Semantic as S;
        let theme = self.theme;
        let manifest = self.manifest;
        let renderers = self.renderers;
        let parent = flow.parent;
        let document = flow.document;
        // Standalone media uses a width-constrained UI node. Only mix it
        // into a text layout when it is actually part of a run of prose.
        let inline_media = nodes.len() > 1
            && nodes.iter().any(|node| {
                matches!(
                    node,
                    S::Text { .. }
                        | S::Code { .. }
                        | S::Emphasis { .. }
                        | S::Strong { .. }
                        | S::Strikethrough { .. }
                        | S::Link { .. }
                        | S::FootnoteReference { .. }
                        | S::Break { .. }
                        | S::Custom { .. }
                )
            });
        for node in nodes {
            match node {
                S::Text { text } => {
                    self.span(flow, style, text);
                }
                S::Emphasis { children }
                | S::Strong { children }
                | S::Strikethrough { children } => {
                    let mut styled = style.clone();
                    match node {
                        S::Emphasis { .. } => styled.font.style = FontStyle::Italic,
                        S::Strong { .. } => styled.font.weight = FontWeight::BOLD,
                        _ => styled.strike = true,
                    }
                    self.emit(flow, children, &styled);
                }
                S::Code { text } => {
                    let code = Style {
                        font: theme.code(),
                        code: true,
                        ..style.clone()
                    };
                    self.span(flow, &code, text);
                }
                S::Break { hard } => {
                    self.span(flow, style, if *hard { "\n" } else { " " });
                }
                S::Link {
                    target,
                    title,
                    lore,
                    children,
                } => {
                    if *lore && !self.reader.lore {
                        self.emit(flow, children, style);
                    } else {
                        let linked = self.link(style, target, title);
                        self.emit(flow, children, &linked);
                    }
                }
                S::TaskMarker { checked } => {
                    let marker = Style {
                        color: theme.accent,
                        ..style.clone()
                    };
                    self.span(flow, &marker, if *checked { "[x] " } else { "[ ] " });
                }
                S::FootnoteReference { name } => {
                    let target = LinkTarget::Document {
                        // Embedded notes have names scoped to this copy and
                        // must jump within the displayed page.
                        id: self.reader.current().unwrap_or(document).to_owned(),
                        heading: Some(format!("g:note-{}-{name}", self.scope)),
                    };
                    let mut note = self.link(style, &target, "");
                    note.font = theme.control();
                    note.link = Some((target, ReaderTooltip(format!("Footnote {name}"))));
                    self.span(flow, &note, format!("[{name}]"));
                }
                S::Media {
                    source,
                    media,
                    alt,
                    title,
                    width,
                    height,
                } => {
                    if let Some(source) =
                        self.media
                            .resolve(self.reader.index.as_ref(), self.manifest, source)
                    {
                        let media = ReaderMedia {
                            document: document.into(),
                            source,
                            kind: *media,
                            alt: alt.clone(),
                            title: title.clone(),
                            width: *width,
                            height: *height,
                            inline: inline_media || flow.run.is_some(),
                        };
                        self.media_node(flow, style, media);
                    } else {
                        self.span(flow, style, format!("[Unavailable: {alt}]"));
                    }
                }
                S::Custom {
                    name,
                    value,
                    fallback,
                } => {
                    let binding = Binding {
                        document: document.to_owned(),
                        name: name.clone(),
                        value: value.clone(),
                    };
                    let renderer = renderers.0.get(name);
                    let entity = if renderer.is_some_and(|renderer| renderer.block) {
                        flow.run = None;
                        self.commands.spawn((column(6.), ChildOf(parent))).id()
                    } else {
                        self.span(flow, style, fallback.as_ref().unwrap_or(value))
                    };
                    let mut element = self.commands.entity(entity);
                    element.insert((
                        binding.clone(),
                        ReaderButton(ReaderAction::Activate(entity)),
                        Pickable::default(),
                    ));
                    if let Some(renderer) = renderer {
                        (renderer.render)(&binding, &mut element);
                    }
                }
                S::Paragraph { children } | S::Item { children } | S::TableCell { children } => {
                    flow.run = None;
                    self.nodes(parent, document, children, style);
                }
                S::Heading {
                    level,
                    id,
                    children,
                } => {
                    flow.run = None;
                    let heading = self
                        .commands
                        .spawn((
                            Anchor {
                                document: document.into(),
                                id: if self.scope == 0 {
                                    id.clone()
                                } else {
                                    format!("g:embed-{}-{id}", self.scope)
                                },
                            },
                            Node {
                                margin: UiRect::top(px(6)),
                                ..column(4.)
                            },
                            ChildOf(parent),
                        ))
                        .id();
                    let styled = Style {
                        font: theme.heading(*level),
                        color: theme.heading,
                        ..style.clone()
                    };
                    self.nodes(heading, document, children, &styled);
                }
                S::CodeBlock { language, text } => {
                    flow.run = None;
                    let block = self.inset(parent, theme.rule);
                    if !language.is_empty() {
                        self.label(block, language, theme.secondary);
                    }
                    self.commands.spawn((
                        ChildOf(block),
                        Text::new(text),
                        theme.code(),
                        TextColor(theme.text),
                        LineHeight::RelativeToFont(theme.line_height),
                        TextLayout::linebreak(LineBreak::AnyCharacter),
                    ));
                }
                S::Quote { children } => {
                    flow.run = None;
                    let block = self.inset(parent, theme.rule);
                    let mut quoted = style.clone();
                    quoted.font.style = FontStyle::Italic;
                    self.nodes(block, document, children, &quoted);
                }
                S::Callout {
                    label,
                    title,
                    fold,
                    children,
                } => {
                    flow.run = None;
                    let panel = self.inset(parent, theme.accent);
                    let title = if title.is_empty() || title.eq_ignore_ascii_case(label) {
                        label.clone()
                    } else {
                        format!("{label}   /   {title}")
                    };
                    let body = if let Some(open) = fold {
                        let label = self.label(panel, "", theme.accent);
                        let fold = FoldBody { label, title };
                        let caption = fold.caption(*open);
                        let body = self
                            .commands
                            .spawn((
                                Node {
                                    display: visible(*open),
                                    ..column(theme.block_gap)
                                },
                                fold,
                                ChildOf(panel),
                            ))
                            .id();
                        self.commands.entity(label).insert((
                            Text::new(caption),
                            ReaderButton(ReaderAction::ToggleFold(body)),
                            Pickable::default(),
                        ));
                        body
                    } else {
                        self.label(panel, title, theme.accent);
                        panel
                    };
                    self.nodes(body, document, children, style);
                }
                S::List { start, children } => {
                    flow.run = None;
                    let list = self.commands.spawn((column(6.), ChildOf(parent))).id();
                    for (i, item) in children.iter().enumerate() {
                        let row = self
                            .commands
                            .spawn((
                                Node {
                                    column_gap: px(10),
                                    flex_shrink: 0.,
                                    ..default()
                                },
                                ChildOf(list),
                            ))
                            .id();
                        let marker = start.map_or_else(
                            || "-".into(),
                            |start| format!("{}.", start.saturating_add(i as u64)),
                        );
                        self.label(row, marker, theme.accent);
                        let body = self
                            .commands
                            .spawn((
                                Node {
                                    flex_grow: 1.,
                                    flex_basis: px(0),
                                    ..column(6.)
                                },
                                ChildOf(row),
                            ))
                            .id();
                        self.nodes(body, document, std::slice::from_ref(item), style);
                    }
                }
                S::Table {
                    alignments,
                    children,
                } => {
                    flow.run = None;
                    let table = self
                        .commands
                        .spawn((
                            Node {
                                padding: UiRect::all(px(1)),
                                ..column(1.)
                            },
                            BackgroundColor(theme.rule),
                            ChildOf(parent),
                        ))
                        .id();
                    for row in children {
                        self.table_row(table, document, row, alignments, style);
                    }
                }
                S::TableHead { .. } | S::TableRow { .. } => {
                    flow.run = None;
                    self.table_row(parent, document, node, &[], style);
                }
                S::Footnote { name, children } => {
                    flow.run = None;
                    let note = self
                        .commands
                        .spawn((
                            Anchor {
                                document: self.reader.current().unwrap_or(document).into(),
                                id: format!("g:note-{}-{name}", self.scope),
                            },
                            column(4.),
                            ChildOf(parent),
                        ))
                        .id();
                    self.label(note, format!("[{name}]"), theme.accent);
                    let small = Style {
                        font: theme.control(),
                        color: theme.secondary,
                        ..style.clone()
                    };
                    self.nodes(note, document, children, &small);
                }
                S::Rule => {
                    flow.run = None;
                    self.rule(parent);
                }
                S::Transclusion {
                    document: source,
                    heading,
                    children,
                } => {
                    flow.run = None;
                    let Some(info) = manifest.documents.get(source) else {
                        continue;
                    };
                    let block = self.inset(parent, theme.link);
                    let label = self.label(block, &info.title, theme.link);
                    self.commands.entity(label).insert((
                        Underline,
                        Pickable::default(),
                        preview(info),
                        ReaderButton(ReaderAction::Follow(LinkTarget::Document {
                            id: source.clone(),
                            heading: heading.clone(),
                        })),
                    ));
                    let outer = self.scope;
                    self.embeds += 1;
                    self.scope = self.embeds;
                    self.nodes(block, source, children, style);
                    self.scope = outer;
                }
            }
        }
    }

    fn table_row(
        &mut self,
        table: Entity,
        document: &str,
        row: &Semantic,
        alignments: &[Alignment],
        style: &Style,
    ) {
        let header = matches!(row, Semantic::TableHead { .. });
        let cells = row.children();
        let columns = alignments
            .len()
            .max(cells.len())
            .clamp(1, u16::MAX as usize);
        let grid = self
            .commands
            .spawn((
                Node {
                    display: Display::Grid,
                    grid_template_columns: RepeatedGridTrack::flex(columns as u16, 1.),
                    flex_shrink: 0.,
                    column_gap: px(1),
                    ..default()
                },
                ChildOf(table),
            ))
            .id();
        for (i, cell) in cells.iter().enumerate() {
            let fill = if header {
                self.theme.inset
            } else {
                self.theme.panel
            };
            let parent = self
                .commands
                .spawn((
                    Node {
                        padding: UiRect::axes(px(10), px(7)),
                        ..column(4.)
                    },
                    BackgroundColor(fill),
                    ChildOf(grid),
                ))
                .id();
            let mut styled = style.clone();
            styled.justify = match alignments.get(i) {
                Some(Alignment::Center) => Justify::Center,
                Some(Alignment::Right) => Justify::Right,
                Some(Alignment::Left) => Justify::Left,
                _ => Justify::Start,
            };
            if header {
                styled.font.weight = FontWeight::BOLD;
                styled.color = self.theme.heading;
            }
            self.nodes(parent, document, std::slice::from_ref(cell), &styled);
        }
    }

    fn media_node(&mut self, flow: &mut Flow, style: &Style, media: ReaderMedia) {
        let parent = if media.inline {
            self.run(flow, style)
        } else {
            flow.parent
        };
        let entity = self.commands.spawn(ChildOf(parent)).id();
        #[cfg(feature = "animated-images")]
        let animation = crate::animation::start(self.commands, entity, self.server, &media);
        #[cfg(not(feature = "animated-images"))]
        let animation: Option<Handle<Image>> = None;
        if let Some(image) = animation.or_else(|| media.image(self.server, self.images)) {
            media.install_image(&mut self.commands.entity(entity), image);
        } else {
            media.show_label(&mut self.commands.entity(entity), self.theme);
        }
        let action = style.link.as_ref().map_or_else(
            || ReaderAction::Activate(entity),
            |(target, _)| ReaderAction::Follow(target.clone()),
        );
        let tooltip = if media.title.is_empty() {
            media.label()
        } else {
            media.title.clone()
        };
        self.commands.entity(entity).insert((
            media,
            ReaderButton(action),
            ReaderTooltip(tooltip),
            Pickable::default(),
        ));
    }
}
