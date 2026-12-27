//! `json.loads` / `json.dumps` with Python's ordering, number and escaping behaviour.

use crate::float;
pub use crate::json_parse::{ParseError, loads};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    /// Decimal digits of an integer outside `i64`.
    BigInt(String),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Object(Object),
}

/// Insertion-ordered `dict`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Object(pub Vec<(String, Value)>);

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `d[key] = value`: an existing key keeps its position.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Value>) {
        let (key, value) = (key.into(), value.into());
        match self.get_mut(&key) {
            Some(slot) => *slot = value,
            None => self.0.push((key, value)),
        }
    }

    /// `d.pop(key, None)`.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let index = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(index).1)
    }
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            _ => None,
        }
    }

    /// `bool(value)`.
    pub fn is_truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::BigInt(_) => true,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => !o.0.is_empty(),
        }
    }
}

macro_rules! value_from {
    ($($ty:ty => |$x:ident| $body:expr),* $(,)?) => {
        $(impl From<$ty> for Value { fn from($x: $ty) -> Self { $body } })*
    };
}

value_from! {
    bool => |x| Value::Bool(x),
    i64 => |x| Value::Int(x),
    f64 => |x| Value::Float(x),
    &str => |x| Value::Str(x.to_owned()),
    String => |x| Value::Str(x),
    Vec<Value> => |x| Value::Array(x),
    Object => |x| Value::Object(x),
}

/// `json.dumps(value, indent=indent, sort_keys=sort_keys)`.
pub fn dumps(value: &Value, indent: usize, sort_keys: bool) -> String {
    let mut out = String::new();
    write_value(&mut out, value, indent, sort_keys, 0);
    out
}

/// Appends `value` as `dumps` writes it `depth` levels down.
pub fn write_value(out: &mut String, value: &Value, indent: usize, sort: bool, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::BigInt(s) => out.push_str(s),
        Value::Float(f) if f.is_nan() => out.push_str("NaN"),
        Value::Float(f) if f.is_infinite() => {
            out.push_str(if *f > 0.0 { "Infinity" } else { "-Infinity" });
        }
        Value::Float(f) => out.push_str(&float::repr(*f)),
        Value::Str(s) => write_string(out, s),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                separator(out, i, indent, depth + 1);
                write_value(out, item, indent, sort, depth + 1);
            }
            newline(out, indent, depth);
            out.push(']');
        }
        Value::Object(o) if o.0.is_empty() => out.push_str("{}"),
        Value::Object(o) => {
            let mut entries: Vec<_> = o.0.iter().collect();
            if sort {
                entries.sort_by(|a, b| a.0.cmp(&b.0));
            }
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                separator(out, i, indent, depth + 1);
                write_string(out, key);
                out.push_str(": ");
                write_value(out, item, indent, sort, depth + 1);
            }
            newline(out, indent, depth);
            out.push('}');
        }
    }
}

/// Appends what comes before item number `index` of a container.
pub fn separator(out: &mut String, index: usize, indent: usize, depth: usize) {
    if index > 0 {
        out.push(',');
    }
    newline(out, indent, depth);
}

pub fn newline(out: &mut String, indent: usize, depth: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n(' ', indent * depth));
}

pub fn write_string(out: &mut String, s: &str) {
    use std::fmt::Write;
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{unit:04x}").expect("writing to a String");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dumps_matches_python() {
        let v = loads(r#"{"b": [1, 2.50, []], "a": {"x": "é😀\u007f/"}, "n": {}, "b2": null}"#).unwrap();
        let want = "{\n  \"b\": [\n    1,\n    2.5,\n    []\n  ],\n  \"a\": {\n    \"x\": \
                    \"\\u00e9\\ud83d\\ude00\\u007f/\"\n  },\n  \"n\": {},\n  \"b2\": null\n}";
        assert_eq!(dumps(&v, 2, false), want);
    }

    #[test]
    fn duplicate_keys_keep_first_position_and_last_value() {
        let v = loads(r#"{"a": 1, "b": 2, "a": 3}"#).unwrap();
        assert_eq!(dumps(&v, 0, false), "{\n\"a\": 3,\n\"b\": 2\n}");
    }
}
