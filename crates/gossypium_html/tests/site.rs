use gossypium::{
    Alignment, BUNDLE_VERSION, Bundle, Document, DocumentInfo, Files, Heading, LinkTarget,
    MediaKind, Node, Relation, RelationKind, Section, plain_text,
};
use gossypium_html::{Renderer, Theme, escape_html};

fn text(value: &str) -> Node {
    Node::Text { text: value.into() }
}

fn add(bundle: &mut Bundle, id: &str, section: Section, groups: &[&str], nodes: Vec<Node>) {
    let title = format!("Title {id}");
    let info = DocumentInfo {
        id: id.into(),
        title: title.clone(),
        slug: id.into(),
        section,
        groups: groups.iter().map(|s| (*s).into()).collect(),
        order: 0,
        preview: format!("Preview {id}"),
        headings: vec![],
        assets: vec![],
    };
    bundle.manifest.order.push(id.into());
    bundle
        .manifest
        .search
        .insert(id, &title, &plain_text(&nodes));
    bundle.manifest.documents.insert(id.into(), info);
    bundle.documents.insert(
        id.into(),
        Document {
            version: BUNDLE_VERSION,
            id: id.into(),
            metadata: Default::default(),
            nodes,
        },
    );
}

fn file<'a>(files: &'a Files, path: &str) -> &'a str {
    std::str::from_utf8(&files[path]).unwrap()
}

fn render(bundle: &Bundle) -> Files {
    Renderer::new(Theme::default())
        .render_site(bundle, false)
        .unwrap()
}

fn link(target: LinkTarget, label: &str) -> Node {
    Node::Link {
        target,
        title: "A \"title\"".into(),
        lore: true,
        children: vec![text(label)],
    }
}

fn media(source: &str, media: MediaKind) -> Node {
    Node::Media {
        source: source.into(),
        media,
        alt: "A <sketch>".into(),
        title: "A \"title\"".into(),
        width: Some(140),
        height: Some(90),
    }
}

#[test]
fn empty_indexes_and_live_reload_are_independent() {
    let bundle = Bundle::default();
    let files = render(&bundle);
    assert!(file(&files, "index.html").contains("No chapters"));
    assert!(file(&files, "wiki/index.html").contains("No wiki entries"));
    assert!(file(&files, "index.html").contains(r#"href="static/app.css""#));
    assert!(file(&files, "chapters/index.html").contains(r#"src="../static/app.js""#));
    for path in files.keys() {
        let data = file(&files, path);
        assert!(!data.contains("/_events/content"));
        assert!(!data.contains("https://"));
        assert!(!data.contains("/notes"));
    }
    let live = Renderer::new(Theme::default())
        .render_site(&bundle, true)
        .unwrap();
    for path in ["index.html", "chapters/index.html", "wiki/index.html"] {
        let page = file(&live, path);
        assert!(page.contains(r#"new EventSource("/_events/content")"#));
        assert!(page.contains(r#"addEventListener("reload""#));
    }
}

#[test]
fn interleaved_groups_share_an_index_branch_without_reordering_the_pager() {
    let mut bundle = Bundle::default();
    add(
        &mut bundle,
        "z",
        Section::Chapter,
        &["Dawn", "Harbor"],
        vec![],
    );
    add(
        &mut bundle,
        "tide",
        Section::Wiki,
        &["Sea", "Harbor"],
        vec![],
    );
    add(&mut bundle, "a", Section::Chapter, &["Dusk"], vec![]);
    add(
        &mut bundle,
        "b",
        Section::Chapter,
        &["Dawn", "Harbor"],
        vec![],
    );
    for from in ["z", "a", "tide"] {
        bundle.manifest.links.insert(
            from.into(),
            [RelationKind::Link, RelationKind::Embed]
                .map(|kind| Relation {
                    target: "tide".into(),
                    kind,
                })
                .to_vec(),
        );
    }
    let files = render(&bundle);
    let list = file(&files, "chapters/index.html");
    assert_eq!(list.matches("Dawn").count(), 1);
    assert_eq!(list.matches("Harbor").count(), 1);
    assert!(list.find("Title z").unwrap() < list.find("Title b").unwrap());
    assert!(!list.contains("Title tide"));
    let first = file(&files, "chapters/z/index.html");
    assert!(first.contains(r#"href="/chapters#g:group-1">Dawn"#));
    assert!(first.contains(r#"href="/chapters#g:group-2">Harbor"#));
    assert!(!first.contains(r#"rel="prev""#));
    let middle = file(&files, "chapters/a/index.html");
    assert!(middle.contains(r#"rel="prev" href="/chapters/z""#));
    assert!(middle.contains(r#"rel="next" href="/chapters/b""#));
    let wiki = file(&files, "wiki/tide/index.html");
    assert_eq!(wiki.matches(r#"href="/chapters/z""#).count(), 1);
    assert_eq!(wiki.matches(r#"href="/chapters/a""#).count(), 1);
    assert!(wiki.find("Title z").unwrap() < wiki.find("Title a").unwrap());
    assert!(!wiki.contains(r#"href="/wiki/tide""#));
    assert!(!wiki.contains(r#"class="pager""#));
}

#[test]
fn custom_layout_can_wrap_a_page_and_use_published_metadata() {
    use gossypium_html::Page;
    let mut bundle = Bundle::default();
    add(&mut bundle, "harbour", Section::Wiki, &[], vec![]);
    bundle
        .documents
        .get_mut("harbour")
        .unwrap()
        .metadata
        .insert("category".into(), "Fish & ships".into());
    let mut renderer = Renderer::new(Theme::default());
    renderer.set_layout(|page, body| match page {
        Page::Index(_) => format!("<p>Directory</p>{body}"),
        Page::Document { document, .. } => format!(
            "<section><h2>{}</h2>{body}</section>",
            escape_html(document.metadata["category"].as_str().unwrap())
        ),
    });
    let files = renderer.render_site(&bundle, true).unwrap();
    assert!(file(&files, "index.html").contains("<p>Directory</p><section"));
    let article = file(&files, "wiki/harbour/index.html");
    assert!(article.contains("<section><h2>Fish &amp; ships</h2><article"));
    assert!(article.contains("/_events/content"));
    assert!(article.contains(r#"href="/chapters" hidden"#));
    assert!(article.contains(r#"href="../../static/cotton.svg""#));
}

#[test]
fn theme_layout_extensions_and_lore_are_host_options() {
    let mut bundle = Bundle::default();
    add(
        &mut bundle,
        "one",
        Section::Chapter,
        &[],
        vec![
            link(
                LinkTarget::Document {
                    id: "two".into(),
                    heading: None,
                },
                "Two",
            ),
            Node::Custom {
                name: "key".into(),
                value: "<Enter>".into(),
                fallback: Some("Press <Return> & wait".into()),
            },
            Node::Custom {
                name: "raw".into(),
                value: "<script>bad()</script>".into(),
                fallback: None,
            },
        ],
    );
    add(&mut bundle, "two", Section::Wiki, &[], vec![]);
    let normal = render(&bundle);
    let one = file(&normal, "chapters/one/index.html");
    assert!(one.contains(r#"aria-keyshortcuts="L""#));
    assert!(one.contains(r#"class="lore-link""#));
    assert!(one.contains(r#"data-preview="Preview two""#));
    assert!(one.contains(r#"src="../../static/app.js""#));
    assert!(one.contains("Press &lt;Return&gt; &amp; wait"));
    assert!(!one.contains("&lt;Enter&gt;"));

    let css = ":root { --measure: 36rem; }";
    let mut renderer = Renderer::new(Theme {
        title: "Paper & <Ink>".into(),
        layout: "wiki".into(),
        css: css.into(),
        lore: false,
    });
    renderer.register_node("key", |_| "old renderer".into());
    renderer.register_node("key", |value| format!("<kbd>{}</kbd>", escape_html(value)));
    let files = renderer.render_site(&bundle, false).unwrap();
    assert!(file(&files, "static/app.css").ends_with(css));
    assert!(file(&files, "index.html").contains("Title two"));
    let one = file(&files, "chapters/one/index.html");
    assert!(one.contains(r#"data-layout="wiki""#));
    assert!(one.contains("Paper &amp; &lt;Ink&gt;"));
    assert!(one.contains("<kbd>&lt;Enter&gt;</kbd>"));
    assert!(one.contains("&lt;script&gt;bad()&lt;/script&gt;"));
    assert!(one.contains(r#"href="/wiki/two""#));
    assert!(!one.contains("lore-link") && !one.contains("toggle-lore"));
    assert!(!one.contains("old renderer"));
}

#[test]
fn only_safe_urls_and_catalogued_media_reach_attributes() {
    let mut bundle = Bundle::default();
    let mut nodes = vec![
        link(
            LinkTarget::External {
                url: "https://example.test/x?a=1&b=\"hi\"".into(),
            },
            "A & B",
        ),
        link(
            LinkTarget::External {
                url: "mailto:a@example.test".into(),
            },
            "Mail",
        ),
        link(
            LinkTarget::Document {
                id: "missing".into(),
                heading: None,
            },
            "Plain alias",
        ),
        link(
            LinkTarget::Asset {
                path: "assets/good.png".into(),
            },
            "Download",
        ),
        media("assets/good.png", MediaKind::Image),
        media("https://example.test/loop.gif", MediaKind::AnimatedImage),
        media("assets/music.ogg", MediaKind::Audio),
        media("assets/clip.mp4", MediaKind::Video),
    ];
    for url in [
        "javascript:alert(1)",
        "data:text/html,unsafe",
        "//example.test",
        "ht\ntps://example.test",
        "https://\\example.test",
        "file:///etc/hosts",
    ] {
        nodes.push(link(LinkTarget::External { url: url.into() }, "Safe label"));
        nodes.push(media(url, MediaKind::Image));
    }
    for path in ["../other.png", "assets/../other.png", "assets/absent.png"] {
        nodes.push(link(LinkTarget::Asset { path: path.into() }, "Fallback"));
        nodes.push(media(path, MediaKind::Image));
    }
    add(&mut bundle, "one", Section::Chapter, &[], nodes);
    for (path, kind) in [
        ("assets/good.png", MediaKind::Image),
        ("assets/music.ogg", MediaKind::Audio),
        ("assets/clip.mp4", MediaKind::Video),
    ] {
        bundle
            .manifest
            .documents
            .get_mut("one")
            .unwrap()
            .assets
            .push(path.into());
        bundle.manifest.assets.insert(path.into(), kind);
    }
    let files = render(&bundle);
    assert!(!files.keys().any(|key| key.starts_with("assets/")));
    let page = file(&files, "chapters/one/index.html");
    for expected in [
        r#"href="https://example.test/x?a=1&amp;b=&quot;hi&quot;""#,
        r#"title="A &quot;title&quot;""#,
        "A &amp; B",
        r#"href="mailto:a@example.test""#,
        "Plain alias",
        "Safe label",
        "Fallback",
        r#"href="../../assets/good.png""#,
        r#"<img src="../../assets/good.png""#,
        r#"width="140" height="90" alt="A &lt;sketch&gt;""#,
        r#"<img src="https://example.test/loop.gif""#,
        r#"<audio src="../../assets/music.ogg""#,
        r#"<video src="../../assets/clip.mp4""#,
    ] {
        assert!(page.contains(expected), "missing {expected}");
    }
    for forbidden in [
        "javascript:",
        "data:text/",
        "file:///",
        "other.png",
        "absent.png",
        "missing",
    ] {
        assert!(!page.contains(forbidden), "unsafe target {forbidden}");
    }
    assert_eq!(page.matches("<img ").count(), 2);
    assert_eq!(page.matches("controls preload=").count(), 2);

    // A bad body URL gets plain text, but an invalid inventory must stop
    // publication before any files can be returned.
    let bad = "assets/../other.png";
    bundle
        .manifest
        .documents
        .get_mut("one")
        .unwrap()
        .assets
        .push(bad.into());
    bundle.manifest.assets.insert(bad.into(), MediaKind::Image);
    assert!(
        Renderer::new(Theme::default())
            .render_site(&bundle, false)
            .is_err()
    );
}

#[test]
fn html_and_url_contexts_stay_separate() {
    let mut bundle = Bundle::default();
    let heading = "épée\"x";
    add(
        &mut bundle,
        "entry",
        Section::Wiki,
        &["<Map>"],
        vec![
            Node::Heading {
                level: 2,
                id: heading.into(),
                children: vec![text("A & B")],
            },
            link(
                LinkTarget::Document {
                    id: "entry".into(),
                    heading: Some(heading.into()),
                },
                "<alias>",
            ),
            text("<iframe src='bad'></iframe>"),
        ],
    );
    let info = bundle.manifest.documents.get_mut("entry").unwrap();
    info.title = "</title><script>1</script>".into();
    info.preview = "\" onmouseover=\"bad </script>\u{2028}".into();
    info.slug = "kovář".into();
    info.headings.push(Heading {
        level: 2,
        id: heading.into(),
        title: "A & B".into(),
    });
    let files = render(&bundle);
    let page = file(&files, "wiki/kovář/index.html");
    assert!(page.contains("&lt;/title&gt;&lt;script&gt;1&lt;/script&gt;"));
    assert!(page.contains("&lt;Map&gt;"));
    assert!(page.contains("&lt;iframe src=&#39;bad&#39;&gt;"));
    assert!(page.contains(r#"id="épée&quot;x">A &amp; B"#));
    assert!(page.contains(r##"href="#%C3%A9p%C3%A9e%22x""##));
    assert!(page.contains(r#"href="/wiki/kov%C3%A1%C5%99#%C3%A9p%C3%A9e%22x""#));
    assert!(page.contains("&lt;alias&gt;"));
    assert!(!page.contains(r#"" onmouseover=""#));
    assert!(!file(&files, "static/search.js").contains("</script>"));
    assert_eq!(escape_html("a\0<&>'\""), "a�&lt;&amp;&gt;&#39;&quot;");
}

#[test]
fn embedded_copies_have_local_headings_and_footnotes() {
    let mut bundle = Bundle::default();
    let nodes = vec![
        Node::Heading {
            level: 3,
            id: "intro".into(),
            children: vec![text("Intro")],
        },
        Node::FootnoteReference { name: "a".into() },
        Node::FootnoteReference { name: "a".into() },
        Node::Footnote {
            name: "a".into(),
            children: vec![text("note")],
        },
    ];
    add(&mut bundle, "source", Section::Wiki, &[], nodes.clone());
    let embed = Node::Transclusion {
        document: "source".into(),
        heading: None,
        children: nodes.clone(),
    };
    let mut host = nodes;
    host.push(Node::Paragraph {
        children: vec![
            text("Before"),
            Node::Break { hard: false },
            embed.clone(),
            embed,
            Node::Break { hard: false },
            text("After"),
        ],
    });
    add(&mut bundle, "host", Section::Chapter, &[], host);
    let files = render(&bundle);
    let page = file(&files, "chapters/host/index.html");
    assert!(page.contains("<p>Before</p><aside"));
    assert!(page.contains("</aside><p>After</p>"));
    assert_eq!(page.matches(r#"id="intro""#).count(), 1);
    for n in 1..=2 {
        assert!(page.contains(&format!(r#"id="g:embed-{n}-intro""#)));
    }
    for n in 0..=2 {
        assert_eq!(page.matches(&format!(r#"id="g:ref-{n}-a""#)).count(), 1);
        assert_eq!(
            page.matches(&format!(r##"href="#g:note-{n}-a""##)).count(),
            2
        );
        assert_eq!(page.matches(&format!(r#"id="g:note-{n}-a""#)).count(), 1);
    }
}

#[test]
fn typography_tasks_callouts_and_table_alignment_are_semantic() {
    let mut bundle = Bundle::default();
    let cells = || {
        ["left", "center", "right", "plain"]
            .map(|s| Node::TableCell {
                children: vec![text(s)],
            })
            .to_vec()
    };
    add(
        &mut bundle,
        "one",
        Section::Wiki,
        &[],
        vec![
            Node::Quote {
                children: vec![Node::Paragraph {
                    children: vec![
                        Node::Emphasis {
                            children: vec![text("a")],
                        },
                        Node::Break { hard: false },
                        Node::Strikethrough {
                            children: vec![text("b")],
                        },
                        Node::Break { hard: true },
                        Node::Code { text: "<c>".into() },
                    ],
                }],
            },
            Node::Rule,
            Node::CodeBlock {
                language: "rust extra".into(),
                text: "a && b".into(),
            },
            Node::List {
                start: Some(3),
                children: vec![Node::Item {
                    children: vec![text("Third")],
                }],
            },
            Node::List {
                start: None,
                children: vec![Node::Item {
                    children: vec![Node::TaskMarker { checked: true }, text("Done")],
                }],
            },
            Node::Callout {
                label: "tip".into(),
                title: "A & B".into(),
                fold: None,
                children: vec![text("Body")],
            },
            Node::Callout {
                label: "note".into(),
                title: "Open".into(),
                fold: Some(true),
                children: vec![text("Here")],
            },
            Node::Callout {
                label: "note".into(),
                title: "Closed".into(),
                fold: Some(false),
                children: vec![],
            },
            Node::Table {
                alignments: vec![
                    Alignment::Left,
                    Alignment::Center,
                    Alignment::Right,
                    Alignment::None,
                ],
                children: vec![
                    Node::TableHead { children: cells() },
                    Node::TableRow { children: cells() },
                ],
            },
        ],
    );
    let files = render(&bundle);
    let page = file(&files, "wiki/one/index.html");
    for expected in [
        "<blockquote><p><em>a</em><br>\n<del>b</del><br>\n<code>&lt;c&gt;</code></p></blockquote><hr>",
        r#"<pre><code class="language-rust">a &amp;&amp; b</code></pre>"#,
        r#"<ol start="3"><li>Third</li></ol><ul><li><input type="checkbox""#,
        "disabled checked> Done",
        r#"<aside class="callout" data-callout="tip"><p class="callout-title">A &amp; B</p>"#,
        r#"<details class="callout" data-callout="note" open><summary"#,
        r#"<details class="callout" data-callout="note"><summary"#,
        r#"<thead><tr><th scope="col" class="left">left</th>"#,
        r#"<td class="center">center</td><td class="right">right</td><td>plain</td>"#,
    ] {
        assert!(page.contains(expected), "missing {expected}");
    }
}

#[test]
fn unlisted_bodies_missing_transclusions_and_metadata_are_not_published() {
    let mut bundle = Bundle::default();
    add(&mut bundle, "visible", Section::Chapter, &[], vec![]);
    let visible = bundle.documents.get_mut("visible").unwrap();
    visible
        .metadata
        .insert("extra".into(), "unlisted-metadata".into());
    visible.nodes = vec![
        link(
            LinkTarget::Document {
                id: "unlisted".into(),
                heading: None,
            },
            "an authored alias",
        ),
        Node::Transclusion {
            document: "unlisted".into(),
            heading: None,
            children: vec![text("unlisted-embed")],
        },
    ];
    bundle.documents.insert(
        "unlisted".into(),
        Document {
            version: BUNDLE_VERSION,
            id: "unlisted".into(),
            metadata: Default::default(),
            nodes: vec![text("unlisted-body")],
        },
    );
    let files = render(&bundle);
    for path in files.keys() {
        assert!(!path.contains("unlisted"));
        assert!(!file(&files, path).contains("unlisted"));
    }
    assert!(file(&files, "chapters/visible/index.html").contains("an authored alias"));
}

#[test]
fn stale_search_terms_cannot_escape_through_the_static_script() {
    let mut bundle = Bundle::default();
    add(&mut bundle, "visible", Section::Wiki, &[], vec![]);
    add(
        &mut bundle,
        "draft",
        Section::Wiki,
        &[],
        vec![text("private term")],
    );
    // Drop the draft and accidentally retain the old profile's search index.
    bundle.manifest.order.pop();
    bundle.manifest.documents.remove("draft");
    bundle.documents.remove("draft");
    let renderer = Renderer::new(Theme::default());
    for live in [false, true] {
        let error = renderer.render_site(&bundle, live).unwrap_err();
        assert!(error.contains("search index"), "{error}");
    }
}

#[test]
fn invalid_output_paths_partial_bundles_and_unknown_layouts_fail() {
    let mut bundle = Bundle::default();
    add(&mut bundle, "one", Section::Wiki, &[], vec![]);
    add(&mut bundle, "two", Section::Wiki, &[], vec![]);
    let renderer = Renderer::new(Theme::default());
    for slug in ["", "../secrets", "/foo", "a\\b", "a%2fb", "one"] {
        bundle.manifest.documents.get_mut("two").unwrap().slug = slug.into();
        assert!(renderer.render_site(&bundle, false).is_err(), "{slug}");
    }
    bundle.manifest.documents.get_mut("two").unwrap().slug = "two".into();
    let invalid = Renderer::new(Theme {
        layout: "bad".into(),
        ..Theme::default()
    });
    assert!(invalid.render_site(&bundle, false).is_err());
    bundle.manifest.version += 1;
    assert!(renderer.render_site(&bundle, false).is_err());
    bundle.manifest.version = BUNDLE_VERSION;
    bundle.documents.remove("two");
    assert!(renderer.render_site(&bundle, false).is_err());
}
