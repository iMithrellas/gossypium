//! Directory pages contain the full tree. Each detail page has a breadcrumb
//! trail, its own outline and a bounded portion of the reading order.

use std::fmt::Write;

use gossypium::{DocumentInfo, Section};

use crate::{
    catalog::{Entry, Index},
    html::{component, escape_html as esc, heading_id, preview, route, section_name, section_path},
};

pub(crate) fn directory(out: &mut String, index: &Index<'_>, section: Section) {
    out.push_str(r#"<nav class="directory" aria-labelledby="g:title">"#);
    branch(out, index, section, &[]);
    out.push_str("</nav>");
}

fn branch(out: &mut String, index: &Index<'_>, section: Section, path: &[String]) {
    let list = if section == Section::Chapter {
        "ol"
    } else {
        "ul"
    };
    write!(out, "<{list}>").unwrap();
    for entry in &index.branches[path].entries {
        match entry {
            Entry::Group(groups) => {
                let depth = groups.len();
                let level = (depth + 1).min(6);
                let number = index.branches[*groups].number;
                write!(out, r#"<li class="group"><h{level} id="g:group-{number}">"#).unwrap();
                if depth == 1 && section == Section::Chapter {
                    out.push_str(r#"<span class="eyebrow">Arc</span> "#);
                }
                write!(out, "{}</h{level}>", esc(&groups[depth - 1])).unwrap();
                branch(out, index, section, groups);
                out.push_str("</li>");
            }
            Entry::Page(position) => {
                let info = index.pages[*position];
                write!(out, r#"<li><a class="entry" href="{}">"#, route(info, None)).unwrap();
                if section == Section::Chapter {
                    write!(out, r#"<span class="number">{:02}</span>"#, position + 1).unwrap();
                }
                write!(
                    out,
                    r#"<span class="entry-body"><strong>{}</strong>"#,
                    esc(&info.title)
                )
                .unwrap();
                if !info.preview.is_empty() {
                    write!(
                        out,
                        r#"<span class="excerpt">{}</span>"#,
                        esc(&info.preview)
                    )
                    .unwrap();
                }
                out.push_str(r#"</span><span class="arrow" aria-hidden="true">→</span></a></li>"#);
            }
        }
    }
    write!(out, "</{list}>").unwrap();
}

pub(crate) fn breadcrumbs(out: &mut String, index: &Index<'_>, info: &DocumentInfo) {
    let path = section_path(info.section);
    write!(
        out,
        r#"<nav class="crumbs" aria-label="Breadcrumb"><a href="/{path}">{}</a>"#,
        section_name(info.section)
    )
    .unwrap();
    for (depth, group) in info.groups.iter().enumerate() {
        let number = index.branches[&info.groups[..=depth]].number;
        write!(
            out,
            r#"<span aria-hidden="true">/</span><a href="/{path}#g:group-{number}">{}</a>"#,
            esc(group)
        )
        .unwrap();
    }
    out.push_str("</nav>");
}

pub(crate) fn rail(out: &mut String, index: &Index<'_>, position: usize, wiki_layout: bool) {
    let info = index.pages[position];
    if !wiki_layout && info.headings.is_empty() {
        return;
    }
    out.push_str(r#"<aside class="rail" aria-label="Page navigation">"#);
    if !info.headings.is_empty() {
        out.push_str(r#"<details class="toc"><summary>On this page</summary><nav aria-label="Table of contents"><ol>"#);
        let first = info.headings.iter().map(|h| h.level).min().unwrap_or(1);
        for heading in &info.headings {
            let depth = (heading.level - first).min(5);
            write!(
                out,
                r##"<li class="depth-{depth}"><a href="#{}">{}</a></li>"##,
                component(&heading_id(&heading.id)),
                esc(&heading.title)
            )
            .unwrap();
        }
        out.push_str("</ol></nav></details>");
    }
    if wiki_layout {
        let path = section_path(info.section);
        let name = section_name(info.section);
        write!(out, r#"<details class="nearby"><summary>{name}</summary><nav aria-label="Nearby pages"><ol>"#).unwrap();
        let start = position.saturating_sub(2);
        let end = (position + 3).min(index.pages.len());
        for page in &index.pages[start..end] {
            let current = if info.id == page.id {
                r#" aria-current="page""#
            } else {
                ""
            };
            write!(
                out,
                r#"<li><a href="{}"{current}>{}</a></li>"#,
                route(page, None),
                esc(&page.title)
            )
            .unwrap();
        }
        write!(out, r#"</ol><a class="all" href="/{path}">All {name} <span aria-hidden="true">→</span></a></nav></details>"#).unwrap();
    }
    out.push_str("</aside>");
}

pub(crate) fn pager(out: &mut String, index: &Index<'_>, position: usize) {
    if index.pages.len() <= 1 {
        return;
    }
    out.push_str(r#"<nav class="pager" aria-label="Reading order">"#);
    if position > 0 {
        neighbor(out, "prev", "← Previous", index.pages[position - 1]);
    }
    if let Some(next) = index.pages.get(position + 1) {
        neighbor(out, "next", "Next →", next);
    }
    out.push_str("</nav>");
}

fn neighbor(out: &mut String, rel: &str, label: &str, page: &DocumentInfo) {
    write!(out, r#"<a rel="{rel}" href="{}""#, route(page, None)).unwrap();
    preview(out, page);
    write!(
        out,
        r#"><span class="eyebrow">{label}</span>{}</a>"#,
        esc(&page.title)
    )
    .unwrap();
}
