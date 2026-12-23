//! Exercise the real Bevy asset server, message schedules, hierarchy, observers,
//! and native UI components without requiring a graphics device or a window.
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use bevy::{
    camera::NormalizedRenderTarget,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    picking::{
        backend::HitData,
        pointer::{Location, PointerId},
    },
    prelude::*,
};
use bevy_gossypium::{
    Anchor, Binding, BindingActivated, CatalogAsset, DocumentAsset, GossypiumPlugin, Group,
    LinkRequested, MediaActivated, MediaSource, Reader, ReaderAction as A, ReaderAppExt,
    ReaderButton, ReaderControls, ReaderMedia, ReaderSet, ReaderTheme, ReaderViewport,
    RenderedDocument,
};
use gossypium::{
    Alignment, BUNDLE_VERSION, Bundle as Book, Document, DocumentInfo, Heading, LinkTarget,
    MANIFEST_PATH, MediaKind, Node as S, Relation, RelationKind, Section, document_path,
};
use tempfile::TempDir;

fn text(value: &str) -> S {
    S::Text { text: value.into() }
}

fn custom(name: &str) -> S {
    S::Custom {
        name: name.into(),
        value: "heat".into(),
        fallback: None,
    }
}

fn media(source: &str, media: MediaKind) -> S {
    S::Media {
        source: source.into(),
        media,
        alt: "Illustration".into(),
        title: "Work in progress".into(),
        width: Some(32),
        height: None,
    }
}

fn sample() -> Book {
    let mut book = Book::default();
    let a = vec![
        S::Heading {
            level: 1,
            id: "alpha".into(),
            children: vec![text("Alpha")],
        },
        S::Paragraph {
            children: vec![
                text("Visit "),
                S::Link {
                    target: LinkTarget::Document {
                        id: "beta".into(),
                        heading: Some("tools".into()),
                    },
                    title: String::new(),
                    lore: true,
                    children: vec![text("the forge")],
                },
                text(". Heat: "),
                custom("meter"),
            ],
        },
        S::Paragraph {
            children: vec![text("Before"), custom("widget"), text("After")],
        },
        S::Callout {
            label: "tip".into(),
            title: "Details".into(),
            fold: Some(false),
            children: vec![S::Heading {
                level: 2,
                id: "inside".into(),
                children: vec![text("Inside")],
            }],
        },
        S::Table {
            alignments: vec![Alignment::Right],
            children: vec![
                S::TableHead {
                    children: vec![S::TableCell {
                        children: vec![text("Quantity")],
                    }],
                },
                S::TableRow {
                    children: vec![S::TableCell {
                        children: vec![text("42")],
                    }],
                },
            ],
        },
    ];
    let b = vec![
        S::Heading {
            level: 2,
            id: "tools".into(),
            children: vec![text("Tools")],
        },
        S::Paragraph {
            children: vec![media("assets/pixel.png", MediaKind::Image)],
        },
        S::Paragraph {
            children: vec![text("Inline "), media("assets/pixel.png", MediaKind::Image)],
        },
        media("assets/bell.ogg", MediaKind::Audio),
        media("https://example.invalid/film.mp4", MediaKind::Video),
    ];
    for (id, title, nodes) in [("alpha", "Alpha", a), ("beta", "Beta", b)] {
        book.manifest.order.push(id.into());
        book.manifest.documents.insert(
            id.into(),
            DocumentInfo {
                id: id.into(),
                title: title.into(),
                slug: id.into(),
                section: Section::Wiki,
                groups: vec!["Manual".into(), "Workshop".into()],
                order: 0,
                preview: format!("{title} preview"),
                headings: if id == "beta" {
                    vec![Heading {
                        level: 2,
                        id: "tools".into(),
                        title: "Tools".into(),
                    }]
                } else {
                    vec![]
                },
                assets: if id == "beta" {
                    vec!["assets/pixel.png".into(), "assets/bell.ogg".into()]
                } else {
                    vec![]
                },
            },
        );
        book.manifest.search.insert(id, title, "forge");
        book.documents.insert(
            id.into(),
            Document {
                version: BUNDLE_VERSION,
                id: id.into(),
                nodes,
                metadata: default(),
            },
        );
    }
    book.manifest.links.insert(
        "alpha".into(),
        vec![Relation {
            target: "beta".into(),
            kind: RelationKind::Link,
        }],
    );
    book.manifest
        .assets
        .insert("assets/pixel.png".into(), MediaKind::Image);
    book.manifest
        .assets
        .insert("assets/bell.ogg".into(), MediaKind::Audio);
    book
}

fn write(root: &Path, files: gossypium::Files) {
    for (path, data) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
}

fn headless(root: &Path, plugin: GossypiumPlugin) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: root.to_string_lossy().into_owned(),
            watch_for_changes_override: Some(false),
            ..default()
        },
        plugin,
    ));
    app.finish();
    app.cleanup();
    app
}

fn setup(open: bool) -> (TempDir, App) {
    // A one-pixel PNG. Audio deliberately has no file, as only the host may load it.
    let mut files = sample().files().unwrap();
    files.insert(
        "assets/pixel.png".into(),
        vec![
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 4, 0, 0, 0, 181, 28, 12, 2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 248, 15,
            0, 1, 5, 1, 1, 39, 24, 227, 102, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ],
    );
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("manual"), files);
    let plugin = GossypiumPlugin::new("manual/index.gossypium").initially_open(open);
    let app = headless(root.path(), plugin);
    (root, app)
}

fn reader(app: &App) -> &Reader {
    app.world().resource::<Reader>()
}

fn until(app: &mut App, mut ready: impl FnMut(&mut App) -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        app.update();
        if ready(app) {
            break;
        }
        assert!(
            Instant::now() < limit,
            "reader timeout, current={:?}, error={:?}",
            reader(app).current(),
            reader(app).error()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn loaded(app: &mut App, id: &str) {
    until(app, |app| {
        reader(app).document_ready() && reader(app).current() == Some(id)
    });
    assert_eq!(reader(app).error(), None);
}

fn action(app: &mut App, action: A) {
    app.world_mut().write_message(action);
    app.update();
}

fn article(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query_filtered::<Entity, With<RenderedDocument>>()
        .single(world)
        .unwrap()
}

fn pointer() -> Pointer {
    Pointer::new(
        PointerId::Mouse,
        Location {
            target: NormalizedRenderTarget::None {
                width: 800,
                height: 600,
            },
            position: Vec2::ZERO,
        },
    )
}

fn hit() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0., None, None)
}

fn click(app: &mut App, entity: Entity, button: PointerButton) {
    app.world_mut().trigger(PointerClick {
        entity,
        button,
        pointer: pointer(),
        hit: hit(),
        count: 1,
        duration: Duration::ZERO,
    });
    app.update();
}

fn key(app: &mut App, key_code: KeyCode, text: &str) {
    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(text.into()),
        text: Some(text.into()),
        state: ButtonState::Pressed,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

#[derive(Resource)]
struct Heat(u32);

#[derive(Component)]
struct Gauge;

#[test]
fn loading_is_lazy_and_live_bindings_update_in_place() {
    let (_root, mut app) = setup(false);
    app.insert_resource(Heat(11))
        .register_inline("meter", |_, element| {
            element.insert(Gauge);
        })
        .provide_text::<Heat>("meter", |data, binding| {
            format!("{}={}", binding.value, data.0)
        })
        .register_block("widget", |_, element| {
            element.with_child(Text::new("Host UI"));
        })
        .add_observer(|event: On<BindingActivated>, mut heat: ResMut<Heat>| {
            if event.binding.name == "meter" {
                heat.0 += 1;
            }
        });
    until(&mut app, |app| reader(app).catalog_ready());
    assert_eq!(reader(&app).current(), Some("alpha"));
    assert!(reader(&app).document_handle().is_none());
    assert!(app.world().resource::<Assets<DocumentAsset>>().is_empty());
    action(&mut app, A::Open("../../outside".into()));
    assert!(!reader(&app).is_open());
    action(&mut app, A::Toggle);
    loaded(&mut app, "alpha");
    let server = app.world().resource::<AssetServer>();
    assert!(
        server
            .get_handle::<DocumentAsset>("manual/documents/beta.gdoc")
            .is_none()
    );
    assert!(
        server
            .get_handle::<Image>("manual/assets/pixel.png")
            .is_none()
    );

    let root = article(&mut app);
    let world = app.world_mut();
    let meter = world
        .query_filtered::<Entity, With<Gauge>>()
        .single(world)
        .unwrap();
    assert_eq!(world.get::<TextSpan>(meter).unwrap().0, "heat=11");
    let (widget, children) = world
        .query::<(&Binding, &Children)>()
        .iter(world)
        .find(|(binding, _)| binding.name == "widget")
        .unwrap();
    assert_eq!(widget.value, "heat");
    assert_eq!(world.get::<Text>(children[0]).unwrap().0, "Host UI");

    click(&mut app, meter, PointerButton::Primary);
    assert_eq!(app.world().get::<TextSpan>(meter).unwrap().0, "heat=12");
    app.world_mut().resource_mut::<Heat>().0 = 91;
    app.update();
    assert_eq!(app.world().get::<TextSpan>(meter).unwrap().0, "heat=91");
    action(&mut app, A::Search("for".into()));
    assert_eq!(reader(&app).results(), ["alpha", "beta"]);
    action(&mut app, A::Dismiss);
    assert_eq!(article(&mut app), root);
    action(&mut app, A::Next);
    loaded(&mut app, "beta");
    assert!(app.world().get::<Gauge>(meter).is_none());
    action(&mut app, A::Back);
    loaded(&mut app, "alpha");
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<&TextSpan, With<Gauge>>()
            .single(world)
            .unwrap()
            .0,
        "heat=91"
    );
}

fn lore_span(app: &mut App) -> Option<Entity> {
    let world = app.world_mut();
    world
        .query_filtered::<(Entity, &TextSpan), With<ReaderButton>>()
        .iter(world)
        .find_map(|(entity, text)| (text.0 == "the forge").then_some(entity))
}

#[test]
fn lore_previews_pointer_controls_and_history_share_the_same_state() {
    let (_root, mut app) = setup(true);
    loaded(&mut app, "alpha");
    assert!(lore_span(&mut app).is_none());
    action(&mut app, A::ToggleLore);
    let link = lore_span(&mut app).unwrap();
    let root = article(&mut app);
    app.world_mut().trigger(PointerOver {
        entity: link,
        pointer: pointer(),
        hit: hit(),
    });
    app.update();
    assert!(reader(&app).preview().unwrap().contains("Beta preview"));
    assert_eq!(article(&mut app), root);
    assert!(
        app.world()
            .resource::<AssetServer>()
            .get_handle::<DocumentAsset>("manual/documents/beta.gdoc")
            .is_none()
    );
    app.world_mut().trigger(PointerOut {
        entity: link,
        pointer: pointer(),
        hit: hit(),
    });
    assert!(reader(&app).preview().is_none());

    app.world_mut().resource_mut::<ReaderControls>().activate = Some(PointerButton::Middle);
    click(&mut app, link, PointerButton::Primary);
    assert_eq!(reader(&app).current(), Some("alpha"));
    click(&mut app, link, PointerButton::Middle);
    loaded(&mut app, "beta");
    assert_eq!(reader(&app).heading(), Some("tools"));
    assert!(reader(&app).can_go_back());
    action(&mut app, A::Back);
    loaded(&mut app, "alpha");
    assert!(reader(&app).can_go_forward());
    action(&mut app, A::Forward);
    loaded(&mut app, "beta");
    action(&mut app, A::Previous);
    loaded(&mut app, "alpha");
    assert!(!reader(&app).can_go_forward());
}

#[test]
fn keyboard_search_selects_ranked_results_and_honors_an_overridden_shortcut() {
    let (_root, mut app) = setup(true);
    loaded(&mut app, "alpha");
    {
        let mut keys = app.world_mut().resource_mut::<ReaderControls>();
        keys.shortcuts.remove(&KeyCode::Slash);
        keys.shortcuts.insert(KeyCode::F3, A::StartSearch);
    }
    key(&mut app, KeyCode::Slash, "/");
    app.update();
    assert!(!reader(&app).is_searching());
    key(&mut app, KeyCode::F3, "");
    key(&mut app, KeyCode::KeyF, "f");
    key(&mut app, KeyCode::KeyO, "o");
    key(&mut app, KeyCode::KeyR, "r");
    key(&mut app, KeyCode::KeyL, "l");
    key(&mut app, KeyCode::Backspace, "");
    app.update();
    assert!(!reader(&app).lore_enabled());
    assert_eq!(reader(&app).query(), "for");
    assert_eq!(reader(&app).selected_result(), Some("alpha"));
    key(&mut app, KeyCode::ArrowDown, "");
    key(&mut app, KeyCode::Enter, "");
    loaded(&mut app, "beta");
    assert!(!reader(&app).is_searching());
    let group = Group {
        section: Section::Wiki,
        path: vec!["Manual".into()],
    };
    // Hosts can also enter a query directly, independently of the shortcut.
    action(&mut app, A::Search("alp".into()));
    assert_eq!(reader(&app).selected_result(), Some("alpha"));
    let world = app.world_mut();
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.contains("1 result "))
    );
    action(&mut app, A::Dismiss);
    assert_eq!(reader(&app).current(), Some("beta"));
    action(&mut app, A::ToggleGroup(group.clone()));
    assert!(reader(&app).is_collapsed(&group));
    let world = app.world_mut();
    assert!(
        !world
            .query::<&ReaderButton>()
            .iter(world)
            .any(|button| button.0 == A::Open("beta".into()))
    );
    action(&mut app, A::ToggleGroup(group.clone()));
    assert!(!reader(&app).is_collapsed(&group));
    action(&mut app, A::Dismiss);
    key(&mut app, KeyCode::ArrowLeft, "");
    app.update();
    assert!(!reader(&app).is_open());
    assert_eq!(reader(&app).current(), Some("beta"));
    key(&mut app, KeyCode::F1, "");
    app.update();
    assert!(reader(&app).is_open());
}

#[test]
fn folded_anchors_native_tables_theme_and_scaled_scroll() {
    let (_root, mut app) = setup(true);
    loaded(&mut app, "alpha");
    let world = app.world_mut();
    let fold = world
        .query::<&ReaderButton>()
        .iter(world)
        .find_map(|button| match button.0 {
            A::ToggleFold(entity) => Some(entity),
            _ => None,
        })
        .unwrap();
    assert_eq!(world.get::<Node>(fold).unwrap().display, Display::None);
    let anchor = world
        .query::<(Entity, &Anchor)>()
        .iter(world)
        .find_map(|(entity, anchor)| (anchor.id == "inside").then_some(entity))
        .unwrap();
    let span_parent = world
        .query::<(&TextSpan, &ChildOf)>()
        .iter(world)
        .find_map(|(span, parent)| (span.0 == "42").then_some(parent.parent()))
        .unwrap();
    assert_eq!(
        world.get::<TextLayout>(span_parent).unwrap().justify,
        Justify::Right
    );

    // Supply resolved layout coordinates without installing a render backend.
    let view = world
        .query::<(Entity, &ReaderViewport)>()
        .iter(world)
        .find_map(|(entity, kind)| (*kind == ReaderViewport::Article).then_some(entity))
        .unwrap();
    world.entity_mut(view).insert((
        ComputedNode {
            size: Vec2::splat(200.),
            content_size: Vec2::new(200., 1000.),
            inverse_scale_factor: 0.5,
            ..default()
        },
        UiGlobalTransform::from_xy(100., 100.),
    ));
    world.entity_mut(anchor).insert((
        ComputedNode {
            size: Vec2::splat(40.),
            ..default()
        },
        UiGlobalTransform::from_xy(100., 420.),
    ));
    action(
        &mut app,
        A::Follow(LinkTarget::Document {
            id: "alpha".into(),
            heading: Some("inside".into()),
        }),
    );
    assert_eq!(
        app.world().get::<Node>(fold).unwrap().display,
        Display::Flex
    );
    let scroll = |app: &App| app.world().get::<ScrollPosition>(view).unwrap().y;
    assert_eq!(scroll(&app), 188.);
    action(&mut app, A::Scroll(14.));
    assert_eq!(scroll(&app), 202.);
    action(&mut app, A::Page(1));
    assert_eq!(scroll(&app), 292.);
    action(&mut app, A::End);
    assert_eq!(scroll(&app), 400.);
    action(&mut app, A::Top);
    assert_eq!(scroll(&app), 0.);
    action(&mut app, A::ToggleFold(fold));
    assert_eq!(
        app.world().get::<Node>(fold).unwrap().display,
        Display::None
    );

    app.world_mut().resource_mut::<ReaderTheme>().body_size = 27.;
    app.update();
    let world = app.world_mut();
    let (_, font) = world
        .query::<(&TextSpan, &TextFont)>()
        .iter(world)
        .find(|(span, _)| span.0 == "Visit ")
        .unwrap();
    assert_eq!(font.font_size, FontSize::Px(27.));
}

#[derive(Resource, Default)]
struct Requests {
    links: Vec<LinkRequested>,
    media: Vec<ReaderMedia>,
}

#[test]
fn local_images_are_loaded_and_multimedia_and_links_are_delegated_to_hosts() {
    let (_root, mut app) = setup(true);
    app.init_resource::<Requests>()
        .add_observer(
            |event: On<MediaActivated>, mut requests: ResMut<Requests>| {
                requests.media.push(event.media.clone());
            },
        )
        .add_systems(
            Update,
            (|mut links: MessageReader<LinkRequested>, mut requests: ResMut<Requests>| {
                requests.links.extend(links.read().cloned());
            })
            .after(ReaderSet::Navigate),
        );
    loaded(&mut app, "alpha");
    action(&mut app, A::Open("beta".into()));
    loaded(&mut app, "beta");
    let world = app.world_mut();
    let block = world
        .query_filtered::<&ImageNode, With<ReaderMedia>>()
        .single(world)
        .unwrap()
        .image
        .clone();
    let inline = world
        .query_filtered::<&InlineImage, With<ReaderMedia>>()
        .single(world)
        .unwrap();
    assert_eq!(inline.width, Some(32.));
    assert_eq!(inline.image, block);
    assert_eq!(
        block.path().unwrap().path(),
        Path::new("manual/assets/pixel.png")
    );
    until(&mut app, |app| {
        app.world()
            .resource::<Assets<Image>>()
            .get(&block)
            .is_some()
    });
    assert_eq!(
        app.world()
            .resource::<Assets<Image>>()
            .get(&block)
            .unwrap()
            .size(),
        UVec2::ONE
    );

    let world = app.world_mut();
    let mut media = world.query::<(Entity, &ReaderMedia)>();
    let audio = media
        .iter(world)
        .find(|(_, media)| media.kind == MediaKind::Audio)
        .unwrap()
        .0;
    let video = media
        .iter(world)
        .find(|(_, media)| media.kind == MediaKind::Video)
        .unwrap()
        .0;
    assert!(
        world
            .resource::<AssetServer>()
            .get_path_id("manual/assets/bell.ogg")
            .is_none()
    );
    click(&mut app, audio, PointerButton::Primary);
    action(&mut app, A::Activate(video));
    action(
        &mut app,
        A::Follow(LinkTarget::External {
            url: "https://example.invalid".into(),
        }),
    );
    action(
        &mut app,
        A::Follow(LinkTarget::Asset {
            path: "assets/bell.ogg".into(),
        }),
    );
    action(
        &mut app,
        A::Follow(LinkTarget::Asset {
            path: "assets/absent.ogg".into(),
        }),
    );
    let requests = app.world().resource::<Requests>();
    assert_eq!(requests.media.len(), 2);
    assert_eq!(requests.media[0].source.path(), "manual/assets/bell.ogg");
    assert!(matches!(requests.media[1].source, MediaSource::Remote(_)));
    assert_eq!(requests.links.len(), 2);
    assert!(requests.links[0].asset.is_none());
    assert_eq!(
        requests.links[1].asset.as_ref().unwrap().path(),
        "manual/assets/bell.ogg"
    );
}

fn contains_span(app: &mut App, fragment: &str) -> bool {
    let world = app.world_mut();
    world
        .query::<&TextSpan>()
        .iter(world)
        .any(|value| value.contains(fragment))
}

#[test]
fn replacing_a_body_reloads_it_and_catalog_changes_prune_history() {
    let (root, mut app) = setup(true);
    loaded(&mut app, "alpha");
    let mut book = sample();
    book.documents.get_mut("alpha").unwrap().nodes = vec![text("Revised introduction")];
    let path = document_path("alpha");
    fs::write(
        root.path().join("manual").join(&path),
        &book.files().unwrap()[&path],
    )
    .unwrap();
    action(&mut app, A::Reload);
    until(&mut app, |app| contains_span(app, "Revised introduction"));
    assert_eq!(reader(&app).current(), Some("alpha"));
    action(&mut app, A::Next);
    loaded(&mut app, "beta");
    assert!(reader(&app).can_go_back());

    let id = reader(&app).catalog_handle().unwrap().id();
    book.manifest.order.remove(0);
    book.manifest.documents.remove("alpha");
    book.manifest.links.clear();
    book.manifest.search = default();
    app.world_mut()
        .resource_mut::<Assets<CatalogAsset>>()
        .insert(id, CatalogAsset(book.manifest))
        .unwrap();
    until(&mut app, |app| !reader(app).can_go_back());
    assert_eq!(reader(&app).current(), Some("beta"));
    app.world_mut()
        .resource_mut::<Assets<CatalogAsset>>()
        .remove(id);
    until(&mut app, |app| !reader(app).catalog_ready());
    assert!(reader(&app).error().is_some());
    assert!(reader(&app).document_handle().is_none());
    let world = app.world_mut();
    assert!(
        world
            .query::<&RenderedDocument>()
            .iter(world)
            .next()
            .is_none()
    );
}

#[test]
fn loader_rejects_an_unsupported_catalog_version_and_a_misnamed_document() {
    let (root, mut app) = setup(true);
    let manual = root.path().join("manual");
    let index = manual.join(MANIFEST_PATH);
    fs::write(&index, br#"{"version":999}"#).unwrap();
    until(&mut app, |app| reader(app).error().is_some());
    assert!(!reader(&app).catalog_ready());
    assert!(reader(&app).document_handle().is_none());

    let files = sample().files().unwrap();
    fs::write(&index, &files[MANIFEST_PATH]).unwrap();
    fs::write(
        manual.join(document_path("alpha")),
        &files[&document_path("beta")],
    )
    .unwrap();
    action(&mut app, A::Reload);
    until(&mut app, |app| {
        reader(app).catalog_ready() && reader(app).error().is_some()
    });
    assert!(!reader(&app).document_ready());
    assert!(!contains_span(&mut app, "Tools"));
    fs::write(
        manual.join(document_path("alpha")),
        &files[&document_path("alpha")],
    )
    .unwrap();
    action(&mut app, A::Reload);
    loaded(&mut app, "alpha");
    assert!(contains_span(&mut app, "Visit"));
}

#[cfg(feature = "markdown")]
#[test]
fn shared_fixture_compiles_and_navigates_through_real_bundle_loaders() {
    use gossypium::{Compiler, Profile};
    let vault = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared");
    let build = Compiler::new(Profile::default()).compile(vault).unwrap();
    assert!(!build.has_errors(), "{:?}", build.diagnostics);
    let out = tempfile::tempdir().unwrap();
    write(out.path(), build.bundle_files().unwrap());
    let mut app = headless(
        out.path(),
        GossypiumPlugin::default().start_at("arrival").lore(true),
    );
    loaded(&mut app, "arrival");
    assert!(contains_span(&mut app, "old forge"));
    assert!(contains_span(&mut app, "steel sword"));
    assert!(!contains_span(&mut app, "steel_sword"));
    assert!(contains_span(&mut app, "tongs"));
    assert!(contains_span(&mut app, "copper wire"));
    assert!(contains_span(&mut app, "[craft]"));
    assert!(!contains_span(&mut app, "Oil the base"));
    assert!(!contains_span(&mut app, "HIDDEN"));
    let world = app.world_mut();
    let note = world
        .query::<&Anchor>()
        .iter(world)
        .find(|a| a.id == "g:note-1-craft")
        .unwrap();
    assert_eq!(note.document, "arrival");
    assert!(
        world
            .query::<&ReaderButton>()
            .iter(world)
            .any(|button| matches!(
                &button.0, A::Follow(LinkTarget::Document {id, heading: Some(heading)})
                    if id == "arrival" && heading == "g:note-1-craft"
            ))
    );
    let binding = world.query::<&Binding>().single(world).unwrap();
    assert_eq!(
        (binding.name.as_str(), binding.value.as_str()),
        ("item", "steel_sword")
    );
    let link = world
        .query::<(Entity, &TextSpan, &ReaderButton)>()
        .iter(world)
        .find_map(|(entity, value, _)| value.contains("old forge").then_some(entity))
        .unwrap();
    click(&mut app, link, PointerButton::Primary);
    loaded(&mut app, "anvil");
    action(&mut app, A::Search("tongs".into()));
    assert!(reader(&app).results().iter().any(|id| id == "anvil"));
    action(&mut app, A::Open("secret".into()));
    assert_eq!(reader(&app).current(), Some("anvil"));
    action(&mut app, A::Back);
    loaded(&mut app, "arrival");
}

#[cfg(feature = "markdown")]
#[test]
fn raw_vault_retains_the_last_good_snapshot_until_an_edit_is_valid() {
    let vault = tempfile::tempdir().unwrap();
    let page = vault.path().join("Wiki/Guide.md");
    fs::create_dir_all(page.parent().unwrap()).unwrap();
    let edit = |body: &str| {
        fs::write(
            &page,
            format!("---\npublish: true\nid: guide\ntype: wiki\n---\n# Guide\n\n{body}\n"),
        )
        .unwrap();
    };
    edit("Original");
    let assets = tempfile::tempdir().unwrap();
    let mut app = headless(
        assets.path(),
        GossypiumPlugin::from_markdown(vault.path(), default()),
    );
    loaded(&mut app, "guide");
    assert!(contains_span(&mut app, "Original"));
    let root = article(&mut app);
    edit(":::only internal\nUnclosed");
    action(&mut app, A::Reload);
    until(&mut app, |app| reader(app).error().is_some());
    assert_eq!(article(&mut app), root);
    assert!(contains_span(&mut app, "Original"));
    assert!(!contains_span(&mut app, "Unclosed"));
    edit("Repaired");
    // No action here. The periodic incremental build must notice this edit.
    until(&mut app, |app| {
        reader(app).error().is_none() && contains_span(app, "Repaired")
    });
    assert!(!contains_span(&mut app, "Original"));
    assert!(!vault.path().join(MANIFEST_PATH).exists());
}

#[test]
fn scrolling_bubbles_from_a_link_dragging_suppresses_a_click_and_back_restores_position() {
    use bevy::input::{mouse::MouseScrollUnit, touch::TouchPhase};

    let (_root, mut app) = setup(true);
    loaded(&mut app, "alpha");
    action(&mut app, A::ToggleLore);
    let link = lore_span(&mut app).unwrap();
    let world = app.world_mut();
    let view = world
        .query::<(Entity, &ReaderViewport)>()
        .iter(world)
        .find_map(|(entity, kind)| (*kind == ReaderViewport::Article).then_some(entity))
        .unwrap();
    world.entity_mut(view).insert(ComputedNode {
        size: Vec2::new(300., 200.),
        content_size: Vec2::new(300., 900.),
        inverse_scale_factor: 1.,
        ..default()
    });
    world.resource_mut::<ReaderControls>().wheel_pixels_per_line = 50.;
    app.update();
    let offset = |app: &App| app.world().get::<ScrollPosition>(view).unwrap().y;
    app.world_mut().trigger(PointerScroll {
        entity: link,
        pointer: pointer(),
        unit: MouseScrollUnit::Line,
        x: 0.,
        y: -2.,
        hit: hit(),
        phase: TouchPhase::Moved,
    });
    assert_eq!(offset(&app), 100.);
    let delta = Vec2::new(0., -15.);
    app.world_mut().trigger(PointerDrag {
        entity: link,
        pointer: pointer(),
        button: PointerButton::Primary,
        distance: delta,
        delta,
    });
    assert_eq!(offset(&app), 115.);
    click(&mut app, link, PointerButton::Primary);
    assert_eq!(reader(&app).current(), Some("alpha"));
    app.world_mut().trigger(PointerDragEnd {
        entity: link,
        pointer: pointer(),
        button: PointerButton::Primary,
        distance: delta,
    });
    click(&mut app, link, PointerButton::Primary);
    loaded(&mut app, "beta");
    action(&mut app, A::Back);
    loaded(&mut app, "alpha");
    assert_eq!(offset(&app), 115.);
}

#[test]
fn nested_formatting_footnotes_and_embeds_keep_their_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = sample();
    book.documents.get_mut("alpha").unwrap().nodes = vec![
        S::Quote {
            children: vec![S::Strong {
                children: vec![S::Emphasis {
                    children: vec![S::Strikethrough {
                        children: vec![text("combined")],
                    }],
                }],
            }],
        },
        S::Paragraph {
            children: vec![
                S::Code {
                    text: "literal".into(),
                },
                S::Break { hard: true },
                S::FootnoteReference {
                    name: "source".into(),
                },
            ],
        },
        S::CodeBlock {
            language: "rust".into(),
            text: "fn main() {}".into(),
        },
        S::Rule,
        S::List {
            start: Some(5),
            children: vec![S::Item {
                children: vec![S::TaskMarker { checked: true }, text("Ready")],
            }],
        },
        S::Footnote {
            name: "source".into(),
            children: vec![text("Reference")],
        },
        S::Transclusion {
            document: "beta".into(),
            heading: None,
            children: vec![S::Heading {
                level: 2,
                id: "tools".into(),
                children: vec![text("Embedded")],
            }],
        },
    ];
    write(dir.path(), book.files().unwrap());
    let mut app = headless(dir.path(), GossypiumPlugin::default());
    loaded(&mut app, "alpha");
    let world = app.world_mut();
    let (span, font) = world
        .query_filtered::<(&TextSpan, &TextFont), With<Strikethrough>>()
        .single(world)
        .unwrap();
    assert_eq!(span.0, "combined");
    assert_eq!(font.style, FontStyle::Italic);
    assert_eq!(font.weight, FontWeight::BOLD);
    assert_eq!(
        world
            .query_filtered::<&TextSpan, With<TextBackgroundColor>>()
            .single(world)
            .unwrap()
            .0,
        "literal"
    );
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == "5.")
    );
    assert!(
        world
            .query::<&Text>()
            .iter(world)
            .any(|text| text.0 == "fn main() {}")
    );
    assert!(
        world
            .query::<&Anchor>()
            .iter(world)
            .any(|a| a.document == "beta" && a.id == "g:embed-1-tools")
    );
    let note = world
        .query::<(Entity, &TextSpan)>()
        .iter(world)
        .find_map(|(entity, text)| (text.0 == "[source]").then_some(entity))
        .unwrap();
    click(&mut app, note, PointerButton::Primary);
    assert_eq!(reader(&app).heading(), Some("g:note-0-source"));
    assert!(contains_span(&mut app, "[x]"));
    assert!(contains_span(&mut app, "Embedded"));
}

#[cfg(all(feature = "hot-reload", not(target_arch = "wasm32")))]
#[test]
fn filesystem_watcher_follows_replacement_publications_and_preserves_lazy_loading() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("published");
    let mut book = sample();
    write(&bundle, book.files().unwrap());
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: bundle.to_string_lossy().into_owned(),
            watch_for_changes_override: Some(true),
            ..default()
        },
        GossypiumPlugin::default(),
    ));
    app.finish();
    app.cleanup();
    loaded(&mut app, "alpha");
    assert!(contains_span(&mut app, "Visit"));
    // The CLI replaces the publication as a whole. A watch attached only to
    // the old directory cannot observe writes to the next publication.
    for edition in ["New edition", "Third edition"] {
        let stage = dir.path().join("staging");
        let retired = dir.path().join("retired");
        book.documents.get_mut("alpha").unwrap().nodes = vec![text(edition)];
        book.manifest.documents.get_mut("alpha").unwrap().title = edition.into();
        write(&stage, book.files().unwrap());
        fs::rename(&bundle, &retired).unwrap();
        fs::rename(&stage, &bundle).unwrap();
        fs::remove_dir_all(&retired).unwrap();
        until(&mut app, |app| {
            let catalog = reader(app).catalog_handle().unwrap();
            app.world()
                .resource::<Assets<CatalogAsset>>()
                .get(catalog)
                .is_some_and(|c| c.0.documents["alpha"].title == edition)
                && contains_span(app, edition)
        });
        assert!(
            app.world()
                .resource::<AssetServer>()
                .get_handle::<DocumentAsset>("documents/beta.gdoc")
                .is_none()
        );
    }
}

#[cfg(feature = "markdown")]
#[test]
fn raw_markdown_accepts_the_host_compiler_extensions_and_validator() {
    use gossypium::{Compiler, Semantic};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manual.md");
    let edit = |value: &str| {
        fs::write(
            &path,
            format!("---\npublish: true\nid: guide\n---\n# Guide\nTry <<{value}>>."),
        )
        .unwrap();
    };
    edit("Heat");
    let plugin = GossypiumPlugin::from_markdown_with(dir.path(), || {
        let mut compiler = Compiler::default();
        compiler
            .register_syntax("<<", ">>", |key| Some(Semantic::new("meter", key)))
            .unwrap();
        compiler
            .register_node("meter", |key| match key {
                "invalid" => Err("choose a known meter".into()),
                _ => Ok(key.to_uppercase()),
            })
            .unwrap();
        compiler
    });
    let mut app = headless(dir.path(), plugin);
    loaded(&mut app, "guide");
    let world = app.world_mut();
    let binding = world.query::<&Binding>().single(world).unwrap();
    assert_eq!(
        (binding.name.as_str(), binding.value.as_str()),
        ("meter", "HEAT")
    );
    let initial = article(&mut app);
    edit("invalid");
    action(&mut app, A::Reload);
    until(&mut app, |app| {
        reader(app)
            .error()
            .is_some_and(|s| s.contains("choose a known meter"))
    });
    assert_eq!(article(&mut app), initial);
    assert!(contains_span(&mut app, "HEAT"));
}

#[cfg(any(feature = "audio", feature = "animated-images"))]
fn example_media(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/game/content/Media")
        .join(name);
    fs::read(path).unwrap()
}

#[cfg(feature = "audio")]
#[test]
fn audio_starts_on_demand_decodes_real_samples_and_stops_without_a_device() {
    use bevy::audio::{AudioLoader, Decodable};
    use bevy_gossypium::{ReaderAudioPlugin, ReaderTooltip};

    let dir = tempfile::tempdir().unwrap();
    let mut book = sample();
    let valid = "assets/test.wav";
    let damaged = "assets/damaged.wav";
    book.documents.get_mut("alpha").unwrap().nodes = vec![
        media(valid, MediaKind::Audio),
        media(damaged, MediaKind::Audio),
    ];
    for key in [valid, damaged] {
        book.manifest.assets.insert(key.into(), MediaKind::Audio);
        book.manifest
            .documents
            .get_mut("alpha")
            .unwrap()
            .assets
            .push(key.into());
    }
    let mut files = book.files().unwrap();
    files.insert(valid.into(), example_media("bell.wav"));
    files.insert(damaged.into(), b"broken".to_vec());
    write(dir.path(), files);
    // Use Bevy's real audio loader and decoder, with no output device.
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: dir.path().to_string_lossy().into_owned(),
            watch_for_changes_override: Some(false),
            ..default()
        },
    ))
    .init_asset::<AudioSource>()
    .register_asset_loader(AudioLoader)
    .add_plugins((GossypiumPlugin::default(), ReaderAudioPlugin));
    app.finish();
    app.cleanup();
    loaded(&mut app, "alpha");
    let world = app.world_mut();
    let mut buttons = world.query::<(Entity, &ReaderMedia)>();
    let mut audio = |path| {
        buttons
            .iter(world)
            .find(|(_, m)| m.source.path() == path)
            .unwrap()
            .0
    };
    let (play, broken) = (audio(valid), audio(damaged));
    assert!(
        app.world()
            .resource::<AssetServer>()
            .get_handle::<AudioSource>(valid)
            .is_none()
    );
    action(&mut app, A::Activate(play));
    until(&mut app, |app| {
        app.world().get::<AudioPlayer>(play).is_some()
    });
    let player = app.world().get::<AudioPlayer>(play).unwrap();
    let source = app
        .world()
        .resource::<Assets<AudioSource>>()
        .get(&player.0)
        .unwrap();
    // The short recording may start with a few milliseconds of silence.
    let peak = source.decoder().map(f32::abs).fold(0., f32::max);
    assert!(peak > 0.01, "expected audible samples in the decoded clip");
    action(&mut app, A::Activate(play));
    assert!(app.world().get::<AudioPlayer>(play).is_none());
    action(&mut app, A::Activate(play));
    until(&mut app, |app| {
        app.world().get::<AudioPlayer>(play).is_some()
    });
    action(&mut app, A::Dismiss);
    assert!(!reader(&app).is_open());
    assert!(app.world().get::<AudioPlayer>(play).is_none());
    action(&mut app, A::Toggle);
    action(&mut app, A::Activate(broken));
    until(&mut app, |app| {
        app.world()
            .get::<ReaderTooltip>(broken)
            .is_some_and(|t| t.0.contains("unavailable"))
    });
    assert!(app.world().get::<AudioPlayer>(broken).is_none());
}

#[cfg(feature = "animated-images")]
#[test]
fn inline_apng_changes_frames_pauses_and_unloads_with_the_page() {
    use bevy::{image::TRANSPARENT_IMAGE_HANDLE, time::TimeUpdateStrategy};
    let root = tempfile::tempdir().unwrap();
    let mut book = sample();
    let path = "assets/animation.apng";
    let damaged = "assets/bad.gif";
    book.documents.get_mut("alpha").unwrap().nodes = vec![
        S::Paragraph {
            children: vec![text("Timer "), media(path, MediaKind::AnimatedImage)],
        },
        media(damaged, MediaKind::AnimatedImage),
    ];
    for key in [path, damaged] {
        book.manifest
            .assets
            .insert(key.into(), MediaKind::AnimatedImage);
        book.manifest
            .documents
            .get_mut("alpha")
            .unwrap()
            .assets
            .push(key.into());
    }
    let mut files = book.files().unwrap();
    files.insert(path.into(), example_media("timing.apng"));
    files.insert(damaged.into(), b"not a gif".to_vec());
    write(root.path(), files);
    let mut app = headless(root.path(), GossypiumPlugin::default());
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        60,
    )));
    loaded(&mut app, "alpha");
    let page = article(&mut app);
    let world = app.world_mut();
    let image = world
        .query_filtered::<Entity, With<InlineImage>>()
        .single(world)
        .unwrap();
    let current = |app: &App| app.world().get::<InlineImage>(image).unwrap().image.id();
    until(&mut app, |app| {
        current(app) != TRANSPARENT_IMAGE_HANDLE.id()
    });
    let first = current(&app);
    until(&mut app, |app| current(app) != first);
    assert_eq!(article(&mut app), page);
    action(&mut app, A::Activate(image));
    let paused = current(&app);
    for _ in 0..6 {
        app.update();
        assert_eq!(current(&app), paused);
    }
    action(&mut app, A::Activate(image));
    until(&mut app, |app| current(app) != paused);
    until(&mut app, |app| {
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<ReaderMedia>>()
            .iter(world)
            .any(|t| t.contains("Animation"))
    });
    action(&mut app, A::Next);
    loaded(&mut app, "beta");
    assert!(app.world().get_entity(image).is_err());
    until(&mut app, |app| {
        app.world().resource::<Assets<Image>>().get(first).is_none()
    });
}

#[cfg(all(feature = "animated-images", feature = "markdown"))]
#[test]
fn raw_gif_frames_load_off_thread_and_change_without_a_rebuild() {
    use bevy::image::TRANSPARENT_IMAGE_HANDLE;
    use image::{
        Delay, Frame, Rgba, RgbaImage,
        codecs::gif::{GifEncoder, Repeat},
    };

    let dir = tempfile::tempdir().unwrap();
    let mut bytes = vec![];
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for channel in [40, 222] {
            let buffer = RgbaImage::from_pixel(4, 2, Rgba([channel, 50, 20, 255]));
            encoder
                .encode_frame(Frame::from_parts(
                    buffer,
                    0,
                    0,
                    Delay::from_numer_denom_ms(60, 1),
                ))
                .unwrap();
        }
    }
    fs::write(dir.path().join("timer.gif"), bytes).unwrap();
    fs::write(
        dir.path().join("test.md"),
        "---\npublish: true\nid: page\n---\n# Test\n\n![[timer.gif]]",
    )
    .unwrap();
    let plugin = GossypiumPlugin::from_markdown(dir.path(), default());
    let mut app = headless(dir.path(), plugin);
    loaded(&mut app, "page");
    let page = article(&mut app);
    let world = app.world_mut();
    let entity = world
        .query_filtered::<Entity, With<ImageNode>>()
        .single(world)
        .unwrap();
    let current = |app: &App| app.world().get::<ImageNode>(entity).unwrap().image.id();
    until(&mut app, |app| {
        current(app) != TRANSPARENT_IMAGE_HANDLE.id()
    });
    let first = current(&app);
    until(&mut app, |app| current(app) != first);
    assert_eq!(article(&mut app), page);
}

#[test]
fn host_video_output_replaces_both_kinds_of_controls_and_keeps_interactions() {
    type Label = Or<(With<Text>, With<TextSpan>)>;
    let dir = tempfile::tempdir().unwrap();
    let mut book = sample();
    let clip = media("https://example.invalid/clip.webm", MediaKind::Video);
    book.documents.get_mut("alpha").unwrap().nodes = vec![
        clip.clone(),
        S::Paragraph {
            children: vec![text("Play "), clip],
        },
    ];
    write(dir.path(), book.files().unwrap());
    let mut app = headless(dir.path(), GossypiumPlugin::default());
    app.add_observer(
        |event: On<MediaActivated>,
         mut commands: Commands,
         mut images: ResMut<Assets<Image>>,
         theme: Res<ReaderTheme>,
         labels: Query<(), Label>| {
            let mut element = commands.entity(event.entity);
            if labels.contains(event.entity) {
                event
                    .media
                    .show_texture(&mut element, images.add(Image::default()));
            } else {
                event.media.show_label(&mut element, &theme);
            }
        },
    );
    loaded(&mut app, "alpha");
    let page = article(&mut app);
    let world = app.world_mut();
    let controls = world
        .query::<(Entity, &ReaderMedia)>()
        .iter(world)
        .map(|(id, media)| (id, media.inline))
        .collect::<Vec<_>>();
    assert_eq!(controls.len(), 2);
    assert_eq!(controls.iter().filter(|(_, inline)| *inline).count(), 1);
    for (id, inline) in controls {
        click(&mut app, id, PointerButton::Primary);
        let world = app.world_mut();
        let texture = if inline {
            let image = world.get::<InlineImage>(id).unwrap();
            assert_eq!(image.width, Some(32.));
            assert!(world.get::<TextSpan>(id).is_none());
            image.image.clone()
        } else {
            assert_eq!(world.get::<Node>(id).unwrap().width, px(32.));
            assert!(world.get::<Text>(id).is_none());
            world.get::<ImageNode>(id).unwrap().image.clone()
        };
        // Feed another frame to the same texture without re-creating the page.
        world
            .resource_mut::<Assets<Image>>()
            .get_mut(&texture)
            .unwrap()
            .data
            .as_mut()
            .unwrap()[0] = 123;
        app.update();
        assert_eq!(article(&mut app), page);
        assert!(app.world().get::<ReaderButton>(id).is_some());
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&texture)
                .unwrap()
                .data
                .as_ref()
                .unwrap()[0],
            123
        );
        click(&mut app, id, PointerButton::Primary);
        assert!(app.world().get::<InlineImage>(id).is_none());
        assert!(app.world().get::<ImageNode>(id).is_none());
        if inline {
            assert!(app.world().get::<TextSpan>(id).unwrap().contains("Video"));
        } else {
            assert!(app.world().get::<Text>(id).unwrap().contains("Video"));
        }
    }
}

#[test]
fn repeated_embeds_have_separate_destinations_and_authored_note_labels() {
    let dir = tempfile::tempdir().unwrap();
    let mut book = sample();
    let note = vec![
        S::Heading {
            level: 2,
            id: "tools".into(),
            children: vec![text("Tools")],
        },
        S::FootnoteReference {
            name: "credit".into(),
        },
        S::Footnote {
            name: "credit".into(),
            children: vec![text("Source")],
        },
    ];
    let embed = S::Transclusion {
        document: "beta".into(),
        heading: None,
        children: note.clone(),
    };
    let mut host = note;
    host.extend([embed.clone(), embed]);
    book.documents.get_mut("alpha").unwrap().nodes = host;
    write(dir.path(), book.files().unwrap());
    let mut app = headless(dir.path(), GossypiumPlugin::default());
    loaded(&mut app, "alpha");
    let world = app.world_mut();
    let anchors = world
        .query::<&Anchor>()
        .iter(world)
        .map(|anchor| anchor.id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(anchors.len(), 6);
    assert!(anchors.contains("tools"));
    let mut targets = world
        .query::<(Entity, &TextSpan, &ReaderButton)>()
        .iter(world)
        .filter_map(|(id, span, button)| match &button.0 {
            A::Follow(LinkTarget::Document {
                id: doc,
                heading: Some(heading),
            }) if doc == "alpha" => {
                assert_eq!(span.0, "[credit]");
                Some((heading.clone(), id))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    targets.sort();
    assert_eq!(targets.len(), 3);
    for (scope, (heading, id)) in targets.into_iter().enumerate() {
        assert_eq!(heading, format!("g:note-{scope}-credit"));
        assert!(anchors.contains(&heading));
        click(&mut app, id, PointerButton::Primary);
        assert_eq!(reader(&app).heading(), Some(heading.as_str()));
    }
}

#[test]
fn out_of_sync_catalog_and_body_are_checked_before_native_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = sample().files().unwrap();
    let path = document_path("alpha");
    let original = files[&path].clone();
    let text = std::str::from_utf8(&original).unwrap();
    assert!(text.contains("\"beta\""));
    files.insert(
        path.clone(),
        text.replace("\"beta\"", "\"removed\"").into_bytes(),
    );
    write(dir.path(), files);
    let mut app = headless(dir.path(), GossypiumPlugin::default());
    until(&mut app, |app| reader(app).error().is_some());
    assert!(!reader(&app).document_ready());
    assert!(!contains_span(&mut app, "Visit"));
    fs::write(dir.path().join(path), original).unwrap();
    action(&mut app, A::Reload);
    loaded(&mut app, "alpha");
    assert!(contains_span(&mut app, "Visit"));

    // An edition with a different set of pages can arrive before a fresh body.
    let mut catalog = sample().manifest;
    catalog.documents.remove("beta");
    catalog.order.pop();
    catalog.links.clear();
    catalog.assets.clear();
    catalog.search = default();
    let handle = reader(&app).catalog_handle().unwrap().id();
    app.world_mut()
        .resource_mut::<Assets<CatalogAsset>>()
        .insert(handle, CatalogAsset(catalog))
        .unwrap();
    until(&mut app, |app| !reader(app).document_ready());
    assert!(reader(&app).error().is_some());
    assert!(!contains_span(&mut app, "Visit"));
}
