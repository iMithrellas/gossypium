# gossypium_html

Render a published Gossypium bundle into a complete set of HTML pages, CSS and local scripts. The renderer works in memory and needs only the runtime features of `gossypium`. An application can load a previously compiled bundle or enable `gossypium/compiler` separately to build one.

## Render a website

```rust
use gossypium::{Bundle, Files};
use gossypium_html::{Renderer, Theme};

fn website(bundle: &Bundle, media: Files) -> Result<Files, String> {
    if media.keys().ne(bundle.manifest.assets.keys()) {
        return Err("media files do not match the publication".into());
    }
    let renderer = Renderer::new(Theme::default());
    let mut files = renderer.render_site(bundle, false)?;
    files.extend(media);
    Ok(files)
}
```

The renderer calls `Manifest::validate` before generating pages or search data. A stale search index referencing a removed page causes an error. When changing a profile, compile the vault again to produce a consistent set of pages, previews, search terms and media.

`Renderer::render_site(&self, bundle: &Bundle, live_reload: bool)` returns `Result<BTreeMap<String, Vec<u8>>, String>`. Check `Compilation::has_errors()` before publishing. Pass `&compilation.bundle` and `compilation.assets` from the same successful build. Replace the previous output directory as a unit so old private documents and assets cannot remain accessible. Rendering a new bundle never reuses a previous bundle’s pages or search data.

| Output key | Purpose |
| --- | --- |
| `index.html` | Chapters in the reader layout or wiki in the wiki layout. A lone nonempty section takes precedence. |
| `chapters/index.html`, `wiki/index.html` | Nested indexes in manifest order, with the first chapter group shown as the arc |
| `chapters/<slug>/index.html`, `wiki/<slug>/index.html` | Document, outline, breadcrumbs, backlinks and adjacent pages in the same section |
| `static/app.css`, `static/app.js`, `static/cotton.svg` | Local styles, reading controls and site icon |
| `static/search.js` | Published term weights and page summaries, loaded when search opens |
| `assets/…` | Media supplied separately by the caller |

Serve the directory at the origin root with directory indexes enabled. Links use the original `/chapters/<slug>` and `/wiki/<slug>` routes. In development, `live_reload = true` adds a listener for named `reload` events from `/_events/content`. Static builds omit that connection.

The pages also open directly from disk. The local script translates site routes to neighboring index files on `file:` URLs, and search loads from a classic script without a fetch request. Keep the directory structure intact. Built-in styles use installed fonts. Remote media explicitly referenced by an author still needs a connection. With scripts disabled, hosted pages retain ordinary links, outlines, callouts and navigation.

## Reading controls

* Press **/** to search chapter and wiki titles and full text. Prefixes use the bundle’s weighted term index. Every query term must match. Press **↓** to focus the first match, **Enter** to follow it or **Esc** to close the dialog.
* Hover over a document link or focus it with the keyboard to see its published preview. Press **Esc** to dismiss it.
* Press **L** or select **Lore** to activate lore links. Initially these read as plain text. The shortcut leaves typing, modified shortcuts and search alone. A previous Go reader’s enabled lore cookie is honored.
* The color scheme follows the operating system until the reader chooses a mode. Scheme and lore choices use local storage when available. They still work for the current page when storage is denied.

## Themes and layouts

```rust
use gossypium_html::{Renderer, Theme};

let theme = Theme {
    title: "The Foundry".into(),
    layout: "wiki".into(),
    css: r#"
        :root { --measure: 42rem; --leading: 1.8; }
        :root[data-scheme="light"] { --accent: #77371b; }
        :root[data-scheme="dark"] { --accent: #ffc088; }
        .prose .item { font-variant: small-caps; }
    "#.into(),
    lore: true,
};
let renderer = Renderer::new(theme);
```

The default theme uses the name **Gossypium**, the centered `reader` layout, empty additional CSS and a lore toggle. The `wiki` layout adds a side rail on wide screens and collapsible navigation on smaller screens. Both layouts render both sections. Unknown layouts return an error. Set `lore: false` to make lore links ordinary links and omit the control. Lore is a reading preference. Apply publication and access policy before rendering.

`Theme::css` is trusted CSS appended to the built-in stylesheet. Customize `--paper`, `--panel`, `--wash`, `--ink`, `--muted`, `--rule`, `--accent`, `--sage`, `--text`, `--display`, `--ui`, `--measure`, `--prose-size` and `--leading`. The document root exposes `data-layout` and, with scripts enabled, `data-scheme`. Check contrast in each scheme.

For application-specific page structure, `Renderer::set_layout` supplies the filtered page and the default contents of `<main>`. The host returns trusted HTML for that region. The surrounding shell keeps navigation, search and live reload intact. The document case includes only metadata exported to the selected profile.

```rust
use gossypium_html::{Page, Renderer, Theme, escape_html};

let mut renderer = Renderer::new(Theme::default());
renderer.set_layout(|page, html| match page {
    Page::Index(_) => format!("<p>Choose an entry below.</p>{html}"),
    Page::Document { info, .. } => format!(
        r#"<div class="reading-room" data-page="{}">{html}</div>"#,
        escape_html(&info.id)
    ),
});
```

## Semantic extensions

```rust
use gossypium_html::{Renderer, Theme, escape_html};

let mut renderer = Renderer::new(Theme::default());
renderer.register_node("item", |value| {
    format!(r#"<span class="item">{}</span>"#, escape_html(value))
});
```

A `Node::Custom` named `item` passes its plain payload to this callback. Registering the same name replaces the callback. Unregistered kinds display the escaped fallback text or, if absent, the escaped payload. For example, `{{item:steel_sword|Steel Sword}}` displays “Steel Sword” on a stock site and passes `steel_sword` to a registered renderer.

A callback is trusted application code and returns HTML. Escape every text interpolation, validate any URL independently and use inline markup for inline extensions. `escape_html` handles text and quoted attributes only. Ordinary content cannot opt into raw HTML.

The built-in renderer limits links to published document routes, catalogued media, HTTP(S) and mail addresses. Media accepts catalogued files and HTTP(S). It preserves compiler heading IDs and scopes copies inside transclusions separately. The `g:` prefix is reserved for generated IDs.

## Host integration

Authenticate readers and select a complete profile snapshot in the host before serving any file, including search and media. A separate annotation service can key records by the article’s `data-document-id` and a heading ID. The host can attach controls to the masthead’s `.tools` container or render an overlay alongside the article. The crate provides no session handling, note storage or vault writes.

## Checks

Run `cargo test -p gossypium_html` for the typed node regressions and compiler tests against `fixtures/shared`. Run `cargo bench -p gossypium_html --bench render` for Criterion throughput over a prebuilt 4,096-paragraph document. The timed loop renders the whole site, including the search script, and excludes Markdown compilation.

The browser regression test uses Node.js 22 or later, Chrome or Chromium and a matching ChromeDriver on the path. Set `CHROME_BIN` or `CHROMEDRIVER` for nonstandard locations. CI uses the browsers and drivers on the [Ubuntu 24.04 runner](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md#browsers-and-drivers). The test starts its own loopback servers, edits a temporary vault copy and opens a second publication from disk. It uses a fresh browser profile and needs no npm packages.

```sh
cargo build --locked -p gossypium_cli
node --test crates/gossypium_html/tests/browser.mjs
```
