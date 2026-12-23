use std::collections::{BTreeMap, BTreeSet};

use super::{lower::Locations, source::media};
use crate::{
    Compilation, Diagnostic, Document, LinkTarget, Node, Relation, RelationKind, Severity,
    plain_text,
};

fn visit<'a>(nodes: &'a [Node], callback: &mut impl FnMut(&'a Node)) {
    for node in nodes {
        callback(node);
        visit(node.children(), callback);
    }
}

// A section may cite notes defined after the next heading. Carry just the
// reachable definitions into the copy, including references between notes.
fn section_with_notes<'a>(source: &'a [Node], selected: &'a [Node]) -> Vec<Node> {
    let mut result = selected.to_vec();
    let mut included = BTreeSet::new();
    let mut pending = Vec::new();
    visit(selected, &mut |node| match node {
        Node::Footnote { name, .. } => {
            included.insert(name);
        }
        Node::FootnoteReference { name } => pending.push(name),
        _ => {}
    });
    if pending.is_empty() {
        return result;
    }
    let mut definitions = BTreeMap::new();
    visit(source, &mut |node| {
        if let Node::Footnote { name, .. } = node {
            definitions.insert(name, node);
        }
    });
    let mut index = 0;
    while let Some(&name) = pending.get(index) {
        index += 1;
        if included.insert(name)
            && let Some(&note) = definitions.get(name)
        {
            result.push(note.clone());
            visit(note.children(), &mut |node| {
                if let Node::FootnoteReference { name } = node {
                    pending.push(name);
                }
            });
        }
    }
    result
}

fn section<'a>(nodes: &'a [Node], heading: Option<&str>) -> Option<&'a [Node]> {
    let Some(heading) = heading else {
        return Some(nodes);
    };
    for (index, node) in nodes.iter().enumerate() {
        if let Node::Heading { id, level, .. } = node
            && id == heading
        {
            let tail = &nodes[index + 1..];
            let count = tail
                .iter()
                .take_while(|n| !matches!(n, Node::Heading { level: next, .. } if next <= level))
                .count();
            return Some(&nodes[index..=index + count]);
        }
        if let Some(fragment) = section(node.children(), Some(heading)) {
            return Some(fragment);
        }
    }
    None
}

struct Expansion<'a> {
    originals: &'a BTreeMap<String, Document>,
    paths: &'a BTreeMap<String, String>,
    locations: &'a Locations,
    stack: Vec<(String, Option<String>)>,
    embeds: usize,
    visited: usize,
}

impl Expansion<'_> {
    fn diagnostic(
        &self,
        target: &str,
        code: &'static str,
        message: impl Into<String>,
    ) -> Diagnostic {
        let source = &self
            .stack
            .last()
            .expect("a root document is always active")
            .0;
        let (line, column) = self
            .locations
            .get(&(source.clone(), target.into()))
            .copied()
            .unwrap_or((1, 1));
        Diagnostic {
            path: self.paths[source].clone(),
            line,
            column,
            code,
            message: message.into(),
            severity: Severity::Error,
        }
    }

    fn fill(&mut self, nodes: &mut [Node], depth: usize, scope: usize) -> Result<(), Diagnostic> {
        if nodes.is_empty() {
            return Ok(());
        }
        self.visited += nodes.len();
        if depth > 48 || self.visited > 250_000 {
            return Err(self.diagnostic(
                "",
                "expansion-limit",
                "reduce transclusion size or nesting (250000 nodes, 48 levels per document)",
            ));
        }
        for node in nodes {
            match node {
                Node::Transclusion {
                    document,
                    heading,
                    children,
                } => {
                    let key = (document.clone(), heading.clone());
                    if self.stack.contains(&key) {
                        let mut chain: Vec<_> = self
                            .stack
                            .iter()
                            .map(|(id, _)| self.paths[id].as_str())
                            .collect();
                        chain.push(&self.paths[document]);
                        return Err(self.diagnostic(
                            document,
                            "transclusion-cycle",
                            format!(
                                "replace an embed with a link to break the cycle: {}",
                                chain.join(" -> ")
                            ),
                        ));
                    }
                    let source = &self.originals[document].nodes;
                    let content = section(source, heading.as_deref()).ok_or_else(|| {
                        self.diagnostic(
                            document,
                            "missing-heading",
                            "the requested section is absent",
                        )
                    })?;
                    self.embeds += 1;
                    *children = if heading.is_some() {
                        section_with_notes(source, content)
                    } else {
                        content.to_vec()
                    };
                    self.stack.push(key);
                    self.fill(children, depth + 1, self.embeds)?;
                    self.stack.pop();
                    continue;
                }
                Node::Heading { id, .. }
                | Node::Footnote { name: id, .. }
                | Node::FootnoteReference { name: id }
                    if scope > 0 =>
                {
                    *id = format!("embed-{scope}-{id}");
                }
                _ => {}
            }
            self.fill(node.children_mut(), depth + 1, scope)?;
        }
        Ok(())
    }
}

fn preview(text: &str) -> String {
    const LIMIT: usize = 180;
    let mut chars = text
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1);
    let mut excerpt: String = chars.by_ref().take(LIMIT - 1).collect();
    let Some(last) = chars.next() else {
        return excerpt;
    };
    if chars.next().is_none() {
        excerpt.push(last);
        return excerpt;
    }
    // Prefer a whole word. Keep the character limit for long unbroken words
    // and writing systems that don't use spaces.
    if last != ' '
        && let Some(boundary) = excerpt.rfind(' ')
        && boundary >= excerpt.len() / 2
    {
        excerpt.truncate(boundary);
    }
    excerpt.push('…');
    excerpt
}

pub(super) fn finish(
    output: &mut Compilation,
    paths: &BTreeMap<String, String>,
    locations: &Locations,
) {
    let originals = std::mem::take(&mut output.bundle.documents);
    let catalog = &mut output.bundle.manifest;
    for (id, original) in &originals {
        let mut edges = BTreeSet::new();
        visit(&original.nodes, &mut |node| {
            let (target, kind) = match node {
                Node::Link {
                    target: LinkTarget::Document { id, .. },
                    ..
                } => (id, RelationKind::Link),
                Node::Transclusion { document, .. } => (document, RelationKind::Embed),
                _ => return,
            };
            edges.insert(Relation {
                target: target.clone(),
                kind,
            });
        });
        catalog
            .links
            .insert(id.clone(), edges.into_iter().collect());
        let mut doc = original.clone();
        let mut expansion = Expansion {
            originals: &originals,
            paths,
            locations,
            stack: vec![(id.clone(), None)],
            embeds: 0,
            visited: 0,
        };
        if let Err(diagnostic) = expansion.fill(&mut doc.nodes, 1, 0) {
            output.diagnostics.push(diagnostic);
            doc.nodes.clear();
        }
        let mut dependencies = BTreeSet::new();
        visit(&doc.nodes, &mut |node| {
            let path = match node {
                Node::Media { source, .. } => source,
                Node::Link {
                    target: LinkTarget::Asset { path },
                    ..
                } => path,
                _ => return,
            };
            if output.assets.contains_key(path)
                && let Some(kind) = media(path)
            {
                catalog.assets.insert(path.clone(), kind);
                dependencies.insert(path.clone());
            }
        });
        if let Some(info) = catalog.documents.get_mut(id) {
            info.assets = dependencies.into_iter().collect();
            let text = plain_text(&doc.nodes);
            catalog.search.insert(id, &info.title, &text);
            info.preview = preview(&text);
        }
        output.bundle.documents.insert(id.clone(), doc);
    }
    output
        .assets
        .retain(|name, _| catalog.assets.contains_key(name));
    catalog.order = catalog.documents.keys().cloned().collect();
    catalog.order.sort_by(|a, b| {
        let left = &catalog.documents[a];
        let right = &catalog.documents[b];
        (left.section, &left.groups, left.order, &left.title).cmp(&(
            right.section,
            &right.groups,
            right.order,
            &right.title,
        ))
    });
}

#[cfg(test)]
mod tests {
    use super::preview;

    #[test]
    fn previews_stop_at_words_and_bound_long_unicode_runs() {
        assert_eq!(preview(" First\n\n second. "), "First second.");
        assert_eq!(preview(&"章".repeat(180)), "章".repeat(180));
        assert_eq!(preview(&"章".repeat(181)), format!("{}…", "章".repeat(179)));
        assert_eq!(
            preview(&"bell ".repeat(40)),
            format!("{}bell…", "bell ".repeat(35))
        );
        assert_eq!(
            preview(&"bells ".repeat(40)),
            format!("{}bells…", "bells ".repeat(29))
        );
    }
}
