use std::collections::{BTreeMap, HashSet};

use bevy::{
    ecs::system::SystemParam,
    input::{ButtonState, keyboard::KeyboardInput, mouse::MouseScrollUnit},
    picking::pointer::PointerId,
    prelude::*,
    ui::UiScale,
};
use gossypium::LinkTarget;

use crate::{
    Binding, BindingActivated, CatalogAsset, LinkRequested, MediaActivated, Reader, ReaderAction,
    ReaderMedia, ReaderRoot, ReaderTheme, ReaderViewport,
    media::MediaLibrary,
    reader::{ScrollTo, Visit},
    render::FoldBody,
};

/// Change these bindings before startup or at runtime. Remove a map entry to
/// unbind a key. The closed reader only listens for the toggle shortcut.
#[derive(Resource, Clone, Debug)]
pub struct ReaderControls {
    pub keyboard: bool,
    pub shortcuts: BTreeMap<KeyCode, ReaderAction>,
    /// While searching, other printable keys append to the query. Backspace
    /// removes the last character.
    pub search_shortcuts: BTreeMap<KeyCode, ReaderAction>,
    pub activate: Option<PointerButton>,
    pub back: Option<PointerButton>,
    pub drag: Option<PointerButton>,
    pub hover_previews: bool,
    pub wheel_pixels_per_line: f32,
    /// Set to zero to disable wheel input or negative to invert.
    pub wheel_scale: f32,
}

impl Default for ReaderControls {
    fn default() -> Self {
        use ReaderAction as A;
        Self {
            keyboard: true,
            shortcuts: BTreeMap::from([
                (KeyCode::F1, A::Toggle),
                (KeyCode::Escape, A::Dismiss),
                (KeyCode::F5, A::Reload),
                (KeyCode::Slash, A::StartSearch),
                (KeyCode::Tab, A::ToggleIndex),
                (KeyCode::KeyL, A::ToggleLore),
                (KeyCode::ArrowLeft, A::Back),
                (KeyCode::ArrowRight, A::Forward),
                (KeyCode::BracketLeft, A::Previous),
                (KeyCode::BracketRight, A::Next),
                (KeyCode::ArrowUp, A::Scroll(-44.)),
                (KeyCode::ArrowDown, A::Scroll(44.)),
                (KeyCode::PageUp, A::Page(-1)),
                (KeyCode::PageDown, A::Page(1)),
                (KeyCode::Home, A::Top),
                (KeyCode::End, A::End),
            ]),
            search_shortcuts: BTreeMap::from([
                (KeyCode::Escape, A::Dismiss),
                (KeyCode::F1, A::Toggle),
                (KeyCode::Enter, A::Confirm),
                (KeyCode::NumpadEnter, A::Confirm),
                (KeyCode::ArrowUp, A::SelectResult(-1)),
                (KeyCode::ArrowDown, A::SelectResult(1)),
            ]),
            activate: Some(PointerButton::Primary),
            back: Some(PointerButton::Secondary),
            drag: Some(PointerButton::Primary),
            hover_previews: true,
            wheel_pixels_per_line: 44.,
            wheel_scale: 1.,
        }
    }
}

/// A clickable UI element or text span. Host controls can use the same component.
#[derive(Component, Clone, Debug)]
pub struct ReaderButton(pub ReaderAction);

/// A preview shown without loading its target document.
#[derive(Component, Clone, Debug)]
pub struct ReaderTooltip(pub String);

/// Original fill for hoverable navigation buttons.
#[derive(Component)]
pub(crate) struct ButtonFill(pub Color);

/// A click follows a drag in Bevy when the pointer is still over the original
/// entity. Suppress that click so dragging a long link never follows it.
#[derive(Resource, Default)]
pub(crate) struct Dragging(HashSet<PointerId>);

pub(crate) fn keyboard(
    mut events: MessageReader<KeyboardInput>,
    pressed: Option<Res<ButtonInput<KeyCode>>>,
    controls: Res<ReaderControls>,
    reader: Res<Reader>,
    mut actions: MessageWriter<ReaderAction>,
) {
    if events.is_empty() {
        return;
    }
    if !controls.keyboard
        || pressed.is_some_and(|keys| {
            keys.any_pressed([
                KeyCode::ControlLeft,
                KeyCode::ControlRight,
                KeyCode::SuperLeft,
                KeyCode::SuperRight,
                KeyCode::AltLeft,
            ])
        })
    {
        events.clear();
        return;
    }
    let mut searching = reader.searching;
    let mut query = reader.query.clone();
    for input in events
        .read()
        .filter(|input| input.state == ButtonState::Pressed)
    {
        let map = if searching && reader.open {
            &controls.search_shortcuts
        } else {
            &controls.shortcuts
        };
        if let Some(action) = map.get(&input.key_code) {
            if !reader.open && !matches!(action, ReaderAction::Toggle) {
                continue;
            }
            if input.repeat
                && !matches!(
                    action,
                    ReaderAction::Scroll(_) | ReaderAction::Page(_) | ReaderAction::SelectResult(_)
                )
            {
                continue;
            }
            match action {
                ReaderAction::StartSearch => {
                    searching = true;
                    query.clear();
                }
                ReaderAction::Dismiss | ReaderAction::Confirm => searching = false,
                _ => {}
            }
            actions.write(action.clone());
        } else if searching && reader.open {
            if input.key_code == KeyCode::Backspace {
                query.pop();
            } else if let Some(text) = &input.text {
                query.extend(text.chars().filter(|c| !c.is_control()));
            } else {
                continue;
            }
            actions.write(ReaderAction::Search(query.clone()));
        }
    }
}

pub(crate) fn click(
    mut event: On<PointerClick>,
    reader: Res<Reader>,
    controls: Res<ReaderControls>,
    dragging: Res<Dragging>,
    buttons: Query<&ReaderButton>,
    roots: Query<(), With<ReaderRoot>>,
    mut actions: MessageWriter<ReaderAction>,
) {
    if !reader.open || dragging.0.contains(&event.pointer.id) {
        return;
    }
    if controls.activate == Some(event.button)
        && let Ok(button) = buttons.get(event.entity)
    {
        actions.write(button.0.clone());
        event.propagate(false);
    } else if controls.back == Some(event.button) && roots.contains(event.entity) {
        actions.write(ReaderAction::Back);
        event.propagate(false);
    }
}

pub(crate) fn over(
    event: On<PointerOver>,
    mut reader: ResMut<Reader>,
    controls: Res<ReaderControls>,
    theme: Res<ReaderTheme>,
    tooltips: Query<&ReaderTooltip>,
    mut fills: Query<&mut BackgroundColor, With<ButtonFill>>,
) {
    if !reader.open {
        return;
    }
    if let Ok(mut fill) = fills.get_mut(event.entity) {
        fill.0 = theme.rule;
    }
    if controls.hover_previews
        && let Ok(tip) = tooltips.get(event.entity)
    {
        reader.preview = Some((event.entity, tip.0.clone()));
        reader.dirty.preview = true;
    }
}

pub(crate) fn out(
    event: On<PointerOut>,
    mut reader: ResMut<Reader>,
    mut fills: Query<(&ButtonFill, &mut BackgroundColor)>,
) {
    if let Ok((base, mut fill)) = fills.get_mut(event.entity) {
        fill.0 = base.0;
    }
    if reader
        .preview
        .as_ref()
        .is_some_and(|(entity, _)| *entity == event.entity)
    {
        reader.hide_preview();
    }
}

pub(crate) fn scroll_limit(node: &ComputedNode) -> f32 {
    ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.)
}

fn scroll(position: &mut ScrollPosition, node: &ComputedNode, delta: f32) {
    position.y = (position.y + delta).clamp(0., scroll_limit(node));
}

pub(crate) fn wheel(
    mut event: On<PointerScroll>,
    controls: Res<ReaderControls>,
    scale: Option<Res<UiScale>>,
    mut views: Query<(&mut ScrollPosition, &ComputedNode), With<ReaderViewport>>,
) {
    let Ok((mut position, node)) = views.get_mut(event.entity) else {
        return;
    };
    if controls.wheel_scale == 0. {
        return;
    }
    let unit = match event.unit {
        MouseScrollUnit::Line => controls.wheel_pixels_per_line,
        MouseScrollUnit::Pixel => 1. / scale.map_or(1., |scale| scale.0),
    };
    scroll(&mut position, node, -event.y * unit * controls.wheel_scale);
    event.propagate(false);
}

pub(crate) fn drag(
    mut event: On<PointerDrag>,
    controls: Res<ReaderControls>,
    scale: Option<Res<UiScale>>,
    mut dragging: ResMut<Dragging>,
    mut views: Query<(&mut ScrollPosition, &ComputedNode), With<ReaderViewport>>,
) {
    if controls.drag != Some(event.button) || event.distance.length_squared() < 16. {
        return;
    }
    let Ok((mut position, node)) = views.get_mut(event.entity) else {
        return;
    };
    dragging.0.insert(event.pointer.id);
    scroll(
        &mut position,
        node,
        -event.delta.y / scale.map_or(1., |scale| scale.0),
    );
    event.propagate(false);
}

pub(crate) fn end_drag(event: On<PointerDragEnd>, mut dragging: ResMut<Dragging>) {
    dragging.0.remove(&event.pointer.id);
}

pub(crate) fn cancel_drag(event: On<PointerCancel>, mut dragging: ResMut<Dragging>) {
    dragging.0.remove(&event.pointer.id);
}

#[derive(SystemParam)]
pub(crate) struct Targets<'w, 's> {
    views: Query<
        'w,
        's,
        (
            &'static ReaderViewport,
            &'static ScrollPosition,
            &'static ComputedNode,
        ),
    >,
    folds: Query<'w, 's, (&'static FoldBody, &'static mut Node)>,
    labels: Query<'w, 's, &'static mut Text>,
    bindings: Query<'w, 's, &'static Binding>,
    media: Query<'w, 's, &'static ReaderMedia>,
    library: Res<'w, MediaLibrary>,
    links: MessageWriter<'w, LinkRequested>,
    server: Res<'w, AssetServer>,
}

pub(crate) fn apply_actions(
    mut commands: Commands,
    mut events: MessageReader<ReaderAction>,
    mut reader: ResMut<Reader>,
    catalogs: Res<Assets<CatalogAsset>>,
    mut targets: Targets,
) {
    use ReaderAction as A;
    let manifest = reader
        .catalog_handle()
        .and_then(|h| catalogs.get(h))
        .map(|catalog| &catalog.0);
    for action in events.read() {
        let article = targets
            .views
            .iter()
            .find(|(kind, ..)| **kind == ReaderViewport::Article);
        let offset = match &reader.scroll_to {
            Some(ScrollTo::Offset(offset)) => *offset,
            _ => article.map_or(0., |(_, position, _)| position.y),
        };
        match action {
            A::Open(id) => reader.navigate(Visit::new(id.clone(), None), offset, manifest),
            A::Follow(LinkTarget::Document { id, heading }) => {
                reader.navigate(Visit::new(id.clone(), heading.clone()), offset, manifest);
            }
            A::Follow(target) => {
                let asset = match target {
                    LinkTarget::Asset { path } => {
                        let Some(asset) = manifest
                            .filter(|catalog| catalog.assets.contains_key(path))
                            .and_then(|catalog| {
                                targets
                                    .library
                                    .resolve(reader.index.as_ref(), catalog, path)
                            })
                        else {
                            continue;
                        };
                        Some(asset)
                    }
                    _ => None,
                };
                targets.links.write(LinkRequested {
                    target: target.clone(),
                    asset,
                });
            }
            A::Back | A::Forward => {
                if reader.searching {
                    reader.set_search(None, manifest);
                }
                reader.history(matches!(action, A::Back), offset);
            }
            A::Previous | A::Next => {
                let delta = if matches!(action, A::Next) { 1 } else { -1 };
                if let Some(id) = manifest.and_then(|catalog| reader.neighbor(catalog, delta)) {
                    reader.navigate(Visit::new(id, None), offset, manifest);
                }
            }
            A::Toggle => {
                let open = !reader.open;
                reader.set_open(open);
            }
            A::Dismiss if reader.searching => reader.set_search(None, manifest),
            A::Dismiss => reader.set_open(false),
            A::ToggleLore => {
                reader.lore = !reader.lore;
                reader.hide_preview();
                reader.dirty.frame = true;
                reader.dirty.page = true;
            }
            A::ToggleIndex => {
                if reader.searching {
                    reader.set_search(None, manifest);
                }
                reader.show_index = !reader.show_index;
                reader.hide_preview();
                reader.dirty.frame = true;
            }
            A::ToggleGroup(group) => {
                if !reader.collapsed.remove(group) {
                    reader.collapsed.insert(group.clone());
                }
                reader.hide_preview();
                reader.dirty.index = true;
            }
            A::StartSearch => {
                reader.set_open(true);
                reader.set_search(Some(String::new()), manifest);
            }
            A::Search(query) => {
                reader.set_open(true);
                reader.set_search(Some(query.clone()), manifest);
            }
            A::SelectResult(delta) if !reader.results.is_empty() => {
                reader.hide_preview();
                reader.selected = reader
                    .selected
                    .saturating_add_signed(*delta)
                    .min(reader.results.len() - 1);
                reader.dirty.index = true;
                reader.reveal_result = true;
            }
            A::SelectResult(_) => {}
            A::Confirm => {
                if let Some(id) = reader.selected_result().map(str::to_owned) {
                    reader.navigate(Visit::new(id, None), offset, manifest);
                }
            }
            A::Scroll(_) | A::Page(_) | A::Top | A::End => {
                reader.scroll_to = Some(match action {
                    A::Scroll(pixels) => ScrollTo::Offset((offset + pixels).max(0.)),
                    A::Page(pages) => {
                        let height = article.map_or(0., |(_, _, node)| {
                            node.size().y * node.inverse_scale_factor()
                        });
                        ScrollTo::Offset((offset + height * 0.9 * *pages as f32).max(0.))
                    }
                    A::End => ScrollTo::End,
                    _ => ScrollTo::Offset(0.),
                });
            }
            A::ToggleFold(entity) => {
                if let Ok((fold, mut node)) = targets.folds.get_mut(*entity) {
                    let open = node.display == Display::None;
                    node.display = if open { Display::Flex } else { Display::None };
                    if let Ok(mut text) = targets.labels.get_mut(fold.label) {
                        text.0 = fold.caption(open);
                    }
                }
            }
            A::Activate(entity) => {
                if let Ok(binding) = targets.bindings.get(*entity) {
                    commands.trigger(BindingActivated {
                        entity: *entity,
                        binding: binding.clone(),
                    });
                } else if let Ok(media) = targets.media.get(*entity) {
                    commands.trigger(MediaActivated {
                        entity: *entity,
                        media: media.clone(),
                    });
                }
            }
            A::Reload => {
                if let Some(index) = &reader.index {
                    targets.server.reload(index.clone());
                    if let Some(path) = reader.document_handle().and_then(Handle::path) {
                        targets.server.reload(path.clone());
                    }
                }
            }
        }
    }
}
