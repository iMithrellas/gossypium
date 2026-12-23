# Compiled content format, version 1

A bundle is a directory. The root file is `index.gossypium`. Decode it as UTF-8 JSON. For each requested ID, resolve `documents/<id>.gdoc` relative to the same directory. Media paths are also relative to this root. An application can pack these entries in an archive or mount them through a Bevy asset source while preserving the keys.

Every JSON entry has a numeric `version`. Readers must reject unsupported versions before interpreting the rest. Incompatible representation changes or new required fields will need a new version. Unknown additional object properties may be ignored within version 1. Unknown application node names use the existing `custom` variant, so they do not require a new version. Each profile is self-contained. No source directory, renderer, compiler, profile file or local diagnostics are needed at runtime.

## Manifest

```json
{
  "version": 1,
  "documents": {
    "atlas": {
      "id": "atlas", "title": "Atlas", "slug": "atlas",
      "section": "wiki", "groups": ["Places"], "order": 1,
      "preview": "One harbour.", "headings": [], "assets": []
    }
  },
  "order": ["atlas"],
  "links": {"atlas": []},
  "assets": {},
  "search": {"atlas": {"atlas": 8}, "one": {"atlas": 1}, "harbour": {"atlas": 1}}
}
```

- `documents` maps an ID to a summary. IDs contain 1 to 128 ASCII letters, digits, hyphens or underscores. The publisher can supply an `id` to keep it stable across moves. Otherwise the compiler takes the first 24 hex digits of BLAKE3 of the UTF-8 vault-relative path with forward slashes and prefixes them with `doc-`.
- `section` is `chapter` or `wiki`. `groups` lists parent labels from the root to the leaf. The first chapter group names the arc. `slug` is the URL component and can differ from the ID. `order` in a summary is a signed integer. Top-level `order` is the complete array of IDs in reading order. Renderers should use the array.
- `preview` is plain text from the visible body. Each entry in `headings` has a one-based `level`, `id` and `title`. The leading H1, when used as the page title, is absent from the body and outline.
- `links` maps source IDs to deduplicated objects with `target` and `kind`. Kinds are `link` and `embed`. These are direct relationships. Reverse the edges to obtain backlinks. The same source can have both kinds pointing to one target.
- `assets` maps published file keys to `image`, `animated_image`, `audio` or `video`. Keys take the form `assets/<blake3-hex>.<lowercase-extension>`. A document summary lists its own required keys including transcluded dependencies. Remote HTTP media remain URLs and have no local entry.
- `search` maps lowercased alphanumeric terms to maps of document ID and positive weight. A title occurrence adds eight and a body occurrence adds one. Query distinct term prefixes, intersect their postings and rank by total weight, breaking ties by document ID. The catalog contains no entire source bodies.

## Document

```json
{
  "version": 1,
  "id": "atlas",
  "metadata": {"type": "gazetteer"},
  "nodes": [
    {"kind": "paragraph", "children": [
      {"kind": "text", "text": "One harbour."}
    ]}
  ]
}
```

`metadata` contains the profile's explicitly exported JSON-compatible values. `nodes` and all `children` arrays are ordered. Every node has a `kind`. Optional fields are present as JSON null when absent, except for `custom.fallback`, which may be omitted. Text is plain Unicode. Escape it in HTML and render it as text in native UI.

| Kinds | Additional fields |
| --- | --- |
| `text`, `code` | `text` |
| `code_block` | `language`, `text` |
| `paragraph`, `emphasis`, `strong`, `strikethrough`, `quote`, `item`, `table_head`, `table_row`, `table_cell` | `children` |
| `heading` | `level`, `id`, `children` |
| `list` | `start` as first ordered number or null for unordered, `children` |
| `task_marker` | `checked` boolean |
| `table` | `alignments` array of `none`, `left`, `center` or `right`, then `children` containing a header and rows |
| `callout` | `label`, `title`, `fold` as null for fixed, true for initially open or false for initially closed, `children` |
| `footnote`, `footnote_reference` | `name` and, for definitions only, `children` |
| `break` | `hard` boolean |
| `rule` | No other fields |
| `link` | `target` object, `title`, `lore` boolean, `children` |
| `media` | `source`, `media` using a catalog kind, `alt`, `title`, nullable integer `width` and `height` |
| `transclusion` | `document` ID, nullable `heading` anchor, `children` containing the expanded snapshot |
| `custom` | `name` and `value` strings interpreted by the host, plus optional plain text `fallback` |

For `{"kind":"custom","name":"stat","value":"engine.speed","fallback":"30"}`, a data provider looks up `engine.speed`. Generic renderers, previews and indexing use “30”. With no fallback, they use the value. The optional field is additive in version 1.

A link's target is one of `{"kind":"document","id":"atlas","heading":null}`, `{"kind":"external","url":"https://example.org"}` or `{"kind":"asset","path":"assets/…"}`. Never use a document ID as an arbitrary path. Loaders validate IDs, relative media paths and supported URL schemes. The host should also decide whether to fetch remote media or open external links.

Each `transclusion` establishes a new local scope for headings and footnotes. Its children retain the source's heading IDs and note names, including when a section is copied twice. Give each copy distinct UI destinations while showing the original labels. A footnote reference jumps within its copy. Ordinary document links still open the target document.

## Verification

Use `Manifest::validate` to check a catalog assembled in memory. Both the manifest decoder and the HTML renderer call it. Every term needs at least one posting, and every posting must have a positive weight and refer to a document listed in the catalog.

Use `Manifest::from_bytes` for the index, then `Document::from_bytes` and `manifest.check_document(&document)` for each requested body. Compare the body's ID with the requested ID. The catalog check verifies that linked and embedded IDs exist and that the document's local attachments match its summary. The eager `Bundle::load` performs these checks for every file. The native reader repeats the check when the catalog changes.

`Bundle::files` rejects extra or missing bodies, unlisted destinations and inconsistent asset inventories. `Compilation::bundle_files` also requires the media file keys to match the catalog exactly. These checks detect inconsistent output. They cannot establish who produced the files or whether two otherwise compatible revisions belong together. Distribute complete snapshots from a trusted source.

The [frozen reader test](../crates/gossypium/tests/wire.rs) uses the example above with the compiler feature disabled. The [engine tests](../crates/gossypium/tests/engine.rs) compile and reload a whole vault and compare results. Use `cargo test -p gossypium --no-default-features --test wire` to exercise the runtime alone.
