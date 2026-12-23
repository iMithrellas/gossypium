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
fn v1_custom_elements_keep_their_payload_with_or_without_readable_text() {
    let doc = Document::from_bytes(
        br#"{
        "version":1,"id":"atlas","metadata":{},"nodes":[
            {"kind":"custom","name":"term","value":"Bay"},
            {"kind":"text","text":" and "},
            {"kind":"custom","name":"term","value":"port_13","fallback":"Harbour"}
        ]
    }"#,
    )
    .unwrap();
    assert_eq!(plain_text(&doc.nodes), "Bay and Harbour");
    let encoded = serde_json::to_value(&doc).unwrap();
    assert!(encoded["nodes"][0].get("fallback").is_none());
    assert_eq!(encoded["nodes"][2]["value"], "port_13");
    assert_eq!(encoded["nodes"][2]["fallback"], "Harbour");
}

#[test]
fn search_entries_must_belong_to_visible_documents_and_carry_weight() {
    let mut index: serde_json::Value = serde_json::from_slice(INDEX).unwrap();
    for postings in [
        serde_json::json!({}),
        serde_json::json!({"atlas": 0}),
        serde_json::json!({"atlas": 1, "removed": 2}),
    ] {
        index["search"]["orphan"] = postings;
        let bytes = serde_json::to_vec(&index).unwrap();
        assert!(Manifest::from_bytes(&bytes).is_err());
        let unchecked: Manifest = serde_json::from_slice(&bytes).unwrap();
        assert!(unchecked.validate().is_err());
    }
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

#[test]
fn writing_a_bundle_requires_matching_catalog_bodies_and_dependencies() {
    use gossypium::{LinkTarget, MediaKind};
    let mut book = Bundle {
        manifest: Manifest::from_bytes(INDEX).unwrap(),
        documents: [("atlas".into(), Document::from_bytes(ATLAS).unwrap())].into(),
    };
    assert!(book.files().is_ok());
    let mut other = book.documents["atlas"].clone();
    other.id = "private".into();
    book.documents.insert(other.id.clone(), other);
    assert!(book.files().is_err(), "unlisted body was included");
    book.documents.remove("private");
    let path = "assets/plate.png".to_string();
    book.manifest.assets.insert(path.clone(), MediaKind::Image);
    assert!(book.files().is_err(), "unreferenced asset was included");
    book.manifest
        .documents
        .get_mut("atlas")
        .unwrap()
        .assets
        .push(path.clone());
    assert!(book.files().is_err(), "body has no reference to this asset");
    book.documents
        .get_mut("atlas")
        .unwrap()
        .nodes
        .push(Node::Link {
            target: LinkTarget::Asset { path },
            title: "Illustration".into(),
            lore: false,
            children: vec![],
        });
    assert!(book.files().is_ok());
    book.documents
        .get_mut("atlas")
        .unwrap()
        .nodes
        .push(Node::Transclusion {
            document: "private".into(),
            heading: None,
            children: vec![],
        });
    assert!(book.files().is_err(), "unlisted embed was included");
    book.documents.clear();
    assert!(book.files().is_err(), "missing body was ignored");
}

#[test]
fn remote_destinations_obey_one_policy_across_readers() {
    use gossypium::is_external_url;
    for url in [
        "https://",
        "mailto:",
        "https:///empty",
        "https://#fragment",
        "https://\\bad",
        "/local",
        "javascript:void(0)",
        "http://host/line\nbreak",
    ] {
        assert!(!is_external_url(url, true), "{url:?}");
    }
    assert!(is_external_url("HTTPS://host/guide?q=hello", false));
    assert!(is_external_url("mailto:editor@example.org", true));
    assert!(!is_external_url("mailto:editor@example.org", false));
}
