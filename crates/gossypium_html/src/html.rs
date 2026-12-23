//! HTML and URL contexts are distinct. Encode individual URL components
//! first, then escape the completed value for a quoted HTML attribute.

use std::{borrow::Cow, fmt::Write};

use gossypium::{DocumentInfo, Manifest, Section};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// Escape a plain string for an HTML text node or a quoted attribute.
/// This does not validate URL schemes or escape JavaScript or CSS.
pub fn escape_html(text: &str) -> Cow<'_, str> {
    let mut escaped = String::new();
    let mut start = 0;
    for (offset, special) in text.match_indices(['&', '<', '>', '"', '\'', '\0']) {
        escaped.push_str(&text[start..offset]);
        escaped.push_str(match special {
            "&" => "&amp;",
            "<" => "&lt;",
            ">" => "&gt;",
            "\"" => "&quot;",
            "'" => "&#39;",
            _ => "\u{fffd}",
        });
        start = offset + 1;
    }
    if start == 0 {
        Cow::Borrowed(text)
    } else {
        escaped.push_str(&text[start..]);
        Cow::Owned(escaped)
    }
}

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub(crate) fn component(text: &str) -> String {
    utf8_percent_encode(text, COMPONENT).to_string()
}

/// Keep compiler IDs intact. Reserve the g: namespace for the page shell,
/// footnotes and copies of embedded sections.
pub(crate) fn heading_id(id: &str) -> Cow<'_, str> {
    if id.is_empty()
        || id.starts_with("g:")
        || id.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        Cow::Owned(format!("g:heading-{}", component(id)))
    } else {
        Cow::Borrowed(id)
    }
}

pub(crate) fn section_path(section: Section) -> &'static str {
    match section {
        Section::Chapter => "chapters",
        Section::Wiki => "wiki",
    }
}

pub(crate) fn section_name(section: Section) -> &'static str {
    match section {
        Section::Chapter => "Chapters",
        Section::Wiki => "Wiki",
    }
}

pub(crate) fn route(info: &DocumentInfo, heading: Option<&str>) -> String {
    let mut url = format!("/{}/{}", section_path(info.section), component(&info.slug));
    if let Some(id) = heading {
        url.push('#');
        url.push_str(&component(&heading_id(id)));
    }
    url
}

/// A published summary is the sole source of hover text. Never interpret a
/// title, a preview, or an authored alias as markup.
pub(crate) fn preview(out: &mut String, info: &DocumentInfo) {
    write!(
        out,
        r#" data-preview-title="{}" data-preview="{}""#,
        escape_html(&info.title),
        escape_html(&info.preview)
    )
    .unwrap();
}

pub(crate) fn external(url: &str, allow_mail: bool) -> bool {
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    if allow_mail && scheme.eq_ignore_ascii_case("mailto") {
        return !rest.is_empty();
    }
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && rest
            .strip_prefix("//")
            .is_some_and(|s| !s.is_empty() && !s.starts_with(['/', '?', '#']))
}

/// Body pages always live two directories below the root. Restrict resource
/// references to the bundle's media directory even for hand-constructed ASTs.
pub(crate) fn asset(manifest: &Manifest, path: &str) -> Option<String> {
    let (stem, ext) = path.strip_prefix("assets/")?.split_once('.')?;
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || ext.is_empty()
        || !ext.bytes().all(|c| c.is_ascii_alphanumeric())
        || !manifest.assets.contains_key(path)
    {
        return None;
    }
    Some(format!("../../{path}"))
}
