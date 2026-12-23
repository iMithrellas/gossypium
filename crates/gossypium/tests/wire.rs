//! Handwritten v1 input, deliberately independent of the current writer and compiler.
use gossypium::{Bundle, Document, MANIFEST_PATH, Manifest, Node, document_path, plain_text};

const INDEX: &[u8] = br#"{
  "version":1,
  "documents":{"atlas":{
    "id":"atlas","title":"Atlas","slug":"atlas","section":"wiki","groups":["Places"],
    "order":1,"preview":"One harbour.","headings":[],"assets":[]
  }},
  "order":["atlas"],"links":{"atlas":[]},"assets":{},
  "search":{"atlas":{"atlas":8},"one":{"atlas":1},"harbour":{"atlas":1}}
}"#;
const ATLAS: &[u8] = br#"{
  "version":1,"id":"atlas","metadata":{"type":"gazetteer"},
  "nodes":[{"kind":"paragraph","children":[{"kind":"text","text":"One harbour."}]}]
}"#;

#[test]
fn load_frozen_v1_without_markdown() {
    let catalog = Manifest::from_bytes(INDEX).unwrap();
    let doc = Document::from_bytes(ATLAS).unwrap();
    assert_eq!(catalog.search("harb")[0].id, doc.id);
    assert_eq!(doc.metadata["type"], "gazetteer");
    assert_eq!(plain_text(&doc.nodes), "One harbour.");
    assert!(matches!(doc.nodes[0], Node::Paragraph { .. }));
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("documents")).unwrap();
    std::fs::write(root.path().join(MANIFEST_PATH), INDEX).unwrap();
    std::fs::write(root.path().join(document_path("atlas")), ATLAS).unwrap();
    let loaded = Bundle::load(root.path()).unwrap();
    assert_eq!(loaded.manifest, catalog);
    assert_eq!(loaded.documents["atlas"], doc);
}

#[test]
fn body_filename_must_match_declared_id() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("documents")).unwrap();
    std::fs::write(root.path().join(MANIFEST_PATH), INDEX).unwrap();
    let changed = String::from_utf8_lossy(ATLAS).replace("atlas", "other");
    std::fs::write(root.path().join(document_path("atlas")), changed).unwrap();
    assert!(Bundle::load(root.path()).is_err());
}
