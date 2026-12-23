# bevy_gossypium

A native Bevy 0.20.1 documentation reader for Rust 1.100.0. It uses Bevy assets, UI, text spans, picking, observers and messages. The host owns the camera, window, presentation backend, input policy and game state.

## Add a reader to a game

Put a complete published bundle under the game's Bevy asset root. For example, use the following layout.

```text
assets/manual/
  index.gossypium
  documents/handbook.gdoc
  documents/steel-sword.gdoc
  assets/…
```

Add the crate to your existing Bevy application. Adjust the dependency path for your checkout.

```toml
[dependencies]
bevy = "0.20.1"
bevy_gossypium = { path = "../gossypium/crates/bevy_gossypium" }
```

To consume a Git revision, point Cargo at the repository root. Cargo finds the plugin and its matching core in the same commit. For example, replace the path dependency above with this line, adjusting the absolute path and using the output of `git rev-parse HEAD` for `rev`.

```toml
bevy_gossypium = { git = "file:///absolute/path/to/gossypium", rev = "<commit>" }
```

For a shared checkout, use the HTTPS URL of a Git repository containing that revision instead of the local file URL. The plugin re-exports its exact core as `bevy_gossypium::gossypium`. This avoids a second copy of the core's Rust types in your game.

```rust,no_run
use bevy::prelude::*;
use bevy_gossypium::{GossypiumPlugin, ReaderAction, ReaderControls, ReaderTheme};

fn main() {
    let mut controls = ReaderControls::default();
    controls.shortcuts.remove(&KeyCode::F1);
    controls.shortcuts.insert(KeyCode::F2, ReaderAction::Toggle);

    App::new()
        .add_plugins(DefaultPlugins)
        .insert_resource(controls)
        .insert_resource(ReaderTheme {
            body_size: 20.,
            article_width: 800.,
            ..default()
        })
        .add_plugins(
            GossypiumPlugin::new("manual/index.gossypium")
                .start_at("handbook")
                .initially_open(false)
                .lore(true),
        )
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .run();
}
```

An existing camera that renders UI can serve the reader. With multiple cameras, attach a `UiTargetCamera` to the entity marked `ReaderRoot`. Named asset sources work, for example `books://manual/index.gossypium`. Both body and media paths resolve relative to the index on the same source.

The plugin installs a single overlay per app. At startup it requests the manifest. Opening a document requests the matching body and local images used by its UI. Search, hierarchy, outlines, backlinks and hover previews use the manifest. Visiting another page drops the reader's previous body and image handles. Closing the overlay keeps the current page ready for reopening.

### Features

| Feature | Behavior |
| --- | --- |
| Default | Bundle decoder, UI, text, picking, mouse, keyboard and PNG. No Markdown compiler, window backend or GPU renderer is selected by this crate. |
| `hot-reload` | Enables Bevy file watching and follows replacements of complete CLI output directories on the default desktop file source. |
| `windowed` | Adds UI rendering, Winit, X11 on Linux, logging, system font discovery, a fallback font, JPEG, WebP, animated images and watching for the example. |
| `animated-images` | Decode GIF and APNG on a worker, animate frames in place and pause on activation. |
| `audio` | Provides `ReaderAudioPlugin` for Bevy playback of local WAV, Vorbis, MP3 and FLAC. |
| `markdown` | Enables `gossypium/compiler` and Bevy's multithreaded task pool for editing a vault. |

With a reduced Bevy feature set, supply fonts and a UI renderer in the host. A headless app needs only `MinimalPlugins` and `AssetPlugin` before the reader. The headless tests exercise asset loading and native UI entities without opening a window.

## Navigation and controls

A game can send the same messages as the built-in controls. Use the stable document ID from the published catalog.

```rust
use bevy::prelude::*;
use bevy_gossypium::{ReaderAction, gossypium::LinkTarget};

fn open_tools(mut actions: MessageWriter<ReaderAction>) {
    actions.write(ReaderAction::Follow(LinkTarget::Document {
        id: "anvil".into(),
        heading: Some("tools".into()),
    }));
}
```

Use `Reader::is_open()` and `Reader::is_searching()` to gate gameplay input. The reader does not consume other systems' message streams. `current()`, `heading()`, `results()`, `selected_result()`, `preview()`, `error()`, `catalog_ready()` and `document_ready()` expose state to your HUD. Resolve the exposed handles in `Assets<CatalogAsset>` or `Assets<DocumentAsset>` for the typed manifest, metadata or body. Unknown document IDs are ignored once the catalog is available.

| Default input | Action |
| --- | --- |
| F1, Escape | Toggle the overlay, leave search or close the overlay |
| Left, Right, secondary click | Back, forward, back |
| `[`, `]` | Previous or next in manifest order |
| Tab, L | Toggle the index or lore links |
| `/` | Start searching titles and body text |
| Up, Down, Enter in search | Select and open a ranked result |
| Backspace, Escape in search | Delete a character or cancel |
| Up, Down, Page Up, Page Down, Home, End | Scroll the article |
| Wheel or primary drag | Scroll the index or article under the pointer |
| Hover, primary click | Preview or activate a link, control or widget |
| F5 | Reload the catalog and active document, or rebuild the development vault |

The index nests the manifest's groups under Chapters and Wiki. Click one of the active page's headings to follow a deep link. A heading inside a collapsed callout opens that callout. History records the article's scroll offset. Lore mode controls authored lore links in prose. Publication policy always belongs to the compiler.

Change `ReaderControls.shortcuts` or `search_shortcuts` to rebind keys. Set `keyboard` to false for a host text field. The pointer button fields accept `None`, `wheel_scale = 0.` disables wheel input, and `hover_previews` controls previews. A gamepad system can write `ReaderAction` directly. Use `ReaderButton` and `ReaderTooltip` on your own UI entities for the same behavior.

## Live data, custom rendering and interactions

The compiler emits custom nodes such as `{{meter:pressure}}`. Each occurrence gets a `Binding` containing the source document, name and payload. The default inline text is the optional fallback or the payload. With `{{meter:pressure|30 kPa}}`, the span starts with “30 kPa” while the provider receives `pressure`. Install renderers at app construction. Keep game rules and domain data in the host.

```rust
use bevy::prelude::*;
use bevy_gossypium::{BindingActivated, ReaderAppExt, ReaderTooltip};

#[derive(Resource, Default)]
struct Pressure(u32);

fn add_instruments(app: &mut App) {
    app.init_resource::<Pressure>()
        .register_inline("meter", |_, element| {
            element.insert((Underline, ReaderTooltip("Increase pressure".into())));
        })
        .provide_text::<Pressure>("meter", |pressure, binding| {
            format!("{} = {} kPa", binding.value, pressure.0)
        })
        .register_block("panel", |binding, element| {
            element.with_child(Text::new(&binding.value));
        })
        .add_observer(|event: On<BindingActivated>, mut pressure: ResMut<Pressure>| {
            if event.binding.name == "meter" {
                pressure.0 += 1;
            }
        });
}
```

`register_inline` receives an entity with a `TextSpan`. `register_block` receives a layout `Node` and can add an arbitrary UI subtree. An observer can also be attached directly to that entity. `ReaderAction::Activate(entity)` invokes the same interaction as a click.

`provide_text` reacts to new or changed bindings and resource changes. It writes only changed strings to the existing spans. To read components from gameplay entities, add a normal query system to `ReaderSet::Bind`. Initialize newly added bindings as well as handling changes in gameplay state. The ordered Update sets are `Source`, `Input`, `Navigate`, `Render`, and `Bind`. Send custom actions before `Navigate` for same-frame navigation. A new page, a content reload, or a theme or lore change may replace the `RenderedDocument` subtree. Keep durable state outside its entities.

### Fonts and presentation

`ReaderTheme` exposes separate body, heading, code and control font sources, six heading sizes, text sizes, line height, spacing, widths, palette and overlay z-index. For example, a startup system can install a game font.

```rust
use bevy::prelude::*;
use bevy_gossypium::ReaderTheme;

fn fonts(server: Res<AssetServer>, mut theme: ResMut<ReaderTheme>) {
    theme.body_font = server.load::<Font>("fonts/Reading.ttf").into();
    theme.heading_font = server.load::<Font>("fonts/Display.ttf").into();
    theme.line_height = 1.55;
}
```

Choose fonts with the glyphs and weights your vault needs. Bevy handles shaping and wrapping across styled spans. Quotes, fenced code, lists, task markers, aligned tables, callouts, rules, footnotes, transclusions and headings use native UI nodes. Inline links use Bevy's text-section picking.

### Media and external navigation

Supported local images become `ImageNode` or `InlineImage` entities. A failed image gets a text fallback. With `animated-images`, GIFs and APNGs use their frame timing and loop count. Select one to pause or resume it. Each instance has its own clock, which pauses when the reader closes. The animation loader limits dimensions to 4096 pixels per axis, frames to 1024 and decoded pixels to 64 MiB per file. Frame delays have a 10 ms minimum. The loader is selected by type so it coexists with the game's normal image loader.

To enable sound, select the `audio` feature and add `ReaderAudioPlugin` after Bevy's audio plugin and `GossypiumPlugin`. Activating local audio requests the clip on demand. A second activation, closing the reader or changing pages stops playback. A damaged clip keeps a text control. Linux builds with audio require ALSA development headers.

Remote media is never fetched automatically. Video decoding and network access stay under host control. Use `ReaderMedia::show_texture` to connect a player's output to a block or inline element. Update the texture in place as frames arrive, then call `show_label` to restore the control. Both operations preserve the entity, tooltip and activation behavior.

Observe `MediaActivated` for a click or query `Added<ReaderMedia>` to install a player. Its `MediaSource` is a Bevy `AssetPath`, shared bytes for a development build, or an external URL. The component includes kind, alt text, title and requested dimensions. Attach any player to the UI subtree or stop it on component removal so it follows navigation. External links and catalog attachments produce `LinkRequested` messages. The host decides whether to open them.

## Development and verification

The standalone example starts at `handbook`. It reads `examples/game/dist/game/index.gossypium` from the workspace. Publish the game profile there before running the bundle example. Alternatively, start directly from `examples/game/content` with `--markdown`, which requires no published output.

```sh
cargo run -p bevy_gossypium --example standalone --features windowed,audio
cargo run -p bevy_gossypium --example standalone --features windowed,markdown -- --markdown
cargo run -p bevy_gossypium --example standalone -- --smoke
cargo run -p bevy_gossypium --example standalone --features markdown -- --markdown --smoke
cargo test -p bevy_gossypium --no-default-features
cargo test -p bevy_gossypium --features markdown --all-targets
cargo bench -p bevy_gossypium --bench native
```

Open the sword page, equip or stow the item, click the damage value, craft from the available ingots, and toggle the gate on the pathfinding grid. The grid recomputes a shortest route with breadth-first search. In **Field Repair**, pause the timing gauge and play the repair bell. Closing the reader exits the standalone window.

The smoke check opens the handbook and sword, verifies that all four activations update the existing UI and returns through history. It also checks the sword's exported equipment metadata and the exclusion of testing-only content from the catalog and search. Both raw and compiled modes use the game profile's visibility levels and metadata allowlist. The check exits with failure on a load error, missing binding, mismatched data or timeout.

For raw development in a host, use `GossypiumPlugin::from_markdown(vault_path, profile)`. A worker polls for changes every half second using the incremental compiler. Invalid edits leave the last good snapshot visible and report a diagnostic through `Reader::error()`. The vault is read-only. Source mode retains compiled bodies and media in memory. Ship only a profile-filtered bundle for release builds.

Use `GossypiumPlugin::from_markdown_with(vault_path, make_compiler)` for custom syntax. Supply the same `fn make_compiler() -> gossypium::Compiler` you use when building release bundles. It runs once at plugin initialization. Register game-specific rendering separately through `ReaderAppExt`.

With `hot-reload`, the default unprocessed desktop file source checks the manifest's file identity on a worker twice per second. Replacing the whole directory reloads the catalog and active page through the asset server. Named or processed sources use Bevy's own asset events. Disable watching with `AssetPlugin::watch_for_changes_override = Some(false)`, or send `ReaderAction::Reload` explicitly when your host publishes an update.

The headless integration suite writes real bundle files to temporary directories. With `markdown` enabled it also compiles `fixtures/shared`, follows the chapter's wiki link, checks profile filtering, and tests recovery after a broken source edit. For a windowed check, also verify wrapping, hover previews, pointer scrolling, the active heading and the four game interactions in the example.
