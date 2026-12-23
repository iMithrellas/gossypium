#![cfg(feature = "compiler")]

use gossypium::{Compiler, Profile};
use std::path::Path;

#[test]
fn the_three_example_vaults_work_without_special_resolvers() {
    for (vault, levels, ids) in [
        (
            "game",
            &["public", "game"][..],
            &["handbook", "steel-sword", "repair"][..],
        ),
        (
            "game",
            &["public", "game", "testing"],
            &["handbook", "steel-sword", "repair", "balance-notes"],
        ),
        (
            "novel",
            &["public"],
            &["bell", "envelope", "windows", "quay", "island"],
        ),
        (
            "campaign",
            &["players"],
            &["salt-stair", "sella", "brine-gate", "steps"],
        ),
        (
            "campaign",
            &["gm", "players"],
            &[
                "salt-stair",
                "sella",
                "brine-gate",
                "steps",
                "keepers-bargain",
            ],
        ),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(vault)
            .join("content");
        let out = Compiler::new(Profile {
            levels: levels.iter().map(|&s| s.into()).collect(),
            ..Profile::default()
        })
        .compile(path)
        .unwrap();
        assert_eq!(out.diagnostics, vec![], "{vault} {levels:?}");
        assert_eq!(out.bundle.documents.len(), ids.len(), "{vault} {levels:?}");
        for id in ids {
            assert!(out.bundle.documents.contains_key(*id), "{vault}: {id}");
        }
        if vault == "novel" {
            assert_eq!(
                &out.bundle.manifest.order[..3],
                ["bell", "envelope", "windows"]
            );
        }
        if vault == "game" {
            assert_eq!(out.assets.len(), 3);
            assert_eq!(out.bundle.manifest.documents["repair"].assets.len(), 2);
        }
        if vault == "campaign" && !levels.contains(&"gm") {
            for bytes in out.bundle_files().unwrap().values() {
                let text = String::from_utf8_lossy(bytes);
                for marker in [
                    "keepers-bargain",
                    "Keeper's Bargain",
                    "drowned bell",
                    "second sunrise",
                ] {
                    assert!(!text.contains(marker), "leaked {marker}");
                }
            }
        }
    }
}
