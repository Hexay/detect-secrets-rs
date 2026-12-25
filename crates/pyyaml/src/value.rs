//! Constructed Python objects, computed from their nodes on demand.

use crate::compose::NodeId;
use crate::number::Int;
use crate::timestamp::{Date, DateTime};
use crate::{Failure, Result};
use std::borrow::Cow;

#[derive(Debug)]
pub enum Value<'d> {
    None,
    Bool(bool),
    Int(Int),
    /// `nan`: identity of a NaN object, 0 for the one PyYAML shares.
    Float { value: f64, nan: NodeId },
    Str(&'d str),
    Bytes(Vec<u8>),
    Date(Date),
    DateTime(DateTime),
    List,
    Dict,
    Set,
}

/// `hash` and `==` of a hashable value: `1 == 1.0 == True`.
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum Key<'d> {
    None,
    Int(Int),
    Float(u64),
    Nan(NodeId),
    Str(&'d str),
    Bytes(Vec<u8>),
    Date(Date),
    Instant(i64, bool),
}

impl<'d> Value<'d> {
    /// The key, or the type name of an unhashable value.
    pub fn key(&self) -> std::result::Result<Key<'d>, &'static str> {
        Ok(match self {
            Value::None => Key::None,
            Value::Bool(b) => Key::Int(Int::from_f64(f64::from(*b))),
            Value::Int(n) => Key::Int(n.clone()),
            &Value::Float { value, nan } if value.is_nan() => Key::Nan(nan),
            &Value::Float { value, .. } if value.is_finite() && value.fract() == 0.0 => Key::Int(Int::from_f64(value)),
            Value::Float { value, .. } => Key::Float(value.to_bits()),
            Value::Str(s) => Key::Str(s),
            Value::Bytes(b) => Key::Bytes(b.clone()),
            Value::Date(d) => Key::Date(*d),
            Value::DateTime(t) => {
                let (micros, is_utc) = t.instant();
                Key::Instant(micros, is_utc)
            }
            Value::List | Value::Dict | Value::Set => return Err(self.type_name()),
        })
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::None => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float { .. } => "float",
            Value::Str(_) => "str",
            Value::Bytes(_) => "bytes",
            Value::Date(_) => "datetime.date",
            Value::DateTime(_) => "datetime.datetime",
            Value::List => "list",
            Value::Dict => "dict",
            Value::Set => "set",
        }
    }

    /// `str(value)` of a hashable value.
    pub fn display(&self) -> Result<Cow<'d, str>> {
        Ok(match self {
            Value::Str(s) => Cow::Borrowed(*s),
            Value::None => "None".into(),
            Value::Bool(b) => if *b { "True" } else { "False" }.into(),
            Value::Int(n) => n.decimal()?.into(),
            Value::Float { value, .. } => pycompat::float::repr(*value).into(),
            Value::Date(d) => d.to_string().into(),
            Value::DateTime(t) => t.to_string().into(),
            Value::Bytes(_) | Value::List | Value::Dict | Value::Set => {
                unreachable!("such keys are wrapped or rejected as unhashable")
            }
        })
    }
}

/// `base64.decodebytes(text.encode('ascii'))`: characters outside the alphabet are skipped, and so is
/// padding that more data follows.
pub fn decode_base64(text: &str) -> Result<Vec<u8>> {
    if !text.is_ascii() {
        return Err(Failure::Parsing);
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut position, mut pads, mut left) = (0, 0, 0u8);
    for b in text.bytes() {
        let digit = match b {
            b'=' => {
                pads += usize::from(position >= 2);
                continue;
            }
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        pads = 0;
        match position {
            1 => out.push(left << 2 | digit >> 4),
            2 => out.push(left << 4 | digit >> 2),
            3 => out.push(left << 6 | digit),
            _ => {}
        }
        left = digit;
        position = (position + 1) % 4;
    }
    if position == 0 || position + pads >= 4 { Ok(out) } else { Err(Failure::Parsing) }
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = (0..3).fold(0u32, |n, i| n << 8 | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let digit = ALPHABET[(bits >> (18 - 6 * i) & 63) as usize] as char;
            out.push(if i <= chunk.len() { digit } else { '=' });
        }
    }
    out
}
