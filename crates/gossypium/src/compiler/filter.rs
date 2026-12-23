use std::collections::BTreeMap;

use serde_json::Value;
use serde_saphyr::Spanned;

use crate::{Diagnostic, Metadata, Profile, Severity};

pub(super) fn failure(
    path: &str,
    line: usize,
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    failure_at(path, (line, 1), code, message)
}

pub(super) fn failure_at(
    path: &str,
    (line, column): (usize, usize),
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        path: path.into(),
        line,
        column,
        code,
        message: message.into(),
        severity: Severity::Error,
    }
}

#[derive(Default)]
pub(super) struct Frontmatter {
    pub fields: Metadata,
    positions: BTreeMap<String, (usize, usize)>,
}

impl Frontmatter {
    pub fn position(&self, key: &str) -> (usize, usize) {
        self.positions.get(key).copied().unwrap_or((1, 1))
    }
}

// Keep the Go reader's case-insensitive built-in fields. Leave arbitrary
// application metadata untouched, including the case of nested keys.
fn canonical_key(key: &str) -> &str {
    [
        "publish",
        "visibility",
        "title",
        "type",
        "id",
        "alias",
        "aliases",
        "arc",
        "order",
        "chapter",
    ]
    .into_iter()
    .find(|name| name.eq_ignore_ascii_case(key))
    .unwrap_or(key)
}

pub(super) fn frontmatter<'a>(
    path: &str,
    source: &'a str,
) -> Result<(Frontmatter, &'a str, usize), Diagnostic> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = source.split_inclusive('\n');
    let Some(open) = lines.next().filter(|s| s.trim() == "---") else {
        return Ok((Frontmatter::default(), source, 0));
    };
    let mut end = open.len();
    for (number, line) in lines.enumerate() {
        // An indented marker can be part of a YAML block scalar. Closing
        // early would publish later metadata and bypass visibility fields.
        if matches!(line.trim_end(), "---" | "...") {
            let raw = &source[open.len()..end];
            let mut metadata = Frontmatter::default();
            if !raw.trim().is_empty() {
                // YAML 1.1 also treats words such as "yes" and "on" as true.
                // Keep the original opt-in rule and preserve those words as labels.
                let options = serde_saphyr::options! { strict_booleans: true };
                let values: BTreeMap<String, Spanned<Value>> =
                    serde_saphyr::from_str_with_options(raw, options).map_err(|error| {
                        let location = error.location();
                        let line = location.as_ref().map_or(2, |l| l.line() as usize + 1);
                        let column = location.map_or(1, |l| (l.column() as usize).max(1));
                        failure_at(
                            path,
                            (line, column),
                            "frontmatter",
                            format!("invalid YAML mapping: {error}"),
                        )
                    })?;
                for (key, field) in values {
                    let name = canonical_key(&key);
                    let at = field.referenced;
                    let position = (at.line() as usize + 1, (at.column() as usize).max(1));
                    if metadata.fields.contains_key(name) {
                        return Err(failure_at(
                            path,
                            position,
                            "duplicate-field",
                            format!(
                                "declare {name} only once. Built-in field names are case-insensitive"
                            ),
                        ));
                    }
                    if matches!(name, "id" | "title" | "arc") {
                        metadata.positions.insert(name.into(), position);
                    }
                    metadata.fields.insert(name.into(), field.value);
                }
            }
            return Ok((metadata, &source[end + line.len()..], number + 2));
        }
        end += line.len();
    }
    Err(failure(
        path,
        1,
        "frontmatter",
        "close the YAML frontmatter with --- on its own line",
    ))
}

fn lookup<'a>(fields: &'a Metadata, key: &str) -> Option<&'a Value> {
    if let Some(value) = fields.get(canonical_key(key)) {
        return Some(value);
    }
    let mut names = key.split('.');
    let mut field = fields.get(canonical_key(names.next()?))?;
    for name in names {
        field = field.get(name)?;
    }
    Some(field)
}

fn matches_value(value: &Value, options: &[String]) -> bool {
    match value {
        Value::Array(values) => values.iter().any(|entry| matches_value(entry, options)),
        Value::String(s) => options.contains(s),
        Value::Bool(_) | Value::Number(_) => options.contains(&value.to_string()),
        _ => false,
    }
}

// Metadata is copied without Markdown interpretation. A nested object key
// can carry the same author-only markup as a value.
pub(super) fn plain_field(s: &str) -> bool {
    !["[[", "](", ":::only", "%%"]
        .iter()
        .any(|token| s.contains(token))
}

impl Profile {
    /// Apply document policy independently of Markdown parsing.
    pub fn allows(&self, fields: &Metadata) -> bool {
        // Also check the original spelling here for callers constructing
        // Metadata directly. An explicit denial always wins.
        let mut publish = !self.require_publish;
        for (key, value) in fields {
            if key.eq_ignore_ascii_case("publish") {
                if value != &Value::Bool(true) {
                    return false;
                }
                publish = true;
            } else if key.eq_ignore_ascii_case("visibility") && !matches_value(value, &self.levels)
            {
                return false;
            }
        }
        let matches = |(key, values): (&String, &Vec<String>)| {
            lookup(fields, key).is_some_and(|field| matches_value(field, values))
        };
        publish && self.include.iter().all(matches) && !self.exclude.iter().any(matches)
    }

    /// Keep exported metadata literal. Do not copy unresolved rich text or control fields.
    pub(super) fn exported(&self, fields: &Metadata) -> Metadata {
        fn literal(value: &Value) -> bool {
            match value {
                Value::String(s) => plain_field(s),
                Value::Object(object) => object.iter().all(|(k, v)| plain_field(k) && literal(v)),
                Value::Array(array) => array.iter().all(literal),
                _ => true,
            }
        }
        self.export_metadata
            .iter()
            .filter_map(|key| {
                if !plain_field(key)
                    || matches!(
                        key.split('.').next().map(canonical_key),
                        Some("publish" | "visibility" | "aliases" | "alias")
                    )
                {
                    return None;
                }
                let value = lookup(fields, key)?;
                literal(value).then(|| (key.clone(), value.clone()))
            })
            .collect()
    }
}

// Use the CommonMark parser's ranges, including fences nested in lists or
// blockquotes. Only these literal ranges are used before policy evaluation.
fn literals(body: &str) -> Vec<std::ops::Range<usize>> {
    use pulldown_cmark::{Event, Parser, Tag};
    Parser::new(body)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::Start(Tag::CodeBlock(_)) | Event::Code(_)).then_some(range)
        })
        .collect()
}

fn in_code(ranges: &[std::ops::Range<usize>], offset: usize) -> bool {
    let i = ranges.partition_point(|range| range.end <= offset);
    ranges.get(i).is_some_and(|range| range.contains(&offset))
}

/// Per line, record where characters were removed from the visible text.
/// Neither the comments themselves nor their lengths enter the bundle.
#[derive(Default)]
pub(super) struct RemovedColumns(BTreeMap<usize, Vec<(usize, usize)>>);

impl RemovedColumns {
    pub fn before(&self, row: usize, byte: usize) -> usize {
        self.0
            .get(&row)
            .into_iter()
            .flatten()
            .take_while(|(at, _)| *at <= byte)
            .map(|(_, count)| count)
            .sum()
    }
}

fn remove_comments(
    path: &str,
    body: &str,
    skipped: usize,
) -> Result<(String, RemovedColumns), Diagnostic> {
    let mut removed = RemovedColumns::default();
    if !body.contains("%%") {
        return Ok((body.into(), removed));
    }
    let ranges = literals(body);
    let mut output = String::with_capacity(body.len());
    let mut offset = 0;
    let mut opening = None;
    for (row, line) in body.split_inclusive('\n').enumerate() {
        let start = output.len();
        let mut cursor = 0;
        for (at, _) in line.match_indices("%%") {
            if in_code(&ranges, offset + at) {
                continue;
            }
            if opening.take().is_some() {
                let width = line[cursor..at + 2].chars().count();
                removed
                    .0
                    .entry(row)
                    .or_default()
                    .push((output.len() - start, width));
                cursor = at + 2;
            } else {
                output.push_str(&line[cursor..at]);
                opening = Some((row, &line[..at]));
                cursor = at;
            }
        }
        if opening.is_none() {
            output.push_str(&line[cursor..]);
        } else if line.ends_with('\n') {
            output.push('\n');
        }
        offset += line.len();
    }
    if let Some((row, prefix)) = opening {
        return Err(failure_at(
            path,
            (skipped + row + 1, prefix.chars().count() + 1),
            "comment",
            "close this Obsidian comment with %%",
        ));
    }
    Ok((output, removed))
}

/// Remove excluded text before Markdown can resolve reference definitions or footnotes.
/// Keep line numbers stable. A malformed directive fails closed even when nested.
pub(super) fn sections(
    path: &str,
    body: &str,
    skipped: usize,
    profile: &Profile,
) -> Result<(String, RemovedColumns), Diagnostic> {
    let (body, removed) = remove_comments(path, body, skipped)?;
    if !body.contains(":::") {
        return Ok((body, removed));
    }
    let ranges = literals(&body);
    let mut out = String::with_capacity(body.len());
    let mut stack = Vec::<(usize, bool)>::new();
    let mut offset = 0;
    for (index, line) in body.split_inclusive('\n').enumerate() {
        let number = index + skipped + 1;
        let mut trimmed = line.trim_start();
        while let Some(rest) = trimmed.strip_prefix('>') {
            trimmed = rest.trim_start();
        }
        let literal = in_code(&ranges, offset + line.len() - trimmed.len());
        let trimmed = if literal { "" } else { trimmed.trim_end() };
        offset += line.len();
        let visible = stack.last().is_none_or(|pair| pair.1);
        let mut directive = false;
        if let Some(rest) = trimmed.strip_prefix(":::only") {
            if !rest.starts_with(char::is_whitespace)
                || rest.trim_matches([',', ' ', '\t']).is_empty()
            {
                return Err(failure(
                    path,
                    number,
                    "conditional",
                    "expected :::only followed by one or more visibility levels",
                ));
            }
            let matches = rest
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .any(|s| profile.levels.iter().any(|level| level == s));
            stack.push((number, visible && matches));
            directive = true;
        } else if trimmed == ":::" {
            if stack.pop().is_none() {
                return Err(failure(
                    path,
                    number,
                    "conditional",
                    "unexpected ::: without a matching :::only",
                ));
            }
            directive = true;
        }
        if visible && !directive {
            out.push_str(line);
        } else if line.ends_with('\n') {
            out.push('\n');
        }
    }
    if let Some((number, _)) = stack.pop() {
        return Err(failure(
            path,
            number,
            "conditional",
            "close this :::only region with ::: on its own line",
        ));
    }
    Ok((out, removed))
}
