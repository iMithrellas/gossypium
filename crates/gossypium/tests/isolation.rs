#![cfg(feature = "compiler")]

use gossypium::{Compiler, Files, Profile, plain_text};

fn vault() -> Files {
    [
        ("Guide.md", r#"---
publish: true
id: guide
title: Guide
tags: [observatory, optics]
private: NEVER_EXPORT_RAW
detail: {author: "An editor", source: "[[HIDDEN_PICK|sketch]]"}
---
# A visitor's guide

See [[HIDDEN_PICK|the drawing]], [the other plan](Private/HIDDEN_PICK.md "HIDDEN_TITLE") and [[HIDDEN_NICK|our sketch]].

![[Private/HIDDEN_PICK]]

![[Map#Ground floor]]

:::only public staff
The gallery is open.
:::only staff
## HIDDEN_CONTROL
![[HIDDEN_MOVIE.mp4]]
{{item:HIDDEN_ID}}
[[HIDDEN_PICK]]
:::
:::
"#),
        ("Map.md", r#"---
publish: true
id: map
---
# Street map

## Ground floor

![[floor.png|250]]

:::only staff
### HIDDEN_FLOOR
HIDDEN_MESSAGE
![[unlisted.png]]
[[HIDDEN_PICK]]
:::
"#),
        ("Private/HIDDEN_PICK.md", r#"---
publish: true
visibility: staff
id: HIDDEN_ID
title: HIDDEN_TITLE
aliases: [HIDDEN_NICK]
tags: [HIDDEN_TAG]
---
# HIDDEN_BODY

HIDDEN_PROSE [[Guide]]

![[HIDDEN_MOVIE.mp4]]
"#),
        ("forever.md", "---\npublish: false\nvisibility: staff\n---\n# NEVER_PUBLISH\n![[never.jpg]]"),
        ("never.jpg", "NEVER_MEDIA"),
        ("floor.png", "public asset"),
        ("HIDDEN_MOVIE.mp4", "HIDDEN_ASSET"),
        ("unlisted.png", "HIDDEN_IMAGE"),
        ("orphan.png", "NEVER_ORPHAN"),
    ].into_iter().map(|(name, body)| (name.to_owned(), body.as_bytes().to_vec())).collect()
}

fn visible() -> Profile {
    Profile {
        export_metadata: vec!["tags".into(), "detail".into()],
        ..Profile::default()
    }
}

#[test]
fn no_hidden_bytes_anywhere_in_the_manifest_bodies_paths_or_assets() {
    let source = vault();
    let mut compiler = Compiler::new(visible());
    let build = compiler.compile_sources(&source).unwrap();
    assert!(build.diagnostics.is_empty(), "{:?}", build.diagnostics);
    assert_eq!(build.bundle.manifest.documents.len(), 2);
    assert_eq!(build.assets.len(), 1);
    let doc = &build.bundle.documents["guide"];
    assert_eq!(doc.metadata.len(), 1);
    assert!(plain_text(&doc.nodes).contains("the drawing, the other plan and our sketch"));
    assert!(build.bundle.manifest.search("hidden").is_empty());
    assert!(build.bundle.manifest.backlinks("guide").is_empty());
    assert_eq!(build.bundle.manifest.links["guide"].len(), 1);
    let public = build.bundle_files().unwrap();
    for (name, bytes) in &public {
        let combined = format!("{name} {}", String::from_utf8_lossy(bytes)).to_ascii_lowercase();
        for token in ["hidden", "never", "private/", "staff", "unlisted"] {
            assert!(
                !combined.contains(token),
                "leaked {token} into {name}: {combined}"
            );
        }
    }

    let staff = Compiler::new(Profile {
        levels: vec!["staff".into(), "public".into()],
        ..visible()
    })
    .compile_sources(&source)
    .unwrap();
    assert!(staff.diagnostics.is_empty(), "{:?}", staff.diagnostics);
    assert_eq!(staff.bundle.manifest.documents.len(), 3);
    assert_eq!(staff.assets.len(), 3);
    assert_eq!(staff.bundle.manifest.backlinks("guide").len(), 1);
    assert!(!staff.bundle.manifest.search("hidden").is_empty());
    for bytes in staff.bundle_files().unwrap().values() {
        assert!(!String::from_utf8_lossy(bytes).contains("NEVER"));
    }
    assert_eq!(
        public,
        compiler
            .compile_sources(&source)
            .unwrap()
            .bundle_files()
            .unwrap()
    );
}

#[test]
fn changing_only_hidden_material_cannot_change_public_artifacts() {
    let mut source = vault();
    let mut compiler = Compiler::new(visible());
    let original = compiler
        .compile_sources(&source)
        .unwrap()
        .bundle_files()
        .unwrap();
    for bytes in source.values_mut() {
        let updated = String::from_utf8_lossy(bytes)
            .replace(
                "HIDDEN_MESSAGE",
                "ALTERED\n## A hidden heading\n![[never.jpg]]",
            )
            .replace("HIDDEN_PROSE", "A different hidden entry")
            .replace("HIDDEN_ASSET", "ALTERED VIDEO");
        *bytes = updated.into_bytes();
    }
    let changed = compiler
        .compile_sources(&source)
        .unwrap()
        .bundle_files()
        .unwrap();
    assert_eq!(original, changed);
}

#[test]
fn removing_publication_recomputes_embeds_backlinks_and_asset_closure() {
    let mut source = vault();
    let mut compiler = Compiler::new(visible());
    let old = compiler.compile_sources(&source).unwrap();
    assert_eq!(old.assets.len(), 1);
    source.insert(
        "Map.md".into(),
        b"---\npublish: false\n---\n# HIDDEN".to_vec(),
    );
    let new = compiler.compile_sources(&source).unwrap();
    assert_eq!(new.stats.parsed, 1);
    assert!(new.assets.is_empty());
    assert!(new.bundle.manifest.assets.is_empty());
    assert!(new.bundle.manifest.documents["guide"].assets.is_empty());
    assert!(new.bundle.manifest.links["guide"].is_empty());
    assert_eq!(new.bundle.manifest.order, ["guide"]);
    assert!(new.bundle.manifest.search("floor").is_empty());
    assert!(
        new.bundle_files()
            .unwrap()
            .values()
            .all(|bytes| !String::from_utf8_lossy(bytes).contains("HIDDEN"))
    );
}

#[test]
fn comments_and_conditional_blocks_respect_commonmark_literal_boundaries() {
    let body = r#"---
publish: true
id: policy
---
# Public
Visible %% HIDDEN_COMMENT %%tail.
%%
## HIDDEN_HEADING
![[HIDDEN_PICK]]
%%

`%% inline code %%`

> ```txt
> :::only staff
> An example in a quote.
> :::
> ```

:::only staff
HIDDEN_TEXT
:::

> ```
> Fenced quote ends here.

:::only staff
HIDDEN_AFTER_QUOTE
:::
"#;
    let source = Files::from([("A.md".into(), body.as_bytes().to_vec())]);
    let result = Compiler::default().compile_sources(&source).unwrap();
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let text = plain_text(&result.bundle.documents["policy"].nodes);
    assert!(text.contains("Visible tail.") && text.contains("%% inline code %%"));
    assert!(text.contains("An example in a quote."));
    assert!(!text.contains("HIDDEN"), "{text}");
    assert!(result.bundle.manifest.search("hidden").is_empty());
}

#[test]
fn suppressed_embeds_never_supply_titles_outlines_anchors_or_metadata() {
    let source = Files::from([
        (
            "Guide.md".into(),
            br#"---
publish: true
id: guide
extra: "This %% HIDDEN_COMMENT %% is visible"
detail: { "[[HIDDEN_KEY]]": "A name" }
---
# Guide ![[Private/HIDDEN_PICK]]

## Reference ![[Private/HIDDEN_PICK]]

## About [[Private/HIDDEN_PICK#HIDDEN_SUBJECT|the project]]

## [[Private/Plan.md#HIDDEN_SUBJECT]]
"#
            .to_vec(),
        ),
        (
            "Private/HIDDEN_PICK.md".into(),
            b"---\npublish: false\n---\n# HIDDEN_BODY".to_vec(),
        ),
        (
            "Private/Plan.md".into(),
            b"---\npublish: true\nvisibility: staff\n---\n# HIDDEN_PLAN".to_vec(),
        ),
    ]);
    let result = Compiler::new(Profile {
        export_metadata: vec!["extra".into(), "detail".into()],
        ..Profile::default()
    })
    .compile_sources(&source)
    .unwrap();
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let summary = &result.bundle.manifest.documents["guide"];
    assert_eq!(summary.title, "Guide");
    assert_eq!(summary.headings[0].id, "reference");
    assert_eq!(summary.headings[1].title, "About the project");
    assert_eq!(summary.headings[2].title, "Plan");
    assert!(result.bundle.documents["guide"].metadata.is_empty());
    for (name, bytes) in result.bundle_files().unwrap() {
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        assert!(
            !text.contains("private") && !text.contains("hidden"),
            "{name} {text}"
        );
    }
}
