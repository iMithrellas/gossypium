//! All domain types and rules belong to the game. The plugin sees only a
//! semantic kind, an opaque payload, and normal Bevy resources and entities.
use std::collections::VecDeque;

use bevy::{ecs::system::EntityCommands, prelude::*};
use bevy_gossypium::{Binding, BindingActivated, ReaderAppExt, ReaderSet, ReaderTooltip};

#[derive(Resource)]
struct Inventory {
    equipped: bool,
    sharpened: bool,
    steel: u32,
    swords: u32,
}

#[derive(Resource, Default)]
struct Gate {
    open: bool,
}

#[derive(Component)]
struct Recipe;

#[derive(Component)]
struct Tile(usize);

#[derive(Component)]
struct RouteLength;

pub fn install(app: &mut App) {
    app.insert_resource(Inventory {
        equipped: false,
        sharpened: false,
        steel: 6,
        swords: 1,
    })
    .init_resource::<Gate>()
    .register_inline("item", |_, element| {
        element.insert((
            TextColor(Color::srgb(1., 0.79, 0.46)),
            Underline,
            ReaderTooltip("Equip or stow this sword".into()),
        ));
    })
    .provide_text::<Inventory>("item", |inventory, binding| match binding.value.as_str() {
        "steel_sword" if inventory.equipped => "Steel Sword (equipped)".into(),
        "steel_sword" => "Steel Sword".into(),
        _ => binding.value.clone(),
    })
    .register_inline("stat", |_, element| {
        element.insert((
            TextColor(Color::srgb(0.65, 0.9, 0.76)),
            Underline,
            ReaderTooltip("Preview the damage bonus from sharpening".into()),
        ));
    })
    .provide_text::<Inventory>("stat", |inventory, binding| {
        if binding.value != "steel_sword.damage" {
            return binding.value.clone();
        }
        let damage = 18 + 4 * u32::from(inventory.equipped) + 3 * u32::from(inventory.sharpened);
        damage.to_string()
    })
    .register_block("recipe", recipe)
    .register_block("scene", scene)
    .add_observer(activate)
    .add_systems(
        Update,
        (update_recipes, update_scene).in_set(ReaderSet::Bind),
    );
}

fn panel(element: &mut EntityCommands, hint: &str) {
    element.insert((
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.,
            padding: UiRect::all(px(14)),
            row_gap: px(10),
            ..default()
        },
        BackgroundColor(Color::srgb(0.13, 0.19, 0.21)),
        ReaderTooltip(hint.into()),
    ));
}

fn recipe(binding: &Binding, element: &mut EntityCommands) {
    if binding.value != "steel_sword" {
        element.with_child(Text::new("No recipe for this item"));
        return;
    }
    panel(element, "Spend two steel ingots to craft a sword");
    element.with_child((Recipe, Text::default()));
}

fn update_recipes(inventory: Res<Inventory>, mut labels: Query<&mut Text, With<Recipe>>) {
    for mut text in &mut labels {
        if inventory.is_changed() || text.is_added() {
            let action = if inventory.steel >= 2 {
                "Craft one"
            } else {
                "Out of steel"
            };
            let swords = if inventory.swords == 1 {
                "sword"
            } else {
                "swords"
            };
            let label = format!(
                "Steel Sword   /   2 steel ingots\nIn pack: {} ingots, {} {swords}     [{action}]",
                inventory.steel, inventory.swords,
            );
            if text.0 != label {
                text.0 = label;
            }
        }
    }
}

fn activate(event: On<BindingActivated>, mut inventory: ResMut<Inventory>, mut gate: ResMut<Gate>) {
    match (event.binding.name.as_str(), event.binding.value.as_str()) {
        ("item", "steel_sword") => inventory.equipped = !inventory.equipped,
        ("stat", "steel_sword.damage") => inventory.sharpened = !inventory.sharpened,
        ("recipe", "steel_sword") if inventory.steel >= 2 => {
            inventory.steel -= 2;
            inventory.swords += 1;
        }
        ("scene", "pathfinding_demo") => gate.open = !gate.open,
        _ => {}
    }
}

const WIDTH: usize = 9;
const HEIGHT: usize = 5;
const SIZE: usize = WIDTH * HEIGHT;
const START: usize = 2 * WIDTH;
const GOAL: usize = START + WIDTH - 1;
const DOOR: usize = START + WIDTH / 2;

fn scene(binding: &Binding, element: &mut EntityCommands) {
    if binding.value != "pathfinding_demo" {
        element.with_child(Text::new("Unknown scene"));
        return;
    }
    panel(
        element,
        "Open or close the gate to recompute the shortest path",
    );
    element.with_children(|panel| {
        panel.spawn((RouteLength, Text::default()));
        panel
            .spawn(Node {
                display: Display::Grid,
                width: px(230),
                max_width: percent(100),
                grid_template_columns: RepeatedGridTrack::flex(WIDTH as u16, 1.),
                column_gap: px(2),
                row_gap: px(2),
                ..default()
            })
            .with_children(|grid| {
                for index in 0..SIZE {
                    grid.spawn((
                        Tile(index),
                        Node {
                            height: px(22),
                            ..default()
                        },
                        BackgroundColor::default(),
                    ));
                }
            });
    });
}

fn blocked(cell: usize, open: bool) -> bool {
    cell % WIDTH == WIDTH / 2 && cell >= WIDTH && !(open && cell == DOOR)
}

/// Breadth-first search through the grid, with an optional shortcut.
fn route(open: bool) -> [bool; SIZE] {
    let mut previous = [None; SIZE];
    previous[START] = Some(START);
    let mut queue = VecDeque::from([START]);
    while let Some(cell) = queue.pop_front() {
        if cell == GOAL {
            break;
        }
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let x = cell % WIDTH;
            let y = cell / WIDTH;
            let Some(nx) = x.checked_add_signed(dx).filter(|x| *x < WIDTH) else {
                continue;
            };
            let Some(ny) = y.checked_add_signed(dy).filter(|y| *y < HEIGHT) else {
                continue;
            };
            let next = ny * WIDTH + nx;
            if !blocked(next, open) && previous[next].is_none() {
                previous[next] = Some(cell);
                queue.push_back(next);
            }
        }
    }
    let mut path = [false; SIZE];
    let mut current = GOAL;
    while let Some(parent) = previous[current] {
        path[current] = true;
        if parent == current {
            break;
        }
        current = parent;
    }
    path
}

fn update_scene(
    gate: Res<Gate>,
    mut tiles: Query<(&Tile, &mut BackgroundColor)>,
    mut labels: Query<&mut Text, With<RouteLength>>,
) {
    if !gate.is_changed() && !labels.iter().any(|label| label.is_empty()) {
        return;
    }
    let path = route(gate.open);
    let steps = path
        .iter()
        .filter(|on_path| **on_path)
        .count()
        .saturating_sub(1);
    let action = if gate.open { "Close gate" } else { "Open gate" };
    for mut text in &mut labels {
        text.0 = format!("Shortest route   /   {steps} steps     [{action}]");
    }
    for (tile, mut color) in &mut tiles {
        let cell = tile.0;
        color.0 = if cell == START || cell == GOAL {
            Color::srgb(0.98, 0.73, 0.4)
        } else if path[cell] {
            Color::srgb(0.4, 0.82, 0.7)
        } else if blocked(cell, gate.open) {
            Color::srgb(0.07, 0.09, 0.10)
        } else {
            Color::srgb(0.23, 0.32, 0.35)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_the_gate_shortens_the_route() {
        let steps = |open| route(open).into_iter().filter(|cell| *cell).count() - 1;
        assert_eq!((steps(false), steps(true)), (12, 8));
        assert!(route(true)[DOOR]);
        assert!(!route(false)[DOOR]);
    }
}
