# Authoring a vault

Start with UTF-8 Markdown in a directory of your choice. Files can live in nested folders. The engine reads `.md` and `.markdown` regardless of extension case. Dot-prefixed entries, including `.obsidian` and `.git`, and symbolic links below the vault root are skipped. A build does not rewrite files, move attachments or generate frontmatter.

## Publishing

```markdown
---
publish: true
id: blacksmithing
title: Blacksmithing
type: profession
visibility: public
tags: [crafting, metallurgy]
skill:
  level: 2
  equipment: [anvil, hammer]
---

Heat the workpiece evenly.

:::only testers editors
A second workbench is available for testing.

:::only editors
Check the new progression curve.
:::
:::
```

The default profile requires the YAML boolean `publish: true` and allows documents with no visibility or with the level `public`. An explicit false always excludes the file. Strings such as `yes`, `on` and `"true"` never enable publication. A profile can set `require_publish = false` for a vault that uses only visibility. **That setting also admits unlabelled files** unless you require a metadata field. For a visibility-only vault you can set `include = { visibility = ["public"] }` as well. Choose the root carefully.

Place the opening marker on the first line and the closing `---` or `...` at the start of its line. Indented markers inside YAML block scalars stay in that field. Built-in top-level keys (`publish`, `visibility`, `title`, `type`, `id`, `alias`, `aliases`, `arc`, `order` and `chapter`) are case-insensitive. Declare each once. Custom keys retain their spelling.

Levels are author-defined strings with exact, case-sensitive matches. They have no implicit rank or inheritance. A visibility list or an `:::only` line matches if any listed level is enabled. Separate names with spaces or commas. Nested sections must satisfy all enclosing conditions. Put each directive on a line by itself. End a region with `:::`. A missing delimiter prevents publication. Obsidian `%% comments %%` stay out of artifacts. Within Markdown code spans and fenced code, those markers are examples and are displayed literally.

```toml
content = "vault"
profile = "guide"

[profiles.guide]
output = "dist/guide"
levels = ["public"]
include = { type = ["profession", "tool"] }
exclude = { tags = ["obsolete"] }
export_metadata = ["tags", "skill.level"]

[profiles.playtest]
output = "dist/playtest"
levels = ["public", "testers"]
format = "both"
```

Every `include` key must match. Any `exclude` match removes the document. Values in TOML are lists of strings. Scalar YAML numbers and booleans compare by their textual representation. For an array property, any member can match. Use dotted names for nested fields. A literal key with that name wins over a nested path.

### What gets distributed

A profile is a compilation boundary. Only pages and regions selected by that profile enter the renderer, search, preview, backlink and transclusion data. A file in the media directory alone does not make it public. A visible reference to an attachment publishes its bytes, including any embedded file metadata. Keep private media out of visible links. A file shared by a public page and a hidden page is still public.

- The title, group names, slug, ID, selected heading labels and reading order are navigational data. Choose public values for these fields in published pages. Write `title` and `arc` as plain text. Only allowlisted extra fields travel in `metadata`. The compiler drops publication controls, aliases and values containing recognized inline reference, comment or conditional syntax, including in nested object keys.
- An excluded destination becomes plain text with the label supplied by the author. A bare wiki link preserves the authored name. Use `[[Secret note|the old building]]` to control what the reader sees. An unlabelled hidden embed produces no body. Do not write unannounced spoilers in visible labels, titles, code samples or custom payloads.
- Lore mode is a reading preference. It changes the appearance and interaction of links already present in the page. Put spoilers behind a profile. Serve the intended output directory only. Keep the GM directory, raw vault and local validation logs off the player host.
- The development server keeps its last successful site after a bad edit. To withdraw material, publish a valid new snapshot or stop serving the old one.

## Navigation

An initial H1 supplies the page title. Otherwise the compiler tries the YAML title and then title-cases the filename slug. An explicit ASCII `id` using letters, digits, underscores or hyphens survives a rename. Without one, the relative vault path determines the ID. Keep IDs unique.

Folders named `Story`, `Chapter` and `Chapters` at the root create chapters. So does `type: chapter`. Other documents are wiki pages, with a top-level `Wiki` folder treated as the wiki root if present. Subdirectories become navigation groups. The first chapter group names the arc and can be overridden with `arc`. Ordering is by section, group path, numeric `order` (or `chapter`), title and ID. Number arc folders with fixed-width prefixes for an explicit sequence. Use `order: 1`, `order: 2` and so on inside an arc.

## Links, embeds and media

| Source | Meaning |
| --- | --- |
| `[[Town Hall]]` | Resolve a file, page title, ID or frontmatter alias |
| `[[Town Hall#Hours\|opening times]]` | Link to a named heading with an explicit label |
| `[[#Directions]]` | Jump within the current page |
| `[[/Wiki/Places/Town Hall]]` | Use a path from the vault root |
| `[Harbour](../Places/Old%20Harbour.md)` | Follow a relative Markdown destination |
| `![[Town Hall]]` | Include the visible document body |
| `![[Town Hall#Hours]]` | Include the heading and following content up to the next peer or higher heading |
| `![[floor-plan.png\|460x240]]` | Size a local image in pixels |
| `![A recording](audio/guide.ogg)` | Embed local audio |
| `![[lesson.webm]]` | Embed local video |

Inside a wiki link the delimiter is a literal pipe. Within a Markdown table escape the delimiter according to Markdown table rules. Explicit relative paths start with `./` or `../`. Vault-absolute paths start with `/`. Prefer a full path when two folders contain the same name. Duplicate heading anchors acquire suffixes starting with `-2`. A section embed includes referenced footnotes even when their definitions appear below the next heading. A cycle of embeds is a compilation error. Use an ordinary link for the return edge.

Supported local types include PNG, JPEG, GIF, APNG, WebP, AVIF, BMP, ICO, TIFF, MP3, Ogg audio, WAV, FLAC, M4A, Opus, AAC, MP4, M4V, OGV, WebM and MOV. Decoding depends on the renderer and enabled codecs. HTTP(S) links and media references remain external. Email links use `mailto:`. The compiler never fetches remote files.

## Markdown and extensions

Headings, quotes, lists, emphasis, links and code use CommonMark. Tables, strikethrough, task lists, footnotes and autolinks are enabled. Inline HTML and HTML blocks are rendered as text. Use a typed extension and a trusted renderer for custom widgets.

```markdown
> [!tip]- Unlock the side gate
> Pull the **blue** chain, then wait for the bell.

> [!warning]+ Falling rocks
> Stay on the marked path.

A diagram of the lock is available in {{scene:gate}}.
```

A callout without a sign stays expanded. A minus starts collapsed, a plus starts open. The type can be custom. `{{name:value}}` becomes a semantic node. Register validators and other inline delimiters in the [core API](../crates/gossypium/README.md). Code spans and code blocks stay literal. The browser and Bevy integrations can interpret the same element differently.

### Text for readers without a game

Give an element an optional plain-text label after the first pipe. For example, an author can write the same line for the web and the live encyclopedia.

```markdown
Equip {{item:steel_sword|Steel Sword}}. It deals {{stat:steel_sword.damage|18}} damage.
```

The website shows “Equip Steel Sword. It deals 18 damage.” The game receives `steel_sword` and `steel_sword.damage` and can replace the labels with interactive, current values. The static label also supplies searchable text and hover previews. A reader without a label or a custom renderer uses the payload. Keep both the label and payload suitable for the audience. The bundle contains both. Use a single run of plain text inside the braces and escape the pipe as `\|` in a Markdown table.
