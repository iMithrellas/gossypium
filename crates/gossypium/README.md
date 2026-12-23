# Gossypium core

Gossypium compiles a Markdown vault for a chosen audience. It produces semantic nodes, a navigation catalog, a search index and referenced media. It can also read that content in a runtime that has no Markdown or YAML parser.

## Compile from memory

```rust
# #[cfg(feature = "compiler")]
# fn example() -> Result<(), gossypium::Error> {
use gossypium::{Compiler, Files, Profile};

let mut compiler = Compiler::new(Profile::default());
let files = Files::from([
    ("Guide.md".into(), b"---\npublish: true\nid: guide\n---\n# Guide\nVisit [[Dock]].".to_vec()),
    ("Dock.md".into(), b"---\npublish: true\nid: dock\n---\n# Dock\nA harbour.".to_vec()),
]);
let result = compiler.compile_sources(&files)?;
assert!(result.diagnostics.is_empty());
assert_eq!(result.bundle.manifest.search("harb")[0].id, "dock");
assert_eq!(result.bundle.manifest.backlinks("dock")[0].id, "guide");
let generated = result.bundle_files()?;
assert!(generated.contains_key("index.gossypium"));
# Ok(())
# }
# #[cfg(feature = "compiler")]
# example().unwrap();
```

For a directory call `compiler.compile(path)`. Keep the compiler alive and use `compile_if_changed` on subsequent polls. A compiler belongs to one profile. Its cache is private to the process. Reuse unchanged parses across edits and rebuild the visible relationships when the vault changes.

An I/O error prevents compilation. Source findings are returned in `Compilation::diagnostics` with a code, path, one-based line and column, severity and message. Treat `has_errors()` as a failed build. Hosts can also reject warnings for strict link checking. `bundle_files()` refuses a build with errors. Publish its complete output to an isolated directory and keep the last successful snapshot on failure.

## Extend the syntax

```rust
# #[cfg(feature = "compiler")]
# fn example() -> Result<(), gossypium::Error> {
use gossypium::{Compiler, Semantic, Files, plain_text};

let mut compiler = Compiler::default();
compiler.register_syntax("<<", ">>", |name| Some(Semantic::new("term", name)))?;
compiler.register_node("term", |name| {
    let name = name.trim();
    if name.is_empty() { Err("give the term a name".into()) }
    else { Ok(name.to_lowercase()) }
})?;
let files = Files::from([("Entry.md".into(),
    b"---\npublish: true\nid: topic\n---\nSee <<Tide>> and {{term:QUAY}}.".to_vec())]);
let build = compiler.compile_sources(&files)?;
assert_eq!(plain_text(&build.bundle.documents["topic"].nodes), "See tide and quay.");
# Ok(())
# }
# #[cfg(feature = "compiler")]
# example().unwrap();
```

The built-in `{{name:value}}` form is available to every host. A validator can canonicalize a payload or report an author error. Unknown names pass through as `Node::Custom`. A decoder registered with `register_syntax` operates on inline text, outside code spans and fenced code. Delimiters should survive Markdown parsing as one text run. The two backends decide how to render and interact with this data. Keep domain types in your application.

Use `{{term:quay|the old quay}}` or return `Semantic::new("term", "quay").with_fallback("the old quay")` from a decoder to supply readable text. The validator and application binding receive the payload. Previews, full-text search and renderers without a matching extension use the fallback. Both strings are part of the published node.

## Read without compiling

Use `gossypium = { version = "0.1", default-features = false }` for a parser-free runtime once the package is published. A workspace member or a Git consumer can use the same feature setting.

```no_run
use gossypium::{Manifest, Document, MANIFEST_PATH, document_path};
let root = std::path::Path::new("dist/game");
let manifest = Manifest::from_bytes(&std::fs::read(root.join(MANIFEST_PATH))?)?;
if let Some(page) = manifest.search("sword").first() {
    let bytes = std::fs::read(root.join(document_path(&page.id)))?;
    let document = Document::from_bytes(&bytes)?;
    assert_eq!(document.id, page.id);
    manifest.check_document(&document)?;
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Bundle::load` is the eager alternative. Media stays separate in either case. See the repository's `docs/bundle.md` for the version 1 contract.
