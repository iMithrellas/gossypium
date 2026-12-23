use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use gossypium::{Bundle, MANIFEST_PATH};
use tempfile::tempdir;

fn cli(cwd: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gossypium"));
    command
        .current_dir(cwd)
        .env_remove("GOSSYPIUM_CONTENT_DIR")
        .env_remove("GOSSYPIUM_STRICT_LINKS");
    command
}

fn run(command: &mut Command, success: bool) -> Output {
    let output = command.output().unwrap();
    assert_eq!(output.status.success(), success, "{command:?}: {output:?}");
    output
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

// Include file names, rendered HTML, search scripts, bundles and raw media.
fn snapshot(root: &Path) -> String {
    let mut data = String::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        data.push_str(&path.file_name().unwrap().to_string_lossy());
        if path.is_dir() {
            data.push_str(&snapshot(&path));
        } else {
            data.push_str(&String::from_utf8_lossy(&fs::read(path).unwrap()));
        }
    }
    data
}

#[test]
fn init_validate_build_and_compile_are_real_commands() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    run(cli(cwd).args(["init", "book"]), true);
    let book = cwd.join("book");
    let chapter = book.join("content/Story/Welcome.md");
    let original = fs::read(&chapter).unwrap();
    run(cli(&book).args(["validate", "--strict"]), true);
    assert!(!book.join("dist").exists());

    run(cli(&book).arg("build"), true);
    let dist = book.join("dist/public");
    let html = fs::read_to_string(dist.join("chapters/welcome/index.html")).unwrap();
    assert!(html.contains("Welcome") && html.contains("beacon"));
    assert!(!html.contains("/_events/content"));
    assert!(dist.join("wiki/lighthouse/index.html").is_file());
    assert!(!dist.join(MANIFEST_PATH).exists());

    run(cli(&book).arg("compile"), true);
    let bundle = Bundle::load(&dist).unwrap();
    assert_eq!(bundle.documents.len(), 2);
    assert!(bundle.documents.contains_key("welcome"));
    assert!(!dist.join("chapters").exists());
    assert!(!dist.join("index.html").exists());
    assert!(!dist.join("static").exists());

    run(cli(&book).args(["build", "--format", "both"]), true);
    assert!(dist.join("index.html").is_file());
    assert_eq!(Bundle::load(&dist).unwrap(), bundle);
    assert_eq!(fs::read(&chapter).unwrap(), original);

    write(&book, "gossypium.toml", "# authored\n");
    run(cli(&book).arg("init"), false);
    assert_eq!(
        fs::read_to_string(book.join("gossypium.toml")).unwrap(),
        "# authored\n"
    );
    write(cwd, "existing/content/note.md", "Authored");
    run(
        cli(cwd).args(["init", "--config", "existing/custom.toml"]),
        true,
    );
    assert_eq!(snapshot(&cwd.join("existing/content")), "note.mdAuthored");
}

#[test]
fn starter_profiles_publish_side_by_side_from_one_vault() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    run(cli(root).arg("init"), true);
    write(
        root,
        "content/Wiki/Gate.md",
        "---\npublish: true\nvisibility: game\nid: gate\n---\n# Hidden gate\nGame-only detail.",
    );
    for profile in ["game", "wiki", "novel", "public"] {
        run(
            cli(root).args(["build", "--profile", profile, "--strict"]),
            true,
        );
    }
    let dist = root.join("dist");
    for profile in ["public", "novel", "wiki", "game"] {
        let output = dist.join(profile);
        let home = fs::read_to_string(output.join("index.html")).unwrap();
        let layout = if matches!(profile, "game" | "wiki") {
            "wiki"
        } else {
            "reader"
        };
        assert!(home.contains(&format!("data-layout=\"{layout}\"")));
        assert_eq!(output.join(MANIFEST_PATH).is_file(), profile == "game");
        assert_eq!(
            snapshot(&output).contains("Game-only detail"),
            profile == "game"
        );
    }
    let book = Bundle::load(dist.join("game")).unwrap();
    assert_eq!(book.documents.len(), 3);
    assert_eq!(book.documents["lighthouse"].metadata["type"], "wiki");
}

#[test]
fn shared_fixture_is_published_without_private_bytes() {
    let dir = tempdir().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared");
    run(
        cli(dir.path())
            .args(["build", "--format", "both", "--content"])
            .arg(fixture),
        true,
    );
    let dist = dir.path().join("dist");
    let bundle = Bundle::load(&dist).unwrap();
    assert_eq!(bundle.documents.len(), 2);
    assert!(bundle.documents.contains_key("anvil"));
    let html = fs::read_to_string(dist.join("chapters/arrival/index.html")).unwrap();
    assert!(html.contains("old forge"));
    assert!(html.contains("a pair of tongs"));
    assert!(!snapshot(&dist).to_lowercase().contains("hidden_"));
}

#[test]
fn game_profile_and_public_replacement_share_no_stale_bodies_assets_or_search_data() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    let project = cwd.join("examples/game");
    // Run the documented TOML example, including its profile-specific output.
    let readme = include_str!("../README.md");
    let config = readme
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    write(&project, "gossypium.toml", config);
    write(
        &project,
        "content/Wiki/Guide.md",
        r#"---
publish: true
id: guide
type: wiki
tags: [craft]
secret: FORBIDDEN_METADATA
---
# Guide

Read [[Plans|more about plans]].

![[public.png]]

:::only game
FORBIDDEN_SECTION
![[Plans]]
:::
"#,
    );
    write(
        &project,
        "content/Wiki/Plans.md",
        r#"---
publish: true
visibility: game
type: wiki
id: forbidden-document
---
# FORBIDDEN_TITLE

FORBIDDEN_BODY

![[design.png]]
"#,
    );
    write(&project, "content/public.png", "public-bytes");
    write(&project, "content/design.png", "FORBIDDEN_MEDIA");
    write(&project, "content/unused.gif", "UNREFERENCED_MEDIA");
    let config = "examples/game/gossypium.toml";
    run(
        cli(cwd).args([
            "build",
            "--config",
            config,
            "--profile",
            "game",
            "--format",
            "both",
        ]),
        true,
    );
    let dist = project.join("dist/game");
    let game = Bundle::load(&dist).unwrap();
    assert_eq!(game.documents.len(), 2);
    assert_eq!(game.documents["guide"].metadata["tags"][0], "craft");
    assert_eq!(game.manifest.assets.len(), 2);
    let private = snapshot(&dist);
    assert!(private.contains("FORBIDDEN_MEDIA") && private.contains("FORBIDDEN_SECTION"));
    assert!(!private.contains("FORBIDDEN_METADATA") && !private.contains("UNREFERENCED_MEDIA"));
    let html = fs::read_to_string(dist.join("wiki/guide/index.html")).unwrap();
    assert!(html.contains("Foundry"));
    assert!(private.contains("line-height: 1.65"));

    run(
        cli(cwd).args([
            "--config",
            config,
            "build",
            "--profile",
            "public",
            "--format",
            "both",
            "--output",
            "examples/game/dist/game",
        ]),
        true,
    );
    let public = Bundle::load(&dist).unwrap();
    assert_eq!(public.documents.len(), 1);
    assert!(public.documents["guide"].metadata.is_empty());
    assert_eq!(public.manifest.assets.len(), 1);
    assert!(public.manifest.search("forbidden").is_empty());
    assert!(!dist.join("wiki/plans").exists());
    for stale in game
        .manifest
        .assets
        .keys()
        .filter(|key| !public.manifest.assets.contains_key(*key))
    {
        assert!(!dist.join(stale).exists());
    }
    let bytes = snapshot(&dist).to_lowercase();
    assert!(bytes.contains("public-bytes") && bytes.contains("more about plans"));
    assert!(!bytes.contains("forbidden") && !bytes.contains("unreferenced"));
}

#[test]
fn profile_overrides_are_independent_and_flags_beat_environment_and_toml() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    write(
        cwd,
        "project/config.toml",
        r#"
content = "absent"
output = "other"
profile = "reference"
format = "html"
strict = true

[site]
title = "Read me"
lore = true

[profiles.reference]
content = "notes"
output = "publication"
format = "both"
require_publish = false
include = { type = ["wiki"] }
exclude = { tags = ["obsolete"] }
export_metadata = ["type"]
strict = false

[profiles.reference.site]
layout = "wiki"
lore = false
"#,
    );
    write(
        cwd,
        "project/notes/Entry.md",
        "---\nid: entry\ntype: wiki\n---\n# Entry\n[[Broken]]",
    );
    write(
        cwd,
        "project/notes/Old.md",
        "---\ntype: wiki\ntags: [obsolete]\n---\n# Old",
    );
    write(
        cwd,
        "project/notes/Chapter.md",
        "---\ntype: chapter\n---\n# Chapter",
    );
    write(
        cwd,
        "project/notes/Hidden.md",
        "---\npublish: false\ntype: wiki\n---\n# Hidden",
    );
    run(
        cli(cwd).args(["--config", "project/config.toml", "build"]),
        true,
    );
    let dist = cwd.join("project/publication");
    let bundle = Bundle::load(&dist).unwrap();
    assert_eq!(bundle.documents.len(), 1);
    assert_eq!(bundle.documents["entry"].metadata["type"], "wiki");
    let html = fs::read_to_string(dist.join("wiki/entry/index.html")).unwrap();
    assert!(html.contains("Read me"));
    assert!(html.contains("data-layout=\"wiki\""));
    assert!(!html.contains("toggle-lore"));

    write(
        cwd,
        "env/Env.md",
        "---\npublish: true\nid: env\ntype: wiki\n---\n# Env",
    );
    write(
        cwd,
        "cli/Cli.md",
        "---\npublish: true\nid: cli\ntype: wiki\n---\n# CLI",
    );
    for (flag, expected) in [(false, "env"), (true, "cli")] {
        let mut command = cli(cwd);
        command.env("GOSSYPIUM_CONTENT_DIR", "env").args([
            "compile",
            "--config",
            "project/config.toml",
            "--output",
            "out",
        ]);
        if flag {
            command.args(["--content", "cli"]);
        }
        run(&mut command, true);
        let bundle = Bundle::load(cwd.join("out")).unwrap();
        assert_eq!(bundle.documents.len(), 1);
        assert!(bundle.documents.contains_key(expected));
    }
}

#[test]
fn diagnostics_reach_stderr_and_failures_preserve_the_last_build() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    write(
        cwd,
        "content/Wiki/Note.md",
        "---\npublish: true\n---\n# First\n",
    );
    run(cli(cwd).arg("build"), true);
    let path = cwd.join("dist/wiki/note/index.html");
    let original = fs::read(&path).unwrap();
    write(
        cwd,
        "content/Wiki/Note.md",
        "---\npublish: true\n---\n# Second\n\n[[Absent]]",
    );
    let warning = run(cli(cwd).arg("validate"), true);
    let warning = String::from_utf8_lossy(&warning.stderr);
    assert!(
        warning.contains("Wiki/Note.md:6:") && warning.contains("Warning"),
        "{warning}"
    );
    run(cli(cwd).args(["build", "--strict"]), false);
    run(
        cli(cwd).arg("validate").env("GOSSYPIUM_STRICT_LINKS", "1"),
        false,
    );
    run(
        cli(cwd)
            .args(["validate", "--strict=false"])
            .env("GOSSYPIUM_STRICT_LINKS", "1"),
        true,
    );
    assert_eq!(fs::read(&path).unwrap(), original);

    write(
        cwd,
        "content/Wiki/Note.md",
        "---\npublish: true\n---\n:::only public\nUnterminated",
    );
    let error = run(cli(cwd).arg("build"), false);
    let error = String::from_utf8_lossy(&error.stderr);
    assert!(
        error.contains("Wiki/Note.md:4:") && error.contains("Error"),
        "{error}"
    );
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(!cwd.join("dist/index.gossypium").exists());
}

#[test]
fn explicit_missing_config_unknown_profile_typos_and_invalid_layout_fail_closed() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    write(cwd, "content/Note.md", "---\npublish: true\n---\n# Note");
    run(cli(cwd).args(["build", "--config", "missing.toml"]), false);
    run(cli(cwd).args(["build", "--profile", "misspelling"]), false);
    for toml in [
        "publsh = true",
        "[site]\nlayout = 'unknown'",
        "[site]\nloer = false",
        "[profiles.public]\nlevel = ['internal']",
        "[profiles.writers]\nrequire_publish = 'false'",
    ] {
        write(cwd, "gossypium.toml", toml);
        run(cli(cwd).arg("build"), false);
    }
    assert!(!cwd.join("dist").exists());
}

#[test]
fn output_cannot_replace_or_contaminate_the_vault_or_unowned_files() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    let source = "---\npublish: true\n---\n# Original";
    write(cwd, "vault/content/Note.md", source);
    write(cwd, "docs/manual.txt", "keep this");
    write(cwd, "misleading/.gossypium-output", "incorrect");
    for output in [
        ".",
        "vault",
        "vault/content",
        "vault/content/subdir/site",
        "docs",
        "docs/manual.txt",
        "misleading",
    ] {
        run(
            cli(cwd).args(["build", "--content", "vault/content", "--output", output]),
            false,
        );
    }
    assert!(!cwd.join("vault/content/subdir").exists());
    assert_eq!(
        fs::read_to_string(cwd.join("vault/content/Note.md")).unwrap(),
        source
    );
    assert_eq!(snapshot(&cwd.join("docs")), "manual.txtkeep this");

    fs::create_dir(cwd.join("published")).unwrap();
    run(
        cli(cwd).args([
            "build",
            "--content",
            "vault/content",
            "--output",
            "published",
        ]),
        true,
    );
    run(
        cli(cwd).args([
            "build",
            "--content",
            "vault/content",
            "--output",
            "published/nested",
        ]),
        false,
    );
    assert!(!cwd.join("published/nested").exists());
}

#[cfg(unix)]
#[test]
fn symlink_destinations_and_marker_aliases_are_never_followed() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    write(
        cwd,
        "content/Note.md",
        "---\npublish: true\n---\n# Original",
    );
    write(cwd, "elsewhere/notes", "untouched");
    run(cli(cwd).arg("build"), true);
    symlink("dist", cwd.join("out-link")).unwrap();
    symlink("content", cwd.join("vault-link")).unwrap();
    symlink(
        "../dist/.gossypium-output",
        cwd.join("elsewhere/.gossypium-output"),
    )
    .unwrap();
    for output in ["out-link", "vault-link/site", "elsewhere"] {
        run(cli(cwd).args(["build", "--output", output]), false);
    }
    assert!(!cwd.join("content/site").exists());
    assert!(cwd.join("out-link").is_symlink());

    // A symlink added to a previous generated tree must be unlinked without
    // touching its target when the directory is retired.
    symlink("../elsewhere", cwd.join("dist/unexpected")).unwrap();
    run(cli(cwd).arg("build"), true);
    assert!(!cwd.join("dist/unexpected").is_symlink());
    assert_eq!(
        fs::read_to_string(cwd.join("elsewhere/notes")).unwrap(),
        "untouched"
    );
}

#[test]
fn serve_validates_before_binding_and_reports_the_selected_address() {
    let dir = tempdir().unwrap();
    let cwd = dir.path();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied = listener.local_addr().unwrap().to_string();
    write(cwd, "vault/Note.md", "---\npublish: true\n---\n[[Missing]]");
    write(
        cwd,
        "gossypium.toml",
        "addr = 'invalid'\ncontent = 'absent'",
    );
    let result = run(
        cli(cwd).args(["serve", "vault", "--strict", "--addr", &occupied]),
        false,
    );
    assert!(String::from_utf8_lossy(&result.stderr).contains("Warning"));
    let result = run(
        cli(cwd).args([
            "serve",
            "--content",
            "vault",
            "--no-reload",
            "--addr",
            &occupied,
        ]),
        false,
    );
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("cannot listen") && error.contains(&occupied),
        "{error}"
    );
    assert!(!cwd.join("dist").exists());
}
