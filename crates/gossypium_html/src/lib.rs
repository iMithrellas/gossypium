//! Static, in-memory HTML rendering for a published Gossypium bundle.
//!
//! The renderer never opens a vault. Merge the returned files with the media
//! files of the **same** compilation before publishing the complete snapshot.
#![forbid(unsafe_code)]

mod catalog;
mod html;
mod navigation;
mod prose;
mod site;

use std::collections::BTreeMap;

use gossypium::{Bundle, Manifest, Section};
pub use html::escape_html;

/// Site-wide settings. CSS and registered renderers come from a trusted host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Publication name in the masthead and page titles.
    pub title: String,
    /// `"reader"` for a centered book, `"wiki"` for a reference with a side rail.
    pub layout: String,
    /// Extra stylesheet text, appended after the built-in rules.
    pub css: String,
    /// Offer a persistent toggle for links marked as lore. When false, they
    /// behave like ordinary links and there is no toggle or shortcut.
    pub lore: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            title: "Gossypium".into(),
            layout: "reader".into(),
            css: String::new(),
            lore: true,
        }
    }
}

type NodeRenderer = Box<dyn Fn(&str) -> String + Send + Sync>;

/// A reusable renderer. No bundle state is retained between publications.
pub struct Renderer {
    theme: Theme,
    extensions: BTreeMap<String, NodeRenderer>,
}

impl Renderer {
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            extensions: BTreeMap::new(),
        }
    }

    /// Select the landing page for both static and HTTP publications. A vault
    /// with a single populated section always opens there, regardless of layout.
    pub fn home_section(&self, manifest: &Manifest) -> Result<Section, String> {
        let preferred = match self.theme.layout.as_str() {
            "reader" => Section::Chapter,
            "wiki" => Section::Wiki,
            other => {
                return Err(format!(
                    "unknown HTML layout {other:?}, expected reader or wiki"
                ));
            }
        };
        let pages = &manifest.documents;
        if pages.values().any(|page| page.section == preferred) {
            Ok(preferred)
        } else {
            Ok(pages.values().next().map_or(preferred, |page| page.section))
        }
    }

    /// Register or replace the HTML renderer for a `Node::Custom` kind.
    ///
    /// The callback receives plain, untrusted text and returns **trusted HTML**.
    /// Escape interpolated text with [`escape_html`]. Unregistered kinds are
    /// displayed as escaped text.
    ///
    /// ```
    /// use gossypium_html::{Renderer, Theme, escape_html};
    /// let mut renderer = Renderer::new(Theme::default());
    /// renderer.register_node("key", |key| format!("<kbd>{}</kbd>", escape_html(key)));
    /// ```
    pub fn register_node(
        &mut self,
        name: impl Into<String>,
        render: impl Fn(&str) -> String + Send + Sync + 'static,
    ) {
        self.extensions.insert(name.into(), Box::new(render));
    }

    /// Render directory indexes, styles and local scripts in memory.
    ///
    /// Keys are relative, forward-slash paths. Media stays with the caller.
    /// `live_reload` adds the development-only `/_events/content` SSE listener.
    /// Rejects unsupported layouts, unsafe routes and inconsistent page catalogs.
    pub fn render_site(
        &self,
        bundle: &Bundle,
        live_reload: bool,
    ) -> Result<BTreeMap<String, Vec<u8>>, String> {
        site::render(self, bundle, live_reload)
    }
}
