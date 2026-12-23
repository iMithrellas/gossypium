use std::collections::BTreeMap;

use bevy::{ecs::system::SystemParam, prelude::*};
use gossypium::{DocumentInfo, LinkTarget, Manifest, Section};

use crate::{
    Anchor, CatalogAsset, DocumentAsset, Group, Reader, ReaderAction, ReaderButton, ReaderControls,
    ReaderTheme, ReaderTooltip,
    controls::{ButtonFill, scroll_limit},
    extensions::Renderers,
    media::MediaLibrary,
    reader::{Dirty, ScrollTo},
    render::{Article, FoldBody},
};

/// The persistent overlay. A game can attach a `UiTargetCamera` here.
#[derive(Component)]
pub struct ReaderRoot;

/// Independent native Bevy scroll containers.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReaderViewport {
    Index,
    Article,
}

#[derive(Component)]
pub(crate) struct SelectedResult;

#[derive(Resource)]
pub(crate) struct Surface {
    root: Entity,
    toolbar: Entity,
    status: Entity,
    index: Entity,
    article: Entity,
    preview: Entity,
}

pub(crate) fn mount(mut commands: Commands) {
    let root = commands
        .spawn((ReaderRoot, Node::default(), Name::new("Documentation")))
        .id();
    let toolbar = commands.spawn((Node::default(), ChildOf(root))).id();
    let status = commands.spawn((Text::default(), ChildOf(root))).id();
    let stage = commands
        .spawn((
            Node {
                flex_grow: 1.,
                flex_basis: px(0),
                min_height: px(0),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let index = commands
        .spawn((ReaderViewport::Index, Node::default(), ChildOf(stage)))
        .id();
    let article = commands
        .spawn((
            ReaderViewport::Article,
            Node {
                flex_grow: 1.,
                flex_basis: px(0),
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ChildOf(stage),
        ))
        .id();
    let preview = commands
        .spawn((Text::default(), ChildOf(root), ZIndex(2), Pickable::IGNORE))
        .id();
    commands.insert_resource(Surface {
        root,
        toolbar,
        status,
        index,
        article,
        preview,
    });
}

#[derive(SystemParam)]
pub(crate) struct Content<'w> {
    catalogs: Res<'w, Assets<CatalogAsset>>,
    documents: Res<'w, Assets<DocumentAsset>>,
    media: Res<'w, MediaLibrary>,
    renderers: Res<'w, Renderers>,
    server: Res<'w, AssetServer>,
    images: ResMut<'w, Assets<Image>>,
}

pub(crate) fn refresh(
    mut commands: Commands,
    surface: Res<Surface>,
    mut reader: ResMut<Reader>,
    theme: Res<ReaderTheme>,
    controls: Res<ReaderControls>,
    mut content: Content,
) {
    if theme.is_changed() {
        reader.hide_preview();
        reader.dirty = Dirty::all();
    }
    if controls.is_changed() {
        if !controls.hover_previews {
            reader.hide_preview();
        }
        reader.dirty.frame = true;
    }
    if !(reader.dirty.frame || reader.dirty.index || reader.dirty.page || reader.dirty.preview) {
        return;
    }
    let dirty = std::mem::take(&mut reader.dirty);
    let catalog = reader
        .catalog_handle()
        .and_then(|h| content.catalogs.get(h))
        .map(|a| &a.0);

    if dirty.frame {
        frame(&mut commands, &surface, &reader, &theme, &controls, catalog);
    }
    if dirty.index {
        commands.entity(surface.index).despawn_children();
        if let Some(catalog) = catalog {
            index(&mut commands, surface.index, &reader, &theme, catalog);
        }
    }
    if dirty.page {
        commands.entity(surface.article).despawn_children();
        if reader.document_ready
            && let Some(document) = reader
                .document_handle()
                .and_then(|h| content.documents.get(h))
            && reader.current() == Some(document.0.id.as_str())
            && let Some(manifest) = catalog
        {
            Article {
                commands: &mut commands,
                reader: &reader,
                theme: &theme,
                manifest,
                media: &content.media,
                renderers: &content.renderers,
                server: &content.server,
                images: &mut content.images,
                scope: 0,
                embeds: 0,
            }
            .render(surface.article, &document.0);
        }
    }
    if dirty.preview {
        commands.entity(surface.preview).insert((
            Text::new(reader.preview().unwrap_or_default()),
            TextLayout::linebreak(LineBreak::WordOrCharacter),
            theme.control(),
            TextColor(theme.text),
            Node {
                display: visible(reader.preview().is_some()),
                position_type: PositionType::Absolute,
                max_width: percent(75),
                width: px(360),
                right: px(20),
                bottom: px(20),
                padding: UiRect::all(px(14)),
                border: UiRect::left(px(3)),
                ..default()
            },
            BorderColor::all(theme.accent),
            BackgroundColor(theme.inset),
        ));
    }
}

pub(crate) fn visible(show: bool) -> Display {
    if show { Display::Flex } else { Display::None }
}

fn frame(
    commands: &mut Commands,
    surface: &Surface,
    reader: &Reader,
    theme: &ReaderTheme,
    controls: &ReaderControls,
    manifest: Option<&Manifest>,
) {
    commands.entity(surface.root).insert((
        Node {
            display: visible(reader.open),
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            ..default()
        },
        BackgroundColor(theme.background),
        GlobalZIndex(theme.z_index),
    ));
    commands.entity(surface.index).insert((
        Node {
            display: visible(reader.show_index),
            width: px(theme.index_width),
            max_width: percent(45),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::scroll_y(),
            padding: UiRect::all(px(12)),
            row_gap: px(4),
            ..default()
        },
        BackgroundColor(theme.panel),
    ));
    commands.entity(surface.toolbar).despawn_children().insert((
        Node {
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.,
            padding: UiRect::all(px(10)),
            row_gap: px(5),
            column_gap: px(6),
            border: UiRect::bottom(px(1)),
            ..default()
        },
        BorderColor::all(theme.rule),
        BackgroundColor(theme.panel),
    ));

    use ReaderAction as A;
    let has_neighbor = |delta| manifest.is_some_and(|m| reader.neighbor(m, delta).is_some());
    let lore = if reader.lore { "Lore on" } else { "Lore off" };
    for (label, action, enabled, active) in [
        ("Index", A::ToggleIndex, true, reader.show_index),
        ("Back", A::Back, reader.can_go_back(), false),
        ("Forward", A::Forward, reader.can_go_forward(), false),
        ("Previous", A::Previous, has_neighbor(-1), false),
        ("Next", A::Next, has_neighbor(1), false),
        ("Search", A::StartSearch, true, reader.searching),
        (lore, A::ToggleLore, true, reader.lore),
        ("Reload", A::Reload, true, false),
        ("Close", A::Toggle, true, false),
    ] {
        let entity = control(commands, surface.toolbar, label, theme, active);
        // Wrap whole actions on narrow screens. A wrapping text node reports
        // its narrowest possible width to the flex row's measurement pass.
        commands
            .entity(entity)
            .insert(TextLayout::linebreak(LineBreak::NoWrap));
        if enabled {
            if controls.keyboard
                && let Some((key, _)) = controls
                    .shortcuts
                    .iter()
                    .find(|(_, bound)| **bound == action)
            {
                commands
                    .entity(entity)
                    .insert(ReaderTooltip(format!("{label}  [{key:?}]")));
            }
            commands.entity(entity).insert(ReaderButton(action));
        } else {
            commands
                .entity(entity)
                .remove::<ButtonFill>()
                .insert(TextColor(theme.secondary));
        }
    }

    let status = if let Some(error) = reader.error() {
        error
    } else if !reader.catalog_ready {
        "Loading documentation..."
    } else if reader.current().is_none() {
        "No published documents in this catalog."
    } else if !reader.document_ready {
        "Loading document..."
    } else {
        ""
    };
    commands.entity(surface.status).insert((
        Node {
            display: visible(!status.is_empty()),
            padding: UiRect::all(px(12)),
            ..default()
        },
        Text::new(status),
        TextLayout::linebreak(LineBreak::WordOrCharacter),
        theme.control(),
        TextColor(if reader.error().is_some() {
            theme.error
        } else {
            theme.secondary
        }),
    ));
}

fn control(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    theme: &ReaderTheme,
    active: bool,
) -> Entity {
    let fill = if active { theme.inset } else { Color::NONE };
    commands
        .spawn((
            ChildOf(parent),
            Node {
                flex_shrink: 0.,
                min_width: px(0),
                padding: UiRect::axes(px(9), px(6)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            Text::new(label),
            theme.control(),
            TextLayout::linebreak(LineBreak::WordOrCharacter),
            TextColor(if active { theme.accent } else { theme.text }),
            BackgroundColor(fill),
            ButtonFill(fill),
            Pickable::default(),
        ))
        .id()
}

pub(crate) fn section_name(section: Section) -> &'static str {
    match section {
        Section::Chapter => "Chapters",
        Section::Wiki => "Wiki",
    }
}

pub(crate) fn preview(info: &DocumentInfo) -> ReaderTooltip {
    let mut text = info.title.clone();
    if !info.preview.is_empty() {
        text.push('\n');
        text.push_str(&info.preview);
    }
    ReaderTooltip(text)
}

fn entry(
    commands: &mut Commands,
    parent: Entity,
    info: &DocumentInfo,
    theme: &ReaderTheme,
    active: bool,
) -> Entity {
    let entity = control(commands, parent, &info.title, theme, active);
    commands.entity(entity).insert((
        ReaderButton(ReaderAction::Open(info.id.clone())),
        preview(info),
    ));
    entity
}

fn index(
    commands: &mut Commands,
    root: Entity,
    reader: &Reader,
    theme: &ReaderTheme,
    catalog: &Manifest,
) {
    if reader.searching {
        let count = reader.results.len();
        let noun = if count == 1 { "result" } else { "results" };
        let prompt = format!("Search  {}_\n{count} {noun}  /  Cancel", reader.query);
        let search = control(commands, root, &prompt, theme, true);
        commands
            .entity(search)
            .insert(ReaderButton(ReaderAction::Dismiss));
        if !reader.query.trim().is_empty() {
            for (i, id) in reader.results.iter().enumerate() {
                let Some(info) = catalog.documents.get(id) else {
                    continue;
                };
                let entity = entry(commands, root, info, theme, reader.selected == i);
                if reader.selected == i {
                    commands.entity(entity).insert(SelectedResult);
                }
            }
            return;
        }
    }

    // Create each group under its actual parent, in order of first appearance,
    // even if the global reading order interleaves groups.
    let mut groups = BTreeMap::<Group, Entity>::new();
    'docs: for id in &catalog.order {
        let Some(info) = catalog.documents.get(id) else {
            continue;
        };
        let mut parent = root;
        for depth in 0..=info.groups.len() {
            let group = Group {
                section: info.section,
                path: info.groups[..depth].to_vec(),
            };
            let closed = reader.is_collapsed(&group);
            parent = *groups.entry(group.clone()).or_insert_with(|| {
                let name = group
                    .path
                    .last()
                    .map(String::as_str)
                    .unwrap_or_else(|| section_name(info.section));
                let label = format!("{}  {name}", if closed { "+" } else { "-" });
                let header = control(commands, parent, &label, theme, false);
                commands.entity(header).insert((
                    ReaderButton(ReaderAction::ToggleGroup(group)),
                    TextColor(theme.heading),
                ));
                commands
                    .spawn((
                        ChildOf(parent),
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_shrink: 0.,
                            margin: UiRect::left(px(9)),
                            ..default()
                        },
                    ))
                    .id()
            });
            if closed {
                continue 'docs;
            }
        }
        let active = reader.current() == Some(id.as_str());
        entry(commands, parent, info, theme, active);
        if active {
            for heading in &info.headings {
                let label = format!(
                    "{}{}",
                    "  ".repeat(usize::from(heading.level.min(6))),
                    heading.title
                );
                let current = reader.heading() == Some(heading.id.as_str());
                let entity = control(commands, parent, &label, theme, current);
                commands.entity(entity).insert((
                    ReaderButton(ReaderAction::Follow(LinkTarget::Document {
                        id: id.clone(),
                        heading: Some(heading.id.clone()),
                    })),
                    TextColor(if current {
                        theme.accent
                    } else {
                        theme.secondary
                    }),
                ));
            }
        }
    }
}

/// Expand any collapsed ancestors before layout when following a deep link.
pub(crate) fn reveal_anchor(
    reader: Res<Reader>,
    anchors: Query<(Entity, &Anchor)>,
    parents: Query<&ChildOf>,
    mut folds: Query<(&FoldBody, &mut Node)>,
    mut labels: Query<&mut Text>,
) {
    let Some(ScrollTo::Anchor(target)) = &reader.scroll_to else {
        return;
    };
    let Some((entity, _)) = anchors.iter().find(|(_, anchor)| {
        Some(anchor.document.as_str()) == reader.current() && &anchor.id == target
    }) else {
        return;
    };
    for ancestor in parents.iter_ancestors(entity) {
        if let Ok((fold, mut node)) = folds.get_mut(ancestor)
            && node.display == Display::None
        {
            node.display = Display::Flex;
            if let Ok(mut label) = labels.get_mut(fold.label) {
                label.0 = fold.caption(true);
            }
        }
    }
}

/// Anchor and result positions need the resolved size of the new children.
/// Convert from Bevy's physical layout coordinates back to logical pixels.
pub(crate) fn position(
    mut reader: ResMut<Reader>,
    mut views: Query<(
        &ReaderViewport,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
    anchors: Query<(&Anchor, &ComputedNode, &UiGlobalTransform)>,
    selected: Query<(&ComputedNode, &UiGlobalTransform), With<SelectedResult>>,
) {
    if !reader.open {
        return;
    }
    for (kind, view, transform, mut scroll) in &mut views {
        if view.is_empty() {
            continue;
        }
        let scale = view.inverse_scale_factor();
        let top = transform.translation.y - view.size().y / 2.;
        let offset = |node: &ComputedNode, transform: &UiGlobalTransform| {
            (view.scroll_position.y + transform.translation.y - node.size().y / 2. - top) * scale
        };
        let limit = scroll_limit(view);
        let mut y = scroll.y;
        match (kind, reader.scroll_to.as_ref()) {
            (ReaderViewport::Article, Some(request)) if reader.document_ready => {
                y = match request {
                    ScrollTo::Offset(value) => *value,
                    ScrollTo::End => limit,
                    ScrollTo::Anchor(id) => {
                        match anchors.iter().find(|(anchor, ..)| {
                            &anchor.id == id && Some(anchor.document.as_str()) == reader.current()
                        }) {
                            // A font may still be loading on the first frame.
                            Some((_, node, _)) if node.is_empty() => continue,
                            Some((_, node, transform)) => offset(node, transform) - 12.,
                            None => 0.,
                        }
                    }
                };
                reader.scroll_to = None;
            }
            (ReaderViewport::Index, _) => {
                if reader.reset_index {
                    y = 0.;
                    reader.reset_index = false;
                }
                if reader.reveal_result {
                    if let Ok((node, transform)) = selected.single() {
                        let top = offset(node, transform);
                        let bottom = top + node.size().y * scale;
                        y = y.min(top).max(bottom - view.size().y * scale);
                    }
                    reader.reveal_result = false;
                }
            }
            _ => {}
        }
        let target = y.clamp(0., limit);
        if scroll.y != target {
            scroll.y = target;
        }
    }
}
