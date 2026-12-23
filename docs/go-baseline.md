# What the Go app does

Audited at `f46010f`, including `kanban.md`, the server and its tests, templates, module dependencies and stylesheet. The Go source remains runnable during migration.

## Original intent

The vault owns the story and its lore. A reader should be able to follow a chapter without seeing spoilers or a forest of wiki links, then turn on lore to explore the references. Editors publish by changing the vault. The server reads it in place. The board distinguishes future beta reader notes from canon. Notes would be a separate authenticated overlay and could never edit the vault.

## Behavior to preserve

- The Chi server listens on `:8080`. It selects the root by `-content`, positional argument, `GOSSYPIUM_CONTENT_DIR`, then `content`. It recognizes Story, Chapter, Chapters and Wiki without regard to case. Subdirectories are recursive. The vault itself is the wiki fallback.
- A simple frontmatter scanner reads publish, type and title. Publication is opt-in. The first nonblank H1 becomes the title and is removed from the body. The next choices are frontmatter title and title-cased filename slug.
- `/` redirects to `/chapters`. The two indexes at `/chapters` and `/wiki` have empty states, sort by title and use flat filename slugs for their detail routes. Missing and unpublished pages return 404. The board calls this arc navigation, but the code finds nested files without grouping or ordering arcs.
- Goldmark uses GFM extensions, raw HTML and hard-wrapped soft breaks. Before rendering, a regex converts `[[target|label]]` into an escaped link. The published chapter wins over a wiki name, unpublished targets become disabled text and unknown names guess a wiki URL. The optional validator checks published sources against wiki targets only and can disagree with the resolver. `-validate-links` warns, `GOSSYPIUM_STRICT_LINKS=1` blocks a bad startup or reload.
- The templates and dark, warm responsive CSS hide lore links in prose until the Lore button or L shortcut is used. A cookie remembers the setting. The key handler ignores form fields, editable content and modified shortcuts. HTMX is imported, although the notes panel and `/notes` are placeholders.
- A poll every two seconds hashes Markdown paths, modification times and sizes. It swaps a shared resolver and broadcasts SSE ready, reload and keepalive messages at `/_events/content`. The browser reloads on events. Pages still read from disk on request. The board's pending forced refresh item is partly implemented.
- Go tests cover notifications, frontmatter parsing, H1 extraction, alias escaping, slugs, unpublished references, warnings, nested layouts, resolver changes, fingerprints and hard wraps.

## Migration choices

Rust compiles both backends from a single filtered graph. It validates links to either section, treats missing references as text with diagnostics, and escapes raw HTML. Explicit order and hierarchy replace incidental lexical ordering where provided. Ambiguous names can be qualified. The static site and development server use the same rendered files. Content reloads replace an entire successful snapshot. A publishing profile scopes the output, independent of lore display preferences.

The board also proposes fetching Git repositories, container packaging, build automation, authentication via multiple OAuth providers, allowlists, sessions and SQLite notes. Only build automation, validation, static generation and reload are part of this migration. Source checkout and deployment are external concerns. Future access checks can select a separately compiled profile at the server boundary. Reader annotations can key off stable document IDs and anchors in a separate store. No credentials, sessions or note writes belong in the compiler.

## Migration checks

The [original Go tests](../cmd/server/main_test.go) still run against the original implementation. The Rust suites exercise the corresponding behavior through the compiler, renderer, CLI and actual HTTP responses.

| Go behavior | Rust coverage |
| --- | --- |
| Frontmatter, title extraction, slugs, flexible Story and Wiki directories, hard wraps | [Compiler regressions](../crates/gossypium/tests/engine.rs) and [HTML fixture](../crates/gossypium_html/tests/compiler.rs) |
| Escaped aliases, disabled unpublished targets, reference validation | [Publication isolation](../crates/gossypium/tests/isolation.rs), [HTML escaping](../crates/gossypium_html/tests/site.rs) and [strict CLI validation](../crates/gossypium_cli/tests/commands.rs) |
| External vault selection, environment variables, precedence and failed startup | [CLI commands](../crates/gossypium_cli/tests/commands.rs) |
| Fingerprint changes, resolver replacement, multiple reload listeners, last successful site | [Disk edit tests](../crates/gossypium/tests/engine.rs) and [HTTP tests](../crates/gossypium_server/tests/http.rs) |
| Reading preferences, keyboard lore and live page refresh | [Headless browser test](../crates/gossypium_html/tests/browser.mjs) |

For an existing vault, start with a read-only comparison. Run these commands in separate terminals from the checkout, setting `VAULT` to the same Markdown directory in each.

```sh
go run ./cmd/server -content "$VAULT" -addr 127.0.0.1:8080
```

```sh
cargo run --locked -p gossypium_cli -- validate --content "$VAULT" --strict
cargo run --locked -p gossypium_cli -- serve --content "$VAULT" --addr 127.0.0.1:8081
```

Check existing chapter bookmarks, headings and aliases. The Rust validator reports unknown or ambiguous references with file positions. A strict build stops on these warnings. Pages with raw HTML display the literal text. Choose a separate folder outside the vault when publishing to disk.
