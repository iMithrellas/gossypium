use crate::{Diagnostic, Metadata, Profile, Severity};
use serde_json::Value;

pub(super) fn failure(
    path: &str,
    line: usize,
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        path: path.into(),
        line,
        column: 1,
        code,
        message: message.into(),
        severity: Severity::Error,
    }
}

pub(super) fn frontmatter<'a>(
    path: &str,
    source: &'a str,
) -> Result<(Metadata, &'a str, usize), Diagnostic> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut lines = source.split_inclusive('\n');
    let Some(open) = lines.next().filter(|s| s.trim() == "---") else {
        return Ok((Metadata::new(), source, 0));
    };
    let mut end = open.len();
    for (number, line) in lines.enumerate() {
        if matches!(line.trim(), "---" | "...") {
            let raw = &source[open.len()..end];
            let metadata = if raw.trim().is_empty() {
                Metadata::new()
            } else {
                serde_saphyr::from_str::<Metadata>(raw).map_err(|error| {
                    let location = error.location();
                    let line = location.as_ref().map_or(2, |l| l.line() as usize + 1);
                    let mut diagnostic = failure(
                        path,
                        line,
                        "frontmatter",
                        format!("invalid YAML mapping: {error}"),
                    );
                    diagnostic.column = location.map_or(1, |l| (l.column() as usize).max(1));
                    diagnostic
                })?
            };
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
    if let Some(value) = fields.get(key) {
        return Some(value);
    }
    let mut names = key.split('.');
    let mut field = fields.get(names.next()?)?;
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
        let publish = match fields.get("publish") {
            Some(Value::Bool(b)) => *b,
            Some(_) => false,
            None => !self.require_publish,
        };
        let matches = |(key, values): (&String, &Vec<String>)| {
            lookup(fields, key).is_some_and(|field| matches_value(field, values))
        };
        publish
            && fields
                .get("visibility")
                .is_none_or(|v| matches_value(v, &self.levels))
            && self.include.iter().all(matches)
            && !self.exclude.iter().any(matches)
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
                        key.split('.').next(),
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

fn remove_comments(path: &str, body: &str, skipped: usize) -> Result<String, Diagnostic> {
    if !body.contains("%%") {
        return Ok(body.into());
    }
    let ranges = literals(body);
    let mut output = String::new();
    let mut copied = 0;
    let mut opening = None;
    for (offset, _) in body.match_indices("%%") {
        if in_code(&ranges, offset) {
            continue;
        }
        if let Some(start) = opening.take() {
            output.extend(body[start..offset].chars().filter(|c| *c == '\n'));
            copied = offset + 2;
        } else {
            output.push_str(&body[copied..offset]);
            opening = Some(offset);
        }
    }
    if let Some(start) = opening {
        let line = skipped + body[..start].matches('\n').count() + 1;
        return Err(failure(
            path,
            line,
            "comment",
            "close this Obsidian comment with %%",
        ));
    }
    output.push_str(&body[copied..]);
    Ok(output)
}

/// Remove excluded text before Markdown can resolve reference definitions or footnotes.
/// Keep line numbers stable. A malformed directive fails closed even when nested.
pub(super) fn sections(
    path: &str,
    body: &str,
    skipped: usize,
    profile: &Profile,
) -> Result<String, Diagnostic> {
    let body = remove_comments(path, body, skipped)?;
    if !body.contains(":::") {
        return Ok(body);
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
    Ok(out)
}
