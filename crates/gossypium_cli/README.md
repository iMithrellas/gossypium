# Gossypium CLI

The `gossypium` binary validates a vault, writes a static website or a versioned
bundle, and serves the same filtered website from memory.

## Getting started

From the workspace root, install the binary with
`cargo install --path crates/gossypium_cli` or replace `gossypium` below with
`cargo run -p gossypium_cli --` when running in the workspace.

```sh
gossypium init my-book
cd my-book
gossypium validate --strict
gossypium build --format both
gossypium build --profile wiki
gossypium build --profile game
gossypium serve --profile novel --addr 127.0.0.1:8080
```

The starter config writes separate directories under `dist/`. The default `public` and `novel` profiles use the reader layout, and `wiki` opens the reference index with lore links enabled. All three select public content. The `game` profile also accepts the `game` visibility level, exports `type` and `tags`, and builds HTML and a native bundle together. Each profile still requires `publish: true`. Deploy only the intended subdirectory.

Open [the chapter index](http://127.0.0.1:8080/chapters) and edit
`content/Story/Welcome.md`. The development server polls every two seconds.
It replaces the whole site after a successful build. When a change fails
validation, the console shows the diagnostic and readers keep the last
working site. Restart the server to change the configuration or profile.

| Command | Effect |
| --- | --- |
| `init [DIRECTORY]` | Create `gossypium.toml` and a sample vault. Use `init --config FILE` for another config name. Existing config files are never overwritten and existing vaults receive no examples. |
| `validate` | Compile and report diagnostics without writing to disk. |
| `build` | Publish the selected format to a dedicated directory. |
| `compile` | Publish a bundle even if the configured format is HTML. |
| `serve [VAULT]` | Serve HTML from memory with automatic reload. `dev` is an alias. |
| `serve --no-reload` | Serve a fixed snapshot without polling or browser reload code. |

Compiler diagnostics include file, line, column and code. Errors always block
publication. Warnings are printed on stderr and also block in strict mode.
Successful commands exit with status 0. Use a nonzero exit status to stop a
deployment after a validation, configuration or I/O failure.

## Configuration

Pass `--config PATH` or place `gossypium.toml` in the working directory.
Relative paths in TOML start in the directory containing the config. Relative
paths given on the command line or in the environment start in the working
directory. A game project might use this file at `examples/game/gossypium.toml`.

```toml
content = "content"
output = "dist"
profile = "game"
format = "html"
addr = "127.0.0.1:8080"
strict = false

[site]
title = "Foundry"
layout = "wiki"
css = "body { line-height: 1.65 }"
lore = true

[profiles.game]
levels = ["public", "game"]
require_publish = true
export_metadata = ["tags"]
output = "dist/game"
format = "both"

[profiles.editors]
levels = ["public", "game", "internal"]
include = { type = ["chapter", "wiki"] }
exclude = { tags = ["obsolete"] }
output = "dist/editors"
strict = true
```

```sh
cargo run -p gossypium_cli -- build --config examples/game/gossypium.toml --profile game --format both
```

This writes `examples/game/dist/game/index.gossypium`, its document bodies,
the HTML site and the shared media. Each profile can override `content`,
`output`, `format`, `addr` and `strict`. Its publication policy starts with
the core `Profile` defaults. Profiles never implicitly inherit another named
profile's filters or exported fields.

### Options and defaults

Command-line options take precedence over environment variables, then the
selected profile, then top-level TOML. With no config the defaults are
`content`, `dist`, `public`, `html`, `127.0.0.1:8080` and warning mode.
An explicit `--config` must exist except during initialization. Unknown
configuration keys and undeclared profile names are errors. The built-in
`public` policy works without a `[profiles.public]` table.

- `--profile NAME` selects `[profiles.NAME]`.
- `--content DIR` overrides the optional positional vault on `serve`. Both
  override `GOSSYPIUM_CONTENT_DIR`.
- `--output DIR` selects the directory owned by this publication.
- `--format html|bundle|both` selects the outputs of `build`. A bundle contains
  `index.gossypium`, `documents/*.gdoc` and referenced media in `assets/`.
- `--strict` blocks warnings. Use `--strict=false` to allow them.
  `GOSSYPIUM_STRICT_LINKS` accepts `1` or `true` and `0` or `false`.
- `--addr HOST:PORT` sets the listener. The Go spelling `:8080` binds all
  IPv4 interfaces. The default binds only to loopback. The server provides
  no authentication, so expose only a profile intended for that network.

### Publication options

Each named profile accepts the core policy fields directly.

| Key | Meaning |
| --- | --- |
| `levels` | Case-sensitive allowed visibility labels, initially `["public"]`. Unlabeled documents are eligible. The same labels select `:::only` regions. |
| `require_publish` | Defaults to true. Setting it to false admits missing publication flags. An explicit `publish: false` always excludes the file. |
| `include` | Every listed field must match at least one of its listed values. |
| `exclude` | A match on any listed field excludes the document. |
| `export_metadata` | Allowlist of literal fields to include in published document bodies. The default is empty. |

`[site]` configures the publication title, `reader` or `wiki` layout, trusted
CSS text and the optional lore toggle. Defaults are `Gossypium`, `reader`, an
empty stylesheet extension and `lore = true`. Override individual fields in
`[profiles.NAME.site]`. Lore changes how links appear. The compilation profile
controls which content readers can access.

### Output ownership

Choose a separate output directory for each publication you want to keep.
The first build accepts a missing or empty directory and writes a constant
`.gossypium-output` ownership marker. Later builds retire the entire previous
tree, including any files manually added to it. Never put source files or
other projects there. Publishing a narrower profile to the same destination
also removes previously exported bodies, assets, search data and HTML pages.

The CLI rejects symlink destinations, unmarked nonempty directories, overlap
with the vault, destinations containing the working directory or config, and
outputs nested inside another publication. It writes the replacement in a
temporary sibling on the same filesystem. Linux, Android and Apple targets
use an atomic directory exchange and report an error if the filesystem lacks
support. Other targets use two renames with rollback, so the path can briefly
be absent. Serve or deploy only the selected directory, never its parent.

## Library

`Settings::load` accepts programmatic overrides and uses the same lookup
rules as the binary. `compile()` returns a checked `gossypium::Compilation`.
`build()` installs the configured output and returns the compilation.
`server(true)` enables live reload and `server(false)` uses a fixed snapshot.

```rust,no_run
use gossypium_cli::{Format, Overrides, Settings};

fn main() -> anyhow::Result<()> {
    let settings = Settings::load(Overrides {
        config: Some("examples/game/gossypium.toml".into()),
        profile: Some("game".into()),
        format: Some(Format::Both),
        ..Overrides::default()
    })?;
    let result = settings.build()?;
    for diagnostic in result.diagnostics {
        eprintln!("{diagnostic}");
    }
    Ok(())
}
```
