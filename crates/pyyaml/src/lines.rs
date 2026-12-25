//! The second half of `YAMLTransformer.parse_file`: entries to `key: "value"` lines.

use crate::compose::Content;
use crate::construct::Document;
use crate::search::{Entry, Field};
use crate::value::{Key, Value, encode_base64};
use crate::{Result, crash};
use pycompat::text::{is_space, strip};
use std::borrow::Cow;
use std::collections::HashSet;

pub fn render(document: &Document, mut entries: Vec<Entry>, source: &[&str]) -> Result<Vec<String>> {
    entries.sort_by_key(|entry| entry.line);
    let mut lines = Vec::with_capacity(entries.last().map_or(0, |entry| entry.line.max(0) as usize));
    for group in entries.chunk_by(|a, b| a.line == b.line) {
        let line = group[0].line;
        let index = if line > 0 { line - 1 } else { line - 1 + source.len() as i64 };
        let comment = comment(strip(source[index as usize]));
        let mut seen = HashSet::new();
        for entry in group {
            let key = document.field(entry.key)?;
            let value = document.field(entry.value)?;
            let identity = (hashed(&key)?, hashed(&value)?);
            if group.len() > 1 && !seen.insert(identity) {
                continue;
            }
            if (lines.len() as i64) < line - 1 {
                lines.resize(line as usize - 1, String::new());
            }
            let text = quotable(&value)?;
            lines.push(format_line(&key.display()?, &text, comment));
        }
    }
    Ok(lines)
}

impl Document<'_> {
    fn field(&self, field: Field) -> Result<Value<'_>> {
        match field {
            Field::Object(id) => self.value(id),
            Field::ValueText(id) => self.raw_value(id),
            Field::KeyText(id) => Ok(match &self.node(id).content {
                Content::Text(text) => Value::Str(text),
                _ => Value::List,
            }),
        }
    }
}

fn hashed<'d>(value: &Value<'d>) -> Result<Key<'d>> {
    let class = "detect_secrets.transformers.yaml.YAMLValue";
    value.key().or_else(|inner| {
        crash("TypeError", format!("cannot use '{class}' as a set element (unhashable type: '{inner}')"))
    })
}

/// The string on which Python calls `.replace('"', '\\"')`.
fn quotable<'v>(value: &'v Value) -> Result<Cow<'v, str>> {
    match value {
        Value::Str(text) => Ok(Cow::Borrowed(*text)),
        Value::Bytes(bytes) => Ok(encode_base64(bytes).into()),
        Value::Date(_) | Value::DateTime(_) => {
            crash("TypeError", "'str' object cannot be interpreted as an integer")
        }
        other => crash("AttributeError", format!("'{}' object has no attribute 'replace'", other.type_name())),
    }
}

fn format_line(key: &str, value: &str, comment: &str) -> String {
    let mut line = String::with_capacity(key.len() + value.len() + comment.len() + 4);
    line.push_str(key);
    line.push_str(": \"");
    for (i, part) in value.split('"').enumerate() {
        if i > 0 {
            line.push_str("\\\"");
        }
        line.push_str(part);
    }
    line.push('"');
    line.push_str(comment);
    line
}

/// First match of `\s+#[\S ]*`, or an empty string.
fn comment(line: &str) -> &str {
    for (hash, _) in line.match_indices('#') {
        let start = line[..hash].trim_end_matches(is_space).len();
        if start < hash {
            let end = line[hash..].find(|c| c != ' ' && is_space(c)).map_or(line.len(), |len| hash + len);
            return &line[start..end];
        }
    }
    ""
}
