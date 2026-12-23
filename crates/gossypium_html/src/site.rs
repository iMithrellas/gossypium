//! One closed snapshot. Build shared navigation and search data once, then
//! render only the documents named in the published manifest.

use std::{collections::BTreeMap, fmt::Write};

use gossypium::{Bundle, DocumentInfo, Files, Manifest, Section};

use crate::{
    Page, Renderer,
    catalog::{Catalog, Index},
    html::{escape_html as esc, preview, route, section_name, section_path},
    navigation, prose,
};

const LORE: &str = r#"<button type="button" data-action="toggle-lore" aria-pressed="false" aria-keyshortcuts="L" title="Toggle lore links (L)" hidden><span class="lore-mark" aria-hidden="true"></span>Lore<kbd aria-hidden="true">L</kbd></button>"#;
const RELOAD: &str = r#"<script>
    if (location.protocol !== "file:" && window.EventSource) {
      const stream = new EventSource("/_events/content");
      stream.addEventListener("reload", () => location.reload());
      window.addEventListener("pagehide", () => stream.close(), { once: true });
      window.addEventListener("pageshow", event => { if (event.persisted) location.reload(); });
    }
  </script>"#;
const END: &str = "  </main>\n</body>\n</html>\n";

pub(crate) fn render(
    renderer: &Renderer,
    bundle: &Bundle,
    live_reload: bool,
) -> Result<Files, String> {
    let home = renderer.home_section(&bundle.manifest)?;
    let catalog = Catalog::new(bundle)?;
    let site = Site {
        renderer,
        bundle,
        live_reload,
        chapters: !catalog.chapters.pages.is_empty(),
        wiki: !catalog.wiki.pages.is_empty(),
    };
    let mut files = Files::new();
    let mut css = include_str!("app.css").to_owned();
    css.push('\n');
    css.push_str(&renderer.theme.css);
    files.insert("static/app.css".into(), css.into_bytes());
    files.insert(
        "static/cotton.svg".into(),
        include_bytes!("cotton.svg").to_vec(),
    );
    files.insert("static/app.js".into(), include_bytes!("app.js").to_vec());
    files.insert("static/search.js".into(), search_data(&bundle.manifest)?);

    for (section, index) in [
        (Section::Chapter, &catalog.chapters),
        (Section::Wiki, &catalog.wiki),
    ] {
        let path = section_path(section);
        if section == home {
            files.insert("index.html".into(), site.index(section, index, ""));
        }
        files.insert(
            format!("{path}/index.html"),
            site.index(section, index, "../"),
        );
        for (position, info) in index.pages.iter().enumerate() {
            let backlinks = catalog
                .backlinks
                .get(info.id.as_str())
                .map_or(&[][..], Vec::as_slice);
            files.insert(
                format!("{path}/{}/index.html", info.slug),
                site.document(index, position, backlinks),
            );
        }
    }
    Ok(files)
}

struct Site<'a> {
    renderer: &'a Renderer,
    bundle: &'a Bundle,
    live_reload: bool,
    chapters: bool,
    wiki: bool,
}

impl Site<'_> {
    fn shell(&self, section: Section, title: &str, root: &str, is_index: bool) -> String {
        let theme = &self.renderer.theme;
        let current = |area, populated: bool| {
            if area != section && !populated && (self.chapters || self.wiki) {
                " hidden"
            } else if area != section {
                ""
            } else if is_index {
                r#" aria-current="page""#
            } else {
                r#" aria-current="location""#
            }
        };
        format!(
            include_str!("shell.html"),
            layout = theme.layout,
            title = esc(title),
            brand = esc(&theme.title),
            root = root,
            chapters = current(Section::Chapter, self.chapters),
            wiki = current(Section::Wiki, self.wiki),
            lore = if theme.lore { LORE } else { "" },
            reload = if self.live_reload { RELOAD } else { "" },
        )
    }

    fn index(&self, section: Section, index: &Index<'_>, root: &str) -> Vec<u8> {
        let name = section_name(section);
        let mut out = self.shell(section, name, root, true);
        let start = out.len();
        let heading = match section {
            Section::Chapter => "Table of contents",
            Section::Wiki => "Reference",
        };
        write!(
            out,
            r#"<section class="library {}" aria-labelledby="g:title">
  <header class="cover">
    <div><p class="eyebrow">{heading}</p><h1 id="g:title">{name}</h1></div>
    {}
  </header>"#,
            section_path(section),
            include_str!("sprig.svg")
        )
        .unwrap();
        if index.pages.is_empty() {
            let what = if section == Section::Chapter {
                "chapters"
            } else {
                "wiki entries"
            };
            write!(
                out,
                r#"<p class="empty">No {what} have been published yet.</p>"#
            )
            .unwrap();
        } else {
            navigation::directory(&mut out, index, section);
        }
        out.push_str("</section>\n");
        self.finish(Page::Index(section), out, start)
    }

    fn document(&self, index: &Index<'_>, position: usize, backlinks: &[&DocumentInfo]) -> Vec<u8> {
        let info = index.pages[position];
        let body = &self.bundle.documents[&info.id];
        let mut out = self.shell(info.section, &info.title, "../../", false);
        let start = out.len();
        write!(
            out,
            r#"<article class="page {}" data-document-id="{}" aria-labelledby="g:title"><header class="page-heading">"#,
            section_path(info.section), esc(&info.id)
        ).unwrap();
        navigation::breadcrumbs(&mut out, index, info);
        if info.section == Section::Chapter {
            write!(
                out,
                r#"<p class="eyebrow">Chapter {} of {}</p>"#,
                position + 1,
                index.pages.len()
            )
            .unwrap();
        }
        write!(
            out,
            r#"<h1 id="g:title">{}</h1></header>"#,
            esc(&info.title)
        )
        .unwrap();

        navigation::rail(
            &mut out,
            index,
            position,
            self.renderer.theme.layout == "wiki",
        );
        out.push_str(r#"<div class="prose">"#);
        prose::render(self.renderer, &self.bundle.manifest, &body.nodes, &mut out);
        out.push_str("</div><footer>");
        if !backlinks.is_empty() {
            out.push_str(r#"<nav class="backlinks" aria-labelledby="g:backlinks"><h2 id="g:backlinks">Linked from</h2><ul>"#);
            for source in backlinks {
                write!(out, r#"<li><a href="{}""#, route(source, None)).unwrap();
                preview(&mut out, source);
                write!(out, ">{}</a></li>", esc(&source.title)).unwrap();
            }
            out.push_str("</ul></nav>");
        }
        navigation::pager(&mut out, index, position);
        out.push_str(r##"<a class="to-top" href="#g:main">Back to top <span aria-hidden="true">↑</span></a>"##);
        out.push_str("</footer></article>\n");
        self.finish(
            Page::Document {
                info,
                document: body,
            },
            out,
            start,
        )
    }

    fn finish(&self, page: Page<'_>, mut out: String, start: usize) -> Vec<u8> {
        if let Some(layout) = &self.renderer.layout {
            let content = layout(page, &out[start..]);
            out.truncate(start);
            out.push_str(&content);
        }
        out.push_str(END);
        out.into_bytes()
    }
}

// Use a lazy, same-origin classic script so opening index.html from disk needs
// no fetch, modules, inline JSON or CORS permissions. JSON.parse also handles
// literal object keys such as "__proto__" without JavaScript object semantics.
fn search_data(manifest: &Manifest) -> Result<Vec<u8>, String> {
    let summaries: BTreeMap<_, _> = manifest
        .documents
        .values()
        .map(|info| {
            (
                &info.id,
                serde_json::json!({
                    "title": info.title,
                    "url": route(info, None),
                    "section": section_name(info.section),
                    "preview": info.preview,
                }),
            )
        })
        .collect();
    let data = serde_json::to_string(&(&manifest.search, summaries)).map_err(|e| e.to_string())?;
    let quoted = serde_json::to_string(&data)
        .map_err(|e| e.to_string())?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(format!("document.currentScript.searchIndex = JSON.parse({quoted});\n").into_bytes())
}
