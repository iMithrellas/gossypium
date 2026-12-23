#![cfg(feature = "compiler")]

use std::{collections::BTreeMap, fs, path::Path};

use gossypium::{
    BUNDLE_VERSION, Bundle, Compilation, Compiler, Document, Error, Files, LinkTarget,
    MANIFEST_PATH, Manifest, MediaKind, Node, Profile, RelationKind, Section, Semantic, Severity,
    document_path, plain_text, slug,
};

fn files(entries: &[(&str, &str)]) -> Files {
    entries
        .iter()
        .map(|(key, value)| ((*key).into(), value.as_bytes().to_vec()))
        .collect()
}

fn compile(entries: &[(&str, &str)]) -> Compilation {
    Compiler::default()
        .compile_sources(&files(entries))
        .unwrap()
}

fn published(id: &str, body: &str) -> String {
    format!("---\npublish: true\nid: {id}\n---\n{body}")
}

fn flattened(nodes: &[Node]) -> Vec<&Node> {
    let mut result = vec![];
    for node in nodes {
        result.push(node);
        result.extend(flattened(node.children()));
    }
    result
}

fn assert_clean(output: &Compilation) {
    assert_eq!(output.diagnostics, vec![], "{:#?}", output.diagnostics);
}

#[test]
fn shared_fixture_compiles_and_round_trips_without_vault_access() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared");
    let result = Compiler::default().compile(&root).unwrap();
    assert_clean(&result);
    let manifest = &result.bundle.manifest;
    assert_eq!(manifest.order, ["arrival", "anvil"]);
    assert_eq!(manifest.documents["arrival"].groups, ["The Foundry"]);
    assert_eq!(manifest.documents["arrival"].headings[0].id, "a-visitor");
    assert_eq!(manifest.backlinks("anvil")[0].id, "arrival");
    assert_eq!(manifest.links["arrival"].len(), 2);
    assert_eq!(manifest.links["arrival"][1].kind, RelationKind::Embed);
    assert_eq!(manifest.search("hammer").len(), 2);
    assert!(manifest.search("HIDDEN").is_empty());
    let doc = &result.bundle.documents["arrival"];
    let all = flattened(&doc.nodes);
    assert!(all.iter().any(|node| matches!(node, Node::Callout { fold: Some(false), title, .. } if title == "The visitor")), "{all:?}");
    assert!(all.iter().any(|node| matches!(node, Node::Custom { name, value, fallback: Some(label) } if name == "item" && value == "steel_sword" && label == "steel sword")));
    assert!(all.iter().any(|node| matches!(node, Node::Table { .. })));
    assert!(all.iter().any(|node| matches!(node, Node::Footnote { .. })));
    let output = result.bundle_files().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for (name, bytes) in &output {
        assert!(!String::from_utf8_lossy(bytes).contains("HIDDEN"));
        let path = tmp.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    assert_eq!(Bundle::load(tmp.path()).unwrap(), result.bundle);
    assert_eq!(
        output,
        Compiler::default()
            .compile(root)
            .unwrap()
            .bundle_files()
            .unwrap()
    );
}

#[test]
fn go_legacy_titles_sections_slug_and_visibility() {
    for (input, expected) in [
        ("Calendar System", "calendar-system"),
        ("  A__B -- C  ", "a-b-c"),
        ("Purge of Faith!", "purge-of-faith"),
        ("  ", ""),
        ("Čas Větru", "čas-větru"),
    ] {
        assert_eq!(slug(input), expected);
    }
    let out = compile(&[
        (
            "Story/Arc 01/Intro.md",
            "---\r\npublish: true\r\nid: intro\r\ntitle: Ignored\r\n---\r\n\r\n# Intro\r\n\r\nSee [[Calendar System|the calendar]] and [[Private|the secret]].\r\nSecond line.\r\n",
        ),
        (
            "Wiki/World/Calendar System.md",
            "---\npublish: true\ntype: wiki\nid: calendar\ntitle: Our calendar\n---\n## Seasons\nOn this day.",
        ),
        (
            "chapter/the-arrival.MD",
            &published("second", "A later chapter."),
        ),
        ("Private.md", "---\npublish: false\n---\n# Do not show"),
        ("Scratchpad.md", "# Never published"),
    ]);
    assert_clean(&out);
    let nav = &out.bundle.manifest.documents;
    assert_eq!(nav.len(), 3);
    assert_eq!(nav["intro"].section, Section::Chapter);
    assert_eq!(nav["intro"].title, "Intro");
    assert_eq!(nav["intro"].groups, ["Arc 01"]);
    assert_eq!(nav["calendar"].slug, "calendar-system");
    assert_eq!(nav["calendar"].title, "Our calendar");
    assert_eq!(nav["second"].title, "The Arrival");
    let nodes = &out.bundle.documents["intro"].nodes;
    assert_eq!(
        plain_text(nodes),
        "See the calendar and the secret.\nSecond line."
    );
    assert!(
        flattened(nodes)
            .iter()
            .any(|n| matches!(n, Node::Break { hard: false }))
    );
    assert_eq!(out.bundle.manifest.links["intro"].len(), 1);
    assert_eq!(out.bundle.manifest.links["intro"][0].target, "calendar");
}

#[test]
fn path_alias_relative_markdown_heading_and_qualified_names() {
    let result = compile(&[
        (
            "Home.md",
            &published(
                "home",
                "[[Wiki/West/City#The Docks|wharf]] [[/Wiki/East/City.md]] [[Port]] [[City]]",
            ),
        ),
        (
            "Wiki/West/City.md",
            "---\npublish: true\nid: west\naliases: [Port, Town]\n---\n# West City\n## The Docks\n[[#The Docks]]\n[East](../East/City.md)\n[To map](<./Town%20Map.md>)\n## The Docks",
        ),
        ("Wiki/West/Town Map.md", &published("map", "A map.")),
        ("Wiki/East/City.md", &published("east", "# East City")),
    ]);
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    assert_eq!(result.diagnostics[0].code, "ambiguous-reference");
    let catalog = &result.bundle.manifest;
    assert_ne!(
        catalog.documents["west"].slug,
        catalog.documents["east"].slug
    );
    assert_eq!(catalog.documents["west"].headings[1].id, "the-docks-2");
    assert_eq!(catalog.links["west"].len(), 3);
    assert_eq!(catalog.links["home"].len(), 2);
    assert!(
        flattened(&result.bundle.documents["home"].nodes)
            .iter()
            .any(|n| matches!(n, Node::Link {
        target: LinkTarget::Document { id, heading: Some(anchor) }, lore: true, ..
    } if id == "west" && anchor == "the-docks"))
    );
}

#[test]
fn title_renames_keep_ids_and_explicit_ids_survive_moves() {
    let mut compiler = Compiler::default();
    let one = compiler
        .compile_sources(&files(&[("Entry.md", "---\npublish: true\n---\n# First")]))
        .unwrap();
    let two = compiler
        .compile_sources(&files(&[("Entry.md", "---\npublish: true\n---\n# Second")]))
        .unwrap();
    assert_eq!(one.bundle.manifest.order, two.bundle.manifest.order);
    let moved = compile(&[(
        "Another/Location.md",
        &published("persistent", "# New Title"),
    )]);
    assert!(moved.bundle.documents.contains_key("persistent"));
    let same = compile(&[
        ("A.md", &published("same", "x")),
        ("B.md", &published("same", "y")),
    ]);
    assert!(same.has_errors());
    assert_eq!(same.diagnostics[0].code, "duplicate-id");
    assert!(same.bundle_files().is_err());
}

#[test]
fn media_kinds_dimensions_and_reachable_dependencies() {
    let out = compile(&[
        (
            "Wiki/Detail.md",
            &published(
                "detail",
                "![Frame](../assets/image.png)\n![[motion.gif|180x90]]\n![[voice.ogg]]\n![[/assets/movie.webm]]\n[download](../assets/image.png)",
            ),
        ),
        ("Story/Intro.md", &published("intro", "![[Detail]]")),
        ("assets/image.png", "one"),
        ("assets/motion.gif", "two"),
        ("assets/voice.ogg", "three"),
        ("assets/movie.webm", "four"),
        ("assets/unused.png", "unused"),
    ]);
    assert_clean(&out);
    assert_eq!(out.assets.len(), 4);
    for id in ["intro", "detail"] {
        let doc = &out.bundle.documents[id];
        let media: Vec<_> = flattened(&doc.nodes)
            .into_iter()
            .filter_map(|n| match n {
                Node::Media {
                    media,
                    width,
                    height,
                    ..
                } => Some((*media, *width, *height)),
                _ => None,
            })
            .collect();
        assert_eq!(
            media,
            [
                (MediaKind::Image, None, None),
                (MediaKind::AnimatedImage, Some(180), Some(90)),
                (MediaKind::Audio, None, None),
                (MediaKind::Video, None, None)
            ]
        );
        assert_eq!(out.bundle.manifest.documents[id].assets.len(), 4);
    }
    assert!(
        out.assets
            .keys()
            .all(|p| p.starts_with("assets/") && !p.contains("motion"))
    );
    assert_eq!(out.bundle_files().unwrap().len(), 7);
}

#[test]
fn source_positions_preserve_unicode_and_hidden_lines() {
    let out = compile(&[(
        "Broken.md",
        &published(
            "broken",
            ":::only staff\nomitted\n:::\nŽá 🦀 [[Missing]]\n[[#Absent]]\n[no](../../../outside.md)\n[X](javascript:alert)\n",
        ),
    )]);
    assert_eq!(out.diagnostics.len(), 4, "{:?}", out.diagnostics);
    let d = &out.diagnostics[0];
    assert_eq!(
        (d.path.as_str(), d.line, d.column, d.severity),
        ("Broken.md", 8, 6, Severity::Warning)
    );
    assert!(d.message.contains("Missing"));
    assert_eq!(out.diagnostics[1].code, "missing-heading");
    assert_eq!(out.diagnostics[2].code, "unsafe-url");
    assert_eq!(out.diagnostics[3].code, "unsafe-url");
    assert!(
        !String::from_utf8(out.bundle_files().unwrap()[&document_path("broken")].clone())
            .unwrap()
            .contains("javascript:")
    );
}

#[test]
fn headings_select_subtrees_and_cycles_are_reported() {
    let out = compile(&[
        (
            "Start.md",
            &published("start", "![[Target#Part]]\n\n![[Target#Part]]"),
        ),
        (
            "Target.md",
            &published(
                "target",
                "Unrelated.\n\n## Part\nSelected.\n\n### Sub\nDeeper.\n\n## Other\nNot selected.",
            ),
        ),
    ]);
    assert_clean(&out);
    let nodes = &out.bundle.documents["start"].nodes;
    let text = plain_text(nodes);
    assert_eq!(text.matches("Selected.").count(), 2);
    assert_eq!(text.matches("Deeper.").count(), 2);
    assert!(!text.contains("Unrelated") && !text.contains("Not selected"));
    let anchors: Vec<_> = flattened(nodes)
        .iter()
        .filter_map(|n| match n {
            Node::Heading { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    // Both copies keep the original anchor. Each renderer supplies its
    // own per-copy destinations, without altering the underlying document.
    assert_eq!(anchors, ["part", "sub", "part", "sub"]);
    let cyclic = compile(&[
        ("One.md", &published("one", "![[Two]]")),
        ("Two.md", &published("two", "![[One]]")),
    ]);
    assert!(cyclic.has_errors());
    assert!(
        cyclic
            .diagnostics
            .iter()
            .all(|d| d.code == "transclusion-cycle" && d.line == 5 && d.column == 1)
    );
    assert!(cyclic.bundle_files().is_err());
}

#[test]
fn code_and_fences_are_literal_but_semantic_extensions_can_validate_prose() {
    let mut compiler = Compiler::default();
    compiler
        .register_syntax("<<", ">>", |raw| Some(Semantic::new("term", raw)))
        .unwrap();
    compiler
        .register_node("term", |v| {
            if v.is_empty() {
                Err("empty term".into())
            } else {
                Ok(v.to_uppercase())
            }
        })
        .unwrap();
    let out = compiler.compile_sources(&files(&[("A.md", &published("a", "Use <<steel>> and {{stat:steel_sword.damage}}.\n\n`[[Missing]] {{term:raw}}`\n\n```rust\n:::only internal\n{{term:raw}} [[Missing]]\n:::\n```"))])).unwrap();
    assert_clean(&out);
    let all = flattened(&out.bundle.documents["a"].nodes);
    assert!(
        all.contains(&&Node::Custom {
            name: "term".into(),
            value: "STEEL".into(),
            fallback: None,
        }),
        "{all:?}"
    );
    assert!(all.contains(&&Node::Custom {
        name: "stat".into(),
        value: "steel_sword.damage".into(),
        fallback: None,
    }));
    assert!(all.iter().any(|n| matches!(n, Node::CodeBlock { language, text } if language == "rust" && text.contains(":::only"))));
    let invalid = compiler
        .compile_sources(&files(&[("A.md", &published("a", "abc {{term:}}"))]))
        .unwrap();
    assert_eq!(invalid.diagnostics[0].code, "semantic-node");
    assert_eq!(invalid.diagnostics[0].column, 5);
}

#[test]
fn semantic_labels_supply_titles_search_and_previews_while_preserving_provider_keys() {
    let mut compiler = Compiler::default();
    compiler
        .register_node("gauge", |id| Ok(id.to_uppercase()))
        .unwrap();
    compiler
        .register_syntax("<<", ">>", |id| {
            Some(Semantic::new("term", id).with_fallback("the tower"))
        })
        .unwrap();
    let input = files(&[(
        "Guide.md",
        &published(
            "guide",
            "# **The** {{item:itm301|Bell}}\n\n## {{item:itm301|Bell}} and rope\n\nAt <<loc51>>, the charge is {{gauge:meter2|twelve}}.\n\n:::only staff\n{{item:draftcode|hiddenlabel}}\n:::\n",
        ),
    )]);
    let result = compiler.compile_sources(&input).unwrap();
    assert_clean(&result);
    let info = &result.bundle.manifest.documents["guide"];
    assert_eq!(info.title, "The Bell");
    assert_eq!(info.headings[0].id, "bell-and-rope");
    assert_eq!(
        info.preview,
        "Bell and rope At the tower, the charge is twelve."
    );
    assert_eq!(result.bundle.manifest.search("bell twel tower").len(), 1);
    for key in ["meter2", "itm301", "loc51", "draftcode", "hiddenlabel"] {
        assert!(result.bundle.manifest.search(key).is_empty());
    }
    let body = &result.bundle.documents["guide"];
    assert!(flattened(&body.nodes).iter().any(|node| matches!(node,
        Node::Custom { name, value, fallback: Some(label) }
        if name == "gauge" && value == "METER2" && label == "twelve"
    )));
    let files = result.bundle_files().unwrap();
    assert_eq!(
        Document::from_bytes(&files[&document_path("guide")]).unwrap(),
        *body
    );
    for bytes in files.values() {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("draftcode") && !text.contains("hiddenlabel"));
    }
}

#[test]
fn disk_edits_reuse_parse_cache_relink_and_never_mutate_sources() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let body = published("start", "[[End|finish]]\n![[icon.png]]");
    fs::write(path.join("Start.md"), &body).unwrap();
    fs::write(path.join("icon.png"), b"one").unwrap();
    let mut compiler = Compiler::default();
    let first = compiler.compile(path).unwrap();
    assert_eq!(first.stats.parsed, 1);
    assert_eq!(first.diagnostics.len(), 1);
    assert!(compiler.compile_if_changed(path).unwrap().is_none());
    fs::write(path.join("End.md"), published("end", "Finished")).unwrap();
    let added = compiler.compile_if_changed(path).unwrap().unwrap();
    assert_clean(&added);
    assert_eq!((added.stats.parsed, added.stats.reused), (1, 1));
    assert_eq!(added.bundle.manifest.links["start"].len(), 1);
    fs::write(path.join("icon.png"), b"other").unwrap();
    let media = compiler.compile_if_changed(path).unwrap().unwrap();
    assert_eq!(media.stats.parsed, 0);
    assert_ne!(media.assets, first.assets);
    fs::write(path.join("End.md"), "---\npublish: false\n---\nGone").unwrap();
    let hidden = compiler.compile_if_changed(path).unwrap().unwrap();
    assert_clean(&hidden);
    assert!(hidden.bundle.manifest.links["start"].is_empty());
    assert_eq!(hidden.bundle.manifest.order, ["start"]);
    fs::remove_file(path.join("End.md")).unwrap();
    assert_eq!(
        compiler
            .compile_if_changed(path)
            .unwrap()
            .unwrap()
            .diagnostics
            .len(),
        1
    );
    assert_eq!(fs::read_to_string(path.join("Start.md")).unwrap(), body);
    assert_eq!(fs::read_dir(path).unwrap().count(), 2);
}

#[test]
fn skip_hidden_directories_and_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(".obsidian")).unwrap();
    fs::write(
        root.path().join(".obsidian/A.md"),
        published("private", "Never"),
    )
    .unwrap();
    fs::write(outside.path().join("B.md"), published("outside", "Never")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("B.md"), root.path().join("B.md")).unwrap();
    }
    let result = Compiler::default().compile(root.path()).unwrap();
    assert!(result.bundle.documents.is_empty());
    assert!(
        Compiler::default()
            .compile_sources(&files(&[("../outside.md", "x")]))
            .is_err()
    );
}

#[test]
fn invalid_source_is_a_diagnostic_instead_of_a_partial_publication() {
    for source in [
        "---\npublish: true\n# unclosed",
        "---\nlist: [not closed\n---\n",
        "---\npublish: true\n---\n:::only staff\nnever",
        "---\npublish: true\n---\n:::",
        "---\npublish: true\nid: ../escape\n---\n",
    ] {
        let result = compile(&[("Invalid.md", source)]);
        assert!(result.has_errors(), "{source}");
        assert!(result.bundle_files().is_err());
        assert!(result.diagnostics[0].line >= 1);
    }
}

#[test]
fn readers_reject_new_formats_unsafe_paths_and_inconsistent_links() {
    assert!(matches!(
        Manifest::from_bytes(br#"{"version":42}"#),
        Err(Error::Version(42))
    ));
    assert!(matches!(
        Document::from_bytes(br#"{"version":42}"#),
        Err(Error::Version(42))
    ));
    let mut doc = Document {
        version: BUNDLE_VERSION,
        id: "valid".into(),
        metadata: BTreeMap::new(),
        nodes: vec![Node::Media {
            source: "assets/../../escape.png".into(),
            media: MediaKind::Image,
            alt: "".into(),
            title: "".into(),
            width: None,
            height: None,
        }],
    };
    assert!(Document::from_bytes(&serde_json::to_vec(&doc).unwrap()).is_err());
    doc.nodes.clear();
    doc.id = "../path".into();
    assert!(Document::from_bytes(&serde_json::to_vec(&doc).unwrap()).is_err());
    let mut manifest = Manifest::default();
    manifest.order.push("absent".into());
    assert!(Manifest::from_bytes(&serde_json::to_vec(&manifest).unwrap()).is_err());
    assert!(Manifest::from_bytes(&Bundle::default().files().unwrap()[MANIFEST_PATH]).is_ok());
}

#[test]
fn profile_fields_can_filter_typed_metadata_and_visibility_only_sources() {
    let sources = files(&[
        (
            "Blacksmithing.md",
            "---\ntitle: Blacksmithing\ntype: profession\nvisibility: public\ntags: [crafting, metallurgy]\ncraft:\n  tier: 3\n  active: true\n---\nHeat the ingot.",
        ),
        (
            "Draft.md",
            "---\npublish: false\nvisibility: public\ntype: profession\ncraft: {tier: 3}\n---\nNever",
        ),
        (
            "Obsolete.md",
            "---\nvisibility: public\ntype: profession\ncraft: {tier: 3}\ntags: [retired]\n---\nNever",
        ),
    ]);
    assert!(
        Compiler::default()
            .compile_sources(&sources)
            .unwrap()
            .bundle
            .documents
            .is_empty()
    );
    let profile = Profile {
        require_publish: false,
        include: BTreeMap::from([
            ("type".into(), vec!["profession".into()]),
            ("craft.tier".into(), vec!["3".into()]),
        ]),
        exclude: BTreeMap::from([("tags".into(), vec!["retired".into()])]),
        export_metadata: vec!["tags".into(), "craft".into()],
        ..Profile::default()
    };
    let out = Compiler::new(profile).compile_sources(&sources).unwrap();
    assert_clean(&out);
    assert_eq!(out.bundle.documents.len(), 1);
    let doc = out.bundle.documents.values().next().unwrap();
    assert_eq!(doc.metadata["tags"][1], "metallurgy");
    assert_eq!(doc.metadata["craft"]["tier"], 3);
    assert_eq!(doc.metadata["craft"]["active"], true);
}

#[test]
fn github_flavored_links_lists_and_formatting_remain_semantic() {
    let output = compile(&[(
        "syntax.md",
        &published(
            "syntax",
            "- [x] A ~~short~~ **strong** *test*.\n- [ ] Follow https://example.com/doc, www.example.com or docs@example.com.\n\n[https://example.com](https://other.example.com) `www.literal.test`\n\n> A quote.\n\n---",
        ),
    )]);
    assert_clean(&output);
    let all = flattened(&output.bundle.documents["syntax"].nodes);
    assert!(
        all.iter()
            .any(|n| matches!(n, Node::TaskMarker { checked: true }))
    );
    assert!(
        all.iter()
            .any(|n| matches!(n, Node::TaskMarker { checked: false }))
    );
    assert!(all.iter().any(|n| matches!(n, Node::Strikethrough { .. })));
    assert!(all.iter().any(|n| matches!(n, Node::Strong { .. })));
    assert!(all.iter().any(|n| matches!(n, Node::Emphasis { .. })));
    assert!(all.iter().any(|n| matches!(n, Node::Rule)));
    assert!(all.iter().any(|n| matches!(n, Node::Quote { .. })));
    let urls: Vec<_> = all
        .iter()
        .filter_map(|n| match n {
            Node::Link {
                target: LinkTarget::External { url },
                ..
            } => Some(url.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        urls,
        [
            "https://example.com/doc",
            "http://www.example.com",
            "mailto:docs@example.com",
            "https://other.example.com"
        ]
    );
}

#[test]
fn escaped_pipes_in_obsidian_tables_resolve_links_and_size_embeds() {
    let output = compile(&[
        (
            "Guide.md",
            &published(
                "guide",
                r#"| Place | View |
| --- | --- |
| [[Other#Top\|label]] | ![[map.png\|64x48]] |
"#,
            ),
        ),
        ("Other.md", &published("other", "## Top")),
        ("map.png", "photo"),
    ]);
    assert_clean(&output);
    let nodes = flattened(&output.bundle.documents["guide"].nodes);
    assert!(nodes.iter().any(|node| matches!(node, Node::Link {
        target: LinkTarget::Document { id, heading: Some(heading) }, children, ..
    } if id == "other" && heading == "top" && plain_text(children) == "label")));
    assert!(nodes.iter().any(|node| matches!(
        node,
        Node::Media {
            width: Some(64),
            height: Some(48),
            ..
        }
    )));
}

#[test]
fn section_transclusions_include_referenced_footnotes_from_outside_the_section() {
    let output = compile(&[
        (
            "Guide.md",
            &published("guide", "![[Other#Top]]\n\n![[Other#Top]]"),
        ),
        (
            "Other.md",
            &published(
                "other",
                "## Top\n\nHello.[^a]\n\n## Bottom\n\nNot selected.\n\n[^a]: A detail.[^b]\n\n[^b]: Another detail.\n\n[^c]: Unused.",
            ),
        ),
    ]);
    assert_clean(&output);
    let nodes = &output.bundle.documents["guide"].nodes;
    let text = plain_text(nodes);
    assert_eq!(text.matches("A detail.").count(), 2);
    assert_eq!(text.matches("Another detail.").count(), 2);
    assert!(!text.contains("Not selected") && !text.contains("Unused"));
    assert_eq!(nodes.len(), 2);
    for embed in nodes {
        let all = flattened(embed.children());
        let names = all
            .iter()
            .filter_map(|node| match node {
                Node::Footnote { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(names, ["a", "b"]);
        for node in all {
            if let Node::FootnoteReference { name } = node {
                assert!(names.contains(&name.as_str()));
            }
        }
    }
}

#[test]
fn yaml_value_diagnostics_point_at_the_top_level_field_including_quoted_keys() {
    let source = "---\r\npublish: true\r\nnested:\r\n  id: valid\r\n'id': bad/id\r\n---\r\n# Title";
    let out = compile(&[("Entry.md", source)]);
    let error = &out.diagnostics[0];
    assert_eq!(
        (error.code, error.line, error.column),
        ("document-id", 5, 7)
    );
    let out = compile(&[
        ("A.md", &published("same", "x")),
        ("B.md", &source.replace("bad/id", "same")),
    ]);
    let error = &out.diagnostics[0];
    assert_eq!(
        (error.code, error.line, error.column),
        ("duplicate-id", 5, 7)
    );
    let out = compile(&[(
        "Entry.md",
        "---\npublish: true\ntags: [ok]\narc: '[[hidden]]'\n---\nTitle",
    )]);
    let error = &out.diagnostics[0];
    assert_eq!(
        (error.code, error.line, error.column),
        ("navigation-metadata", 4, 6)
    );
}

#[test]
fn comment_removal_preserves_source_columns_for_following_diagnostics() {
    let line = "Čaj %%猫%% / %%first%%%%second%% [[Missing]]";
    let tail = "第二行 %% [[Another missing]]";
    let body = format!(":::only staff\nHidden\n:::\n{line}\n\nAn %%editor's note\n{tail}");
    let out = compile(&[("Entry.md", &published("entry", &body))]);
    assert_eq!(out.diagnostics.len(), 2, "{:?}", out.diagnostics);
    for (diagnostic, (row, source)) in out.diagnostics.iter().zip([(8, line), (11, tail)]) {
        let (prefix, _) = source.split_once("[[").unwrap();
        assert_eq!(diagnostic.code, "missing-reference");
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (row, prefix.chars().count() + 1)
        );
    }
    let out = compile(&[("Entry.md", &published("entry", "Čaj %%unfinished"))]);
    let diagnostic = &out.diagnostics[0];
    assert_eq!(
        (diagnostic.code, diagnostic.line, diagnostic.column),
        ("comment", 5, 5)
    );
}
