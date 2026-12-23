# Migration progress

The Rust workspace builds a website and native documentation from the same vault. The original Go implementation at `f46010f` remains available. Start with the [examples](../README.md#try-a-vault) or the [Go comparison](go-baseline.md#migration-checks).

## Completed phases

| Phase | Result |
| --- | --- |
| 1. Audit and design | Reviewed the Go server, tests, templates, CSS and kanban. Recorded [intent and migration choices](go-baseline.md), checked upstream compatibility and defined the [workspace boundaries and interfaces](architecture.md). |
| 2. Shared engine | Implemented the [compiler and runtime](../crates/gossypium/README.md), semantic AST, YAML metadata, recursive discovery, profiles, incremental parse cache, reference diagnostics, transclusion, graph, full-text search, media tracking and [versioned bundle](bundle.md). |
| 3. Web and native readers | Integrated the [HTML renderer](../crates/gossypium_html/README.md), [server](../crates/gossypium_server/README.md), [CLI](../crates/gossypium_cli/README.md) and [Bevy plugin](../crates/bevy_gossypium/README.md) from three separate worktrees. Both readers exercise the same [mixed Story and Wiki fixture](../fixtures/shared). |
| 4. Examples and verification | Added a [web novel](../examples/novel), [campaign](../examples/campaign), [game handbook](../examples/game), [native app](../crates/bevy_gossypium/examples/standalone.rs), regression suites, benchmarks, API guides and [CI](../.github/workflows/ci.yml). |

## Local verification

- The locked workspace passed formatting, Clippy with warnings denied, all-target builds, API documentation with warnings denied and 104 tests with all features enabled. These include 19 native integration tests and 17 doctests covering examples from all five crate guides. See the [verification commands](../README.md#development).
- A fresh archive of the tracked sources built offline against the local Cargo registry cache with an empty target directory. The raw Bevy example worked before any bundle was generated. The six freshly generated publications matched the working copy's output byte for byte.
- An isolated release installation initialized a new project, validated it, built all four starter profiles and compiled a separate native bundle. Standalone HTTP responses matched the static pages byte for byte. With reload disabled, the event stream and vault paths returned 404. The source checksums were unchanged.
- The parser-free core and plugin passed separately. Additional runs covered Markdown development, animation, audio and file watching, including replacement of a complete publication directory. A separate Cargo application pinned the plugin to a local Git revision, opened the game bundle, updated a value in place and navigated to the sword page. Its normal dependencies excluded the Markdown and YAML parsers, web renderer and server.
- All six example profiles built in strict mode. The generated publications contained 44 HTML pages. All 646 local links, anchors, stylesheet, script and media references resolved. The [isolation tests](../crates/gossypium/tests/isolation.rs) inspect entire publications and compare bytes after private-only edits. The renderer rejects stale search entries for removed documents.
- Chromium and ChromeDriver exercised the [browser controls](../crates/gossypium_html/tests/browser.mjs), hover previews, dark mode and lore persistence, mobile navigation, a bad edit followed by recovery, and navigation from disk. Searching for the fallback text of a game scene opened the handbook. The same article in Bevy retained its live bindings.
- Bevy opened both a bundle and raw Markdown. The smoke checks verified live item, stat, recipe and scene updates on existing UI entities, exported equipment metadata and exclusion of testing-only content. The native window ran on an isolated X display with software Vulkan. Checks covered hover, history, crafting, scrolling, narrow windows, search and pausing and resuming animation. Audio tests decoded real samples without using a physical audio device.
- Go tests and vet passed. The two servers ran side by side on one temporary vault. They agreed on the home redirect, chapter and wiki indexes, nested paths, H1 precedence, hard line breaks, aliases, drafts and missing pages. Withdrawing and restoring a page updated the route and incoming link on both servers. Both servers also agreed on 13 spellings and values of the publication flag, including `true`, `TRUE`, `yes`, `on` and quoted strings.
- All seven Criterion benchmarks ran in release mode with `--quick`. They cover parsing, indexing, compilation, search, a single-page edit and both renderers with 4,096 paragraphs. The native case measures UI entity replacement without font layout or GPU work. Use the full runs on an idle machine to establish performance baselines.

## Decisions and known limits

- The default profile requires an explicit `publish: true`. Authors choose which custom metadata fields to export. The [authoring guide](authoring.md) explains how to select other policies. Lore mode is a reading preference. An authored link label remains visible if its target is excluded.
- The in-memory compiler cache belongs to one profile. Edits reuse unchanged parser output and recompute the visible graph and index. Compilation and rendering never write to the vault.
- The raw-vault development mode retains the compiled snapshot in memory. The release reader loads document bodies on demand. Automatic detection of whole-directory replacement is specific to the default desktop file source. Named asset sources use Bevy events or explicit reload requests.
- Bevy loads local images and can play animations and audio. The host supplies video decoding, decides whether to fetch remote objects or follow external links and owns all application-specific behavior.
- Rust escapes raw HTML. Unresolved references degrade to text and produce diagnostics. Navigation supports explicit order and groups. See the [migration guide](go-baseline.md) for other differences.

## Outstanding work

- Hosted CI has not run. The commits and example builds are local. The Go source remains in the tree for migration.
- Git consumption works without registry publication. The repository has no license declaration. Before a crates.io release, the owner needs to choose a license and set the [Cargo license metadata](https://doc.rust-lang.org/cargo/reference/manifest.html#the-license-and-license-file-fields). No license was chosen during the rewrite.
- Authentication, access control and reader annotations are deferred. The server can host separate snapshots and a future overlay can use stable document IDs. The game itself is unchanged.
