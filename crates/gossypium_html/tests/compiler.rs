//! Exercise the real compiler boundary, including the same mixed vault as the
//! other backends. Inspect every emitted file, including the lazy search index.

use std::{collections::BTreeMap, path::Path};

use gossypium::{Compiler, Files, Profile, SearchIndex};
use gossypium_html::{Renderer, Theme, escape_html};
use serde_json::Value;

fn file<'a>(files: &'a Files, path: &str) -> &'a str {
    std::str::from_utf8(&files[path]).unwrap()
}

fn search(files: &Files) -> (SearchIndex, BTreeMap<String, Value>) {
    let literal = file(files, "static/search.js")
        .strip_prefix("document.currentScript.searchIndex = JSON.parse(")
        .unwrap()
        .trim_end()
        .strip_suffix(");")
        .unwrap();
    let data: String = serde_json::from_str(literal).unwrap();
    serde_json::from_str(&data).unwrap()
}

fn assert_absent(files: &Files, tokens: &[&str]) {
    for path in files.keys() {
        let data = file(files, path).to_lowercase();
        for token in tokens {
            assert!(!data.contains(token), "{token:?} leaked into {path}");
        }
    }
}

#[test]
fn shared_vault_connects_story_to_lore_and_back() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared");
    let result = Compiler::new(Profile::default()).compile(root).unwrap();
    assert!(!result.has_errors(), "{:?}", result.diagnostics);

    let mut renderer = Renderer::new(Theme::default());
    let plain = renderer.render_site(&result.bundle, false).unwrap();
    assert!(
        file(&plain, "chapters/arrival/index.html").contains("A small steel sword lay beside it.")
    );
    assert_absent(&plain, &["steel_sword"]);
    renderer.register_node("item", |name| format!("<mark>{}</mark>", escape_html(name)));
    let files = renderer.render_site(&result.bundle, false).unwrap();
    assert!(files.keys().all(|key| !key.starts_with('/')));
    assert!(file(&files, "index.html").contains("The Foundry"));
    assert!(file(&files, "chapters/index.html").contains(r#"href="/chapters/arrival""#));
    assert!(file(&files, "wiki/index.html").contains(r#"href="/wiki/anvil""#));
    let arrival = file(&files, "chapters/arrival/index.html");
    for expected in [
        r#"data-document-id="arrival""#,
        r#"href="/wiki/anvil""#,
        r#"class="lore-link""#,
        "old forge",
        "warm.<br>",
        "<mark>steel_sword</mark>",
        "<summary",
        "The visitor",
        "<strong>iron</strong>",
        r#"class="embed""#,
        "a pair of tongs",
        "Begin with a copper wire.",
        r##"href="#g:note-1-craft" role="doc-noteref">[craft]</a>"##,
        r#"id="g:note-1-craft""#,
        r#"id="g:embed-1-tools""#,
    ] {
        assert!(arrival.contains(expected), "missing {expected}");
    }
    // Hover data describes the entire target. Only the cited section and
    // its footnotes should appear in the embedded article.
    assert!(!arrival.contains("<p>Oil the base"));
    let anvil = file(&files, "wiki/anvil/index.html");
    let heading = &result.bundle.manifest.documents["anvil"].headings[0].id;
    assert!(anvil.contains(&format!(r#"id="{heading}""#)));
    assert!(anvil.contains(&format!(r##"href="#{heading}""##)));
    assert!(arrival.contains(&format!(r#"href="/wiki/anvil#{heading}""#)));
    assert!(anvil.contains("<thead>") && anvil.contains("<tbody>"));
    assert!(anvil.contains(r#"class="right""#));
    assert!(anvil.contains(r#"role="doc-noteref""#));
    assert!(anvil.contains(r#"role="doc-footnote""#));
    assert!(anvil.contains("Linked from"));
    // Both an embed and an ordinary link contribute just one backlink.
    assert_eq!(anvil.matches(r#"href="/chapters/arrival""#).count(), 1);
    let (index, pages) = search(&files);
    assert_eq!(index, result.bundle.manifest.search);
    assert_eq!(pages.len(), 2);
    assert_eq!(pages["anvil"]["title"], "The Anvil");
    assert!(index.query("hammer tongs").contains(&"anvil"));
    assert_absent(&files, &["hidden_", "/wiki/private", "/_events/content"]);
}

#[test]
fn public_render_after_internal_render_is_a_complete_new_snapshot() {
    let long_text = "A page of ordinary text. ".repeat(120);
    let sources = BTreeMap::from([
        ("Story/Start.md".into(), format!(
            "---\npublish: true\nid: start\nextra: qzmetadata\n---\n# Start\n\n{long_text}Wintergreen.\n\n[[Store|a shop]]\n\n![[Store]]\n\n:::only internal\nqzconditional\n:::\n"
        ).into_bytes()),
        ("Wiki/Store.md".into(), b"---\npublish: true\nid: qzidentifier\naudience: editors\n---\n# qztitle\n\nqzbody\n".to_vec()),
        ("Wiki/Unpublished.md".into(), b"---\npublish: false\n---\n# qzunpublished\n".to_vec()),
    ]);
    let profile = Profile {
        export_metadata: vec!["extra".into()],
        ..Profile::default()
    };
    let internal = Compiler::new(Profile {
        levels: vec!["public".into(), "internal".into()],
        ..profile.clone()
    })
    .compile_sources(&sources)
    .unwrap();
    let public = Compiler::new(Profile {
        exclude: BTreeMap::from([("audience".into(), vec!["editors".into()])]),
        ..profile
    })
    .compile_sources(&sources)
    .unwrap();
    assert!(!internal.has_errors(), "{:?}", internal.diagnostics);
    assert!(!public.has_errors(), "{:?}", public.diagnostics);

    let renderer = Renderer::new(Theme::default());
    let private_files = renderer.render_site(&internal.bundle, false).unwrap();
    let story = file(&private_files, "chapters/start/index.html");
    assert!(story.contains("qzconditional"));
    assert!(story.contains("qzbody"));
    assert!(
        search(&private_files)
            .0
            .query("qztitle")
            .contains(&"qzidentifier")
    );
    assert_absent(&private_files, &["qzunpublished", "qzmetadata"]);

    let public_files = renderer.render_site(&public.bundle, false).unwrap();
    assert_absent(
        &public_files,
        &[
            "qzidentifier",
            "qztitle",
            "qzbody",
            "qzmetadata",
            "qzconditional",
            "qzunpublished",
            "/wiki/store",
        ],
    );
    assert!(!public_files.contains_key("wiki/store/index.html"));
    assert!(file(&public_files, "chapters/start/index.html").contains("a shop"));
    let (index, pages) = search(&public_files);
    assert_eq!(pages.len(), 1);
    assert!(
        !pages["start"]["preview"]
            .as_str()
            .unwrap()
            .contains("Wintergreen")
    );
    assert_eq!(index.query("WINTERG"), ["start"]);
    assert_eq!(
        public_files,
        renderer.render_site(&public.bundle, false).unwrap()
    );
}
