# Gossypium

Write an Obsidian vault once. Publish it as a website, a native Bevy reference book, or both. The compiler selects an audience, resolves links and embeds, then builds one semantic document graph. The website and in-game reader use the same headings, reading order, previews, search index and media.

The Rust workspace is the main implementation. The [original Go application](cmd/server) remains available for comparison. See the [Go audit and migration notes](docs/go-baseline.md) and [implementation status](docs/progress.md).

## Try a vault

Use [rustup](https://rustup.rs/) to load the pinned stable toolchain. The CLI has no Bevy dependency. From this checkout, install it locally or replace `gossypium` in the examples with `cargo run --locked -p gossypium_cli --`.

```sh
cargo install --locked --path crates/gossypium_cli
gossypium serve --config examples/novel/gossypium.toml --profile novel
```

Open [the reader](http://127.0.0.1:8080/). Use **L** to reveal lore links and **/** to search. Hover or focus a link for a preview. The development server watches the vault and keeps the last successful site after a bad edit. Use `--no-reload` for a fixed snapshot.

| Vault | Profiles | What to look for |
| --- | --- | --- |
| [Small Hours at Sea](examples/novel) | `novel`, `readers` | Arcs, consecutive chapters, optional lore and beta-reader sections |
| [The Salt Stair](examples/campaign) | `wiki`, `gm` | A D&D campaign with a player atlas, encounter notes and GM-only secrets |
| [The Foundry Handbook](examples/game) | `game`, `testing` | A native encyclopedia with live statistics, crafting and a pathfinding scene |

Each example has its own `gossypium.toml`. Profile outputs are relative to that file. To generate the player wiki and the game publication, run these commands from the workspace root.

```sh
gossypium build --config examples/campaign/gossypium.toml --profile wiki --strict
gossypium build --config examples/game/gossypium.toml --profile game --strict
```

The second command produces both `examples/game/dist/game/index.html` and `examples/game/dist/game/index.gossypium`. Open the HTML directly or serve the output directory at the root of a static host with directory indexes.

Open **The Foundry Handbook** on the website. The line `{{stat:steel_sword.damage|18}}` shows the base damage of 18. The native reader uses the same element to display live damage as you equip or sharpen the sword. See [text for readers without a game](docs/authoring.md#text-for-readers-without-a-game).

## Run the native reader

Build the game publication above, then run one of these commands. The graphical example uses Bevy 0.20.1 and needs a graphics driver and a window system. On Linux the example enables X11. Remove the optional `audio` feature to build without ALSA development headers on Linux. The smoke check runs without a display.

```sh
cargo run --locked -p bevy_gossypium --example standalone --features windowed,audio
cargo run --locked -p bevy_gossypium --example standalone -- --smoke
cargo run --locked -p bevy_gossypium --example standalone --features windowed,markdown -- --markdown
```

Click **Steel Sword**, inspect the changing damage value, craft a second sword, then scroll down and open the gate. Open **Field Repair** for a moving timing gauge and, with audio enabled, a playable bell. Try **/** to search, **←** and **→** for history, and **Tab** to hide the index. The [example application](crates/bevy_gossypium/examples/standalone/game.rs) owns the game state and the renderers for `{{item:…}}`, `{{stat:…}}`, `{{recipe:…}}` and `{{scene:…}}`. A changed value updates the bound entity in place.

## Start a project

```sh
gossypium init my-vault
cd my-vault
gossypium validate --strict
gossypium build --format both
gossypium build --profile wiki
gossypium build --profile game
gossypium serve --profile novel
```

`init` creates a starter vault and four example profiles. Each builds to its own directory under `dist/`. The default is `dist/public`. Compilation, validation, serving and rendering leave source files untouched. A minimal article in `content/` looks like this.

```markdown
---
id: blacksmithing
publish: true
visibility: public
type: profession
tags: [crafting, metallurgy]
---
# Blacksmithing

Start with a charcoal fire.

:::only testing
Try the new tempering sequence.
:::
```

**Publication is opt-in by default.** Choose levels, metadata filters and an export allowlist per profile. Publish only the selected directory. A visible media reference publishes the attachment's bytes. Lore mode is a reading preference and provides no access control. Use separate builds for spoilers, test content and internal documentation. Keep source vaults, private outputs and validation logs off public hosts.

See [authoring](docs/authoring.md) for conditional sections, wikilinks, aliases, transclusions, callouts and media. The [CLI guide](crates/gossypium_cli/README.md) covers configuration precedence, environment variables, output ownership and strict validation.

## Libraries and integration

| Crate | Responsibility |
| --- | --- |
| [gossypium](crates/gossypium/README.md) | Typed AST, file and memory compilation, custom syntax, graph, diagnostics, search and [versioned bundles](docs/bundle.md) |
| [gossypium_html](crates/gossypium_html/README.md) | Static HTML, reader and wiki layouts, theme CSS, dark mode and custom node renderers |
| [gossypium_server](crates/gossypium_server/README.md) | Embeddable Axum router, standalone serving, last-good snapshots and live reload |
| [gossypium_cli](crates/gossypium_cli/README.md) | TOML settings, scaffolding, validation and publication |
| [bevy_gossypium](crates/bevy_gossypium/README.md) | Bevy assets, native UI, controls, media and ECS extension points |

Use `gossypium` with `default-features = false` to read compiled content without a Markdown or YAML parser. The Bevy plugin defaults to this runtime. Enable `markdown` for vault development. A game can load a bundle from its assets and choose how to handle external links, audio, video and custom elements.

The [architecture and plan](docs/architecture.md) describe the shared interfaces, dependency choices and future integration points. There is no built-in authentication or reader annotation store.

## Development

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked -p bevy_gossypium --no-default-features
cargo build --locked --workspace --all-targets --all-features
cargo doc --locked --workspace --all-features --no-deps
cargo bench --locked -p gossypium --bench pipeline
cargo bench --locked -p gossypium_html --bench render
cargo bench --locked -p bevy_gossypium --bench native
```

The [CI workflow](.github/workflows/ci.yml) lists Linux prerequisites and checks both runtimes. Both backends exercise the [same mixed vault](fixtures/shared) and benchmark the [same large document](fixtures/large_document.rs). The HTML benchmark includes site and search serialization. The native benchmark replaces the Bevy UI entities for an already loaded document without font layout or a GPU. Run `go test ./...` and `go vet ./...` for the retained Go baseline.
