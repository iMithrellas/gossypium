use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use gossypium::{Compiler, Files, SearchIndex};
use pulldown_cmark::{Event, Options, Parser};

fn pipeline(c: &mut Criterion) {
    let source = include_str!("../../../fixtures/shared/Wiki/Anvil.md");
    let paragraph = source.split_once("# The Anvil").unwrap().1;
    let large = paragraph.repeat(100);
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_GFM
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HEADING_ATTRIBUTES;
    c.bench_function("parse/markdown-100-sections", |b| {
        b.iter(|| {
            let events: Vec<_> = Parser::new_ext(black_box(&large), options)
                .into_offset_iter()
                .map(|(event, range)| (Event::into_static(event), range))
                .collect();
            black_box(events)
        })
    });

    let mut files: Files = (0..250)
        .map(|i| {
            let path = format!("Wiki/Entry {i}.md");
            let text = format!(
                "---\npublish: true\nid: entry-{i}\n---\n# Topic {i}\n\n[[Entry {}]]\n{paragraph}",
                (i + 1) % 250
            );
            (path, text.into_bytes())
        })
        .collect();
    c.bench_function("index/250-pages", |b| {
        b.iter(|| {
            let mut index = SearchIndex::default();
            for id in files.keys() {
                index.insert(id, id, black_box(paragraph));
            }
            black_box(index)
        })
    });
    c.bench_function("compile/250-pages", |b| {
        b.iter(|| {
            black_box(
                Compiler::default()
                    .compile_sources(black_box(&files))
                    .unwrap(),
            )
        })
    });
    let mut warm = Compiler::default();
    let result = warm.compile_sources(&files).unwrap();
    assert!(result.diagnostics.is_empty());
    c.bench_function("search/250-pages", |b| {
        b.iter(|| black_box(result.bundle.manifest.search(black_box("cop wire"))))
    });
    c.bench_function("recompile/one-page-of-250", |b| {
        b.iter(|| {
            let bytes = files.get_mut("Wiki/Entry 0.md").unwrap();
            if bytes.ends_with(b"!") {
                bytes.pop();
            } else {
                bytes.push(b'!');
            }
            let changed = warm.compile_sources(black_box(&files)).unwrap();
            assert_eq!(changed.stats.parsed, 1);
            black_box(changed)
        })
    });
}

criterion_group!(benches, pipeline);
criterion_main!(benches);
