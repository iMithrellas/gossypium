use std::{collections::BTreeMap, sync::Arc};

use super::Compiler;
use crate::{Error, LinkTarget, Node, is_external_url};
use linkify::{LinkFinder, LinkKind};

/// Application-neutral semantic element returned by a syntax extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Semantic {
    pub name: String,
    pub value: String,
    pub fallback: Option<String>,
}

impl Semantic {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            fallback: None,
        }
    }

    /// Attach plain text for search and consumers without an application binding.
    pub fn with_fallback(mut self, text: impl Into<String>) -> Self {
        self.fallback = Some(text.into());
        self
    }
}

type Decoder = dyn Fn(&str) -> Option<Semantic> + Send + Sync;
type Validator = dyn Fn(&str) -> Result<String, String> + Send + Sync;

struct Syntax {
    open: String,
    close: String,
    decode: Arc<Decoder>,
}

pub(super) struct Extensions {
    syntax: Vec<Syntax>,
    validators: BTreeMap<String, Arc<Validator>>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl Default for Extensions {
    fn default() -> Self {
        Self {
            syntax: vec![Syntax {
                open: "{{".into(),
                close: "}}".into(),
                decode: Arc::new(|body| {
                    let (name, data) = body.split_once(':')?;
                    if !valid_name(name.trim()) {
                        return None;
                    }
                    let (value, label) = data.split_once('|').unzip();
                    let element = Semantic::new(name.trim(), value.unwrap_or(data).trim());
                    Some(match label {
                        Some(text) => element.with_fallback(text.trim()),
                        None => element,
                    })
                }),
            }],
            validators: BTreeMap::new(),
        }
    }
}

impl Compiler {
    /// Add a delimited inline syntax. A decoder may decline a match to preserve literal text.
    /// No decoder runs inside inline or fenced code.
    pub fn register_syntax(
        &mut self,
        open: &str,
        close: &str,
        decode: impl Fn(&str) -> Option<Semantic> + Send + Sync + 'static,
    ) -> Result<&mut Self, Error> {
        if open.is_empty()
            || close.is_empty()
            || self.extensions.syntax.iter().any(|s| s.open == open)
        {
            return Err(Error::Invalid(
                "use nonempty delimiters and a unique opening delimiter".into(),
            ));
        }
        self.extensions.syntax.push(Syntax {
            open: open.into(),
            close: close.into(),
            decode: Arc::new(decode),
        });
        self.invalidate();
        Ok(self)
    }

    /// Register a named validator and canonicalizer. Unregistered kinds pass through for
    /// downstream renderers, so a stock CLI can compile an application-specific vault.
    pub fn register_node(
        &mut self,
        name: &str,
        validate: impl Fn(&str) -> Result<String, String> + Send + Sync + 'static,
    ) -> Result<&mut Self, Error> {
        if !valid_name(name) {
            return Err(Error::Invalid(format!("invalid semantic name {name:?}")));
        }
        self.extensions
            .validators
            .insert(name.into(), Arc::new(validate));
        self.invalidate();
        Ok(self)
    }
}

impl Extensions {
    pub fn parse(
        &self,
        text: &str,
        out: &mut Vec<Node>,
        autolink: bool,
        mut error: impl FnMut(usize, String),
    ) {
        let push_text = |out: &mut Vec<Node>, text: &str| {
            if autolink {
                autolinks(out, text);
            } else {
                push_literal(out, text);
            }
        };
        let mut start = 0;
        while let Some((offset, syntax)) = self
            .syntax
            .iter()
            .filter_map(|s| text[start..].find(&s.open).map(|pos| (pos + start, s)))
            .min_by_key(|(pos, _)| *pos)
        {
            let from = offset + syntax.open.len();
            let Some(len) = text[from..].find(&syntax.close) else {
                push_text(out, &text[start..from]);
                start = from;
                continue;
            };
            let end = from + len + syntax.close.len();
            push_text(out, &text[start..offset]);
            if let Some(Semantic {
                name,
                value,
                fallback,
            }) = (syntax.decode)(&text[from..from + len])
            {
                let canonical = if !valid_name(&name) {
                    Err(format!("invalid semantic name {name:?}"))
                } else if let Some(validate) = self.validators.get(&name) {
                    validate(&value)
                } else {
                    Ok(value)
                };
                match canonical {
                    Ok(value) => out.push(Node::Custom {
                        name,
                        value,
                        fallback,
                    }),
                    Err(message) => error(offset, format!("invalid {name} element: {message}")),
                }
            } else {
                push_text(out, &text[offset..end]);
            }
            start = end;
        }
        push_text(out, &text[start..]);
    }
}

fn push_literal(out: &mut Vec<Node>, text: &str) {
    if !text.is_empty() {
        out.push(Node::Text { text: text.into() });
    }
}

// Pulldown handles angle-bracket autolinks. GFM also accepts bare URLs and mail.
fn autolinks(out: &mut Vec<Node>, text: &str) {
    let mut start = 0;
    if text.contains(['.', ':', '@']) {
        for link in LinkFinder::new().url_must_have_scheme(false).links(text) {
            let label = link.as_str();
            let url = match link.kind() {
                LinkKind::Email => format!("mailto:{label}"),
                LinkKind::Url if label.starts_with("www.") => format!("http://{label}"),
                LinkKind::Url if is_external_url(label, false) => label.to_owned(),
                _ => continue,
            };
            push_literal(out, &text[start..link.start()]);
            out.push(Node::Link {
                target: LinkTarget::External { url },
                title: String::new(),
                lore: false,
                children: vec![Node::Text { text: label.into() }],
            });
            start = link.end();
        }
    }
    push_literal(out, &text[start..]);
}
