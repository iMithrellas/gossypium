//! Run from the workspace with `cargo run -p bevy_gossypium --example standalone
//! --features windowed`. Pass `-- --smoke` for a headless integration check.
#[path = "standalone/game.rs"]
mod game;

use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, Instant},
};

use bevy::prelude::*;
use bevy_gossypium::{
    Binding, CatalogAsset, DocumentAsset, GossypiumPlugin, LinkRequested, MediaActivated, Reader,
    ReaderAction, ReaderTheme, RenderedDocument,
};

fn main() -> AppExit {
    match run() {
        Ok(exit) => exit,
        Err(message) => {
            eprintln!("{message}");
            AppExit::error()
        }
    }
}

fn run() -> Result<AppExit, String> {
    let mut smoke = false;
    let mut markdown = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--smoke" => smoke = true,
            "--markdown" => markdown = true,
            _ => {
                return Err(format!(
                    "Unknown option {argument}. Use --smoke and/or --markdown."
                ));
            }
        }
    }
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/game");
    let bundle = game.join("dist/game");
    let plugin = if markdown {
        #[cfg(not(feature = "markdown"))]
        return Err("Enable --features markdown to read a source vault.".into());
        #[cfg(feature = "markdown")]
        GossypiumPlugin::from_markdown(
            game.join("content"),
            // Match the release policy in examples/game/gossypium.toml.
            gossypium::Profile {
                levels: vec!["public".into(), "game".into()],
                export_metadata: vec!["type".into(), "tags".into(), "equipment".into()],
                ..default()
            },
        )
    } else {
        if !bundle.join(gossypium::MANIFEST_PATH).is_file() {
            return Err(format!(
                "Build the game bundle at {} first, or enable markdown and pass --markdown.",
                bundle.display()
            ));
        }
        GossypiumPlugin::default()
    };
    let assets = AssetPlugin {
        file_path: bundle.to_string_lossy().into_owned(),
        watch_for_changes_override: Some(!smoke && !markdown),
        ..default()
    };
    let mut app = App::new();
    if smoke {
        app.add_plugins((MinimalPlugins, assets));
    } else {
        #[cfg(not(feature = "windowed"))]
        return Err("Use --features windowed for a window, or pass --smoke.".into());
        #[cfg(feature = "windowed")]
        {
            app.add_plugins(DefaultPlugins.set(assets).set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Gossypium  /  Field handbook".into(),
                    resolution: (1180, 800).into(),
                    ..default()
                }),
                ..default()
            }))
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Camera2d);
            })
            .add_systems(
                Last,
                |reader: Res<Reader>, mut exits: MessageWriter<AppExit>| {
                    if !reader.is_open() {
                        exits.write(AppExit::Success);
                    }
                },
            );
        }
    }
    app.insert_resource(ReaderTheme {
        body_font: FontSource::list([
            FontSource::families("Inter, 'Noto Sans', 'Segoe UI', sans-serif"),
            FontSource::default(),
        ]),
        heading_font: FontSource::list([
            FontSource::families("Georgia, 'Noto Serif', serif"),
            FontSource::default(),
        ]),
        control_font: FontSource::list([
            FontSource::families("Inter, 'Noto Sans', 'Segoe UI', sans-serif"),
            FontSource::default(),
        ]),
        article_width: 820.,
        body_size: 19.,
        accent: Color::srgb(0.97, 0.72, 0.39),
        ..default()
    })
    .add_plugins(plugin.start_at("handbook").lore(true))
    .add_observer(|event: On<MediaActivated>| {
        println!(
            "Media selected: {:?} {}",
            event.media.kind,
            event.media.source.path()
        );
    })
    .add_systems(Update, |mut links: MessageReader<LinkRequested>| {
        for link in links.read() {
            println!("Host link request: {:?}", link.target);
        }
    });
    game::install(&mut app);
    #[cfg(feature = "audio")]
    if !smoke {
        app.add_plugins(bevy_gossypium::ReaderAudioPlugin);
    }
    if smoke {
        app.finish();
        app.cleanup();
        check_reader(&mut app)?;
        println!("Headless reader smoke passed.");
        Ok(AppExit::Success)
    } else {
        Ok(app.run())
    }
}

fn wait_for(app: &mut App, id: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        app.update();
        let reader = app.world().resource::<Reader>();
        if let Some(error) = reader.error() {
            return Err(error.to_owned());
        }
        if reader.document_ready() && reader.current() == Some(id) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "Timed out waiting for {id}, current document is {:?}",
                reader.current()
            ));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn binding_label(world: &World, entity: Entity) -> Option<&str> {
    if let Some(span) = world.get::<TextSpan>(entity) {
        return Some(&span.0);
    }
    // Both block renderers expose a live status line as their first child.
    let child = *world.get::<Children>(entity)?.first()?;
    Some(&world.get::<Text>(child)?.0)
}

fn check_reader(app: &mut App) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for id in ["handbook", "steel-sword"] {
        if id == "steel-sword" {
            app.world_mut().write_message(ReaderAction::Open(id.into()));
        }
        wait_for(app, id)?;
        let world = app.world_mut();
        let reader = world.resource::<Reader>();
        let index = reader
            .catalog_handle()
            .and_then(|handle| world.resource::<Assets<CatalogAsset>>().get(handle))
            .ok_or("Missing game catalog")?;
        if index.0.documents.contains_key("balance-notes")
            || !index.0.search("alternate damage curve").is_empty()
        {
            return Err("Testing-only material reached the game reader".into());
        }
        if id == "steel-sword" {
            let slot = reader
                .document_handle()
                .and_then(|handle| world.resource::<Assets<DocumentAsset>>().get(handle))
                .and_then(|doc| doc.0.metadata.get("equipment"))
                .and_then(|equipment| equipment.get("slot"))
                .and_then(|slot| slot.as_str());
            if slot != Some("main_hand") {
                return Err("Game profile did not export the sword's equipment slot".into());
            }
        }
        let root = world
            .query_filtered::<Entity, With<RenderedDocument>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        let bindings: Vec<_> = world
            .query::<(Entity, &Binding)>()
            .iter(world)
            .map(|(entity, binding)| (entity, binding.name.clone()))
            .collect();
        for (entity, name) in bindings {
            if !matches!(name.as_str(), "item" | "stat" | "recipe" | "scene")
                || !seen.insert(name.clone())
            {
                continue;
            }
            let before = binding_label(app.world(), entity)
                .ok_or_else(|| format!("{name} has no live label"))?
                .to_owned();
            app.world_mut()
                .write_message(ReaderAction::Activate(entity));
            app.update();
            if app.world().get::<RenderedDocument>(root).is_none() {
                return Err(format!("{name} activation replaced the document"));
            }
            if binding_label(app.world(), entity).is_none_or(|after| after == before) {
                return Err(format!(
                    "{name} activation failed to update its label in place"
                ));
            }
        }
    }
    for kind in ["item", "stat", "recipe", "scene"] {
        if !seen.contains(kind) {
            return Err(format!("Example vault lacks a {kind} binding"));
        }
    }
    app.world_mut().write_message(ReaderAction::Back);
    wait_for(app, "handbook")
}
