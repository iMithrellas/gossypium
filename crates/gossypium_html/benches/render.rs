//! Time HTML and search serialization only. Prepare a large, already resolved
//! document once, outside Criterion's measurement loop.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use gossypium::{
    BUNDLE_VERSION, Bundle, Document, DocumentInfo, Heading, Node, Section, plain_text,
};
use gossypium_html::{Renderer, Theme};

fn large_document() -> (Bundle, u64) {
    let mut bundle = Bundle::default();
    let mut nodes = Vec::new();
    let mut headings = Vec::new();
    for section in 1..=128 {
        let heading = Heading {
            id: format!("day-{section}"),
            title: format!("Day {section}"),
            level: 2,
        };
        nodes.push(Node::Heading {
            level: heading.level,
            id: heading.id.clone(),
            children: vec![Node::Text {
                text: heading.title.clone(),
            }],
        });
        headings.push(heading);
        for entry in 1..=32 {
            nodes.push(Node::Paragraph {
                children: vec![
                    Node::Text {
                        text: format!(
                            "Entry {entry}. The kettle sang again & the stones were still warm. "
                        ),
                    },
                    Node::Emphasis {
                        children: vec![Node::Text {
                            text: "Why now?".into(),
                        }],
                    },
                    Node::Break { hard: false },
                    Node::Text {
                        text: "The last of the smith’s tools had been scattered along the road."
                            .into(),
                    },
                ],
            });
        }
    }
    let body = plain_text(&nodes);
    let id = String::from("journal");
    let title = String::from("The foundry journal");
    bundle.manifest.search.insert(&id, &title, &body);
    bundle.manifest.order.push(id.clone());
    bundle.manifest.documents.insert(
        id.clone(),
        DocumentInfo {
            id: id.clone(),
            title,
            slug: id.clone(),
            section: Section::Chapter,
            groups: vec!["The Foundry".into()],
            order: 1,
            preview: body.chars().take(120).collect(),
            headings,
            assets: vec![],
        },
    );
    bundle.documents.insert(
        id.clone(),
        Document {
            version: BUNDLE_VERSION,
            id,
            metadata: Default::default(),
            nodes,
        },
    );
    (bundle, body.len() as u64)
}

fn benchmark(c: &mut Criterion) {
    let (bundle, bytes) = large_document();
    let renderer = Renderer::new(Theme::default());
    let mut group = c.benchmark_group("html");
    group.throughput(Throughput::Bytes(bytes));
    group.bench_function("4096_paragraphs", |b| {
        b.iter(|| renderer.render_site(black_box(&bundle), false).unwrap());
    });
    group.finish();
}

criterion_group!(benches, benchmark);
criterion_main!(benches);
