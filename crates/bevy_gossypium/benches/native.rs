//! Measure native UI entity construction and replacement, without asset
//! loading, font layout, windowing or graphics-driver timing in the loop.

use std::{
    fs,
    time::{Duration, Instant},
};

use bevy::prelude::*;
use bevy_gossypium::{GossypiumPlugin, Reader, ReaderAction, RenderedDocument};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};

#[path = "../../../fixtures/large_document.rs"]
mod fixture;

fn article(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<RenderedDocument>>()
        .single(world)
        .unwrap()
}

fn redraw(app: &mut App) {
    // Switching lore mode recreates the article while reusing the loaded body.
    app.world_mut().write_message(ReaderAction::ToggleLore);
    app.update();
}

fn benchmark(c: &mut Criterion) {
    let (book, bytes) = fixture::large_document();
    let root = tempfile::tempdir().unwrap();
    for (name, data) in book.files().unwrap() {
        let path = root.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: root.path().to_string_lossy().into_owned(),
            watch_for_changes_override: Some(false),
            ..default()
        },
        GossypiumPlugin::default(),
    ));
    app.finish();
    app.cleanup();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        app.update();
        let reader = app.world().resource::<Reader>();
        assert_eq!(reader.error(), None);
        if reader.document_ready() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out loading benchmark document"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let first = article(&mut app);
    redraw(&mut app);
    assert_ne!(first, article(&mut app));
    let world = app.world_mut();
    assert!(world.query::<&TextSpan>().iter(world).count() >= 4096);

    let mut group = c.benchmark_group("bevy_ui");
    group.throughput(Throughput::Bytes(bytes));
    group.sample_size(20);
    group.bench_function("4096_paragraphs", |b| b.iter(|| redraw(&mut app)));
    group.finish();
}

criterion_group!(benches, benchmark);
criterion_main!(benches);
