//! `core.potential_secret.PotentialSecret`.

use pycompat::json::{Object, Value};
use pycompat::path::to_local;
use sha1::{Digest, Sha1};

use crate::crash::{Result, crash, key_error};

#[derive(Debug, Clone)]
pub struct Secret {
    pub kind: String,
    pub filename: String,
    pub hash: String,
    pub value: Option<String>,
    pub line_number: i64,
    /// Baselines may hold any JSON here, and it is written back unchanged.
    pub is_secret: Value,
    pub is_verified: Value,
}

/// The fields upstream compares and hashes on.
pub type Identity<'a> = (&'a str, &'a str, &'a str);

impl Secret {
    pub fn new(kind: &str, filename: &str, value: &str, line_number: usize, is_verified: bool) -> Self {
        Secret {
            kind: kind.to_owned(),
            filename: filename.to_owned(),
            hash: hash_secret(value),
            value: Some(value.to_owned()),
            line_number: line_number as i64,
            is_secret: Value::Null,
            is_verified: Value::Bool(is_verified),
        }
    }

    pub fn identity(&self) -> Identity<'_> {
        (&self.filename, &self.hash, &self.kind)
    }

    /// `load_secret_from_dict({'filename': filename, **item})`.
    pub fn from_json(filename: &str, item: &Object) -> Result<Self> {
        let required = |key: &str| item.get(key).map(to_str).ok_or_else(|| key_error(key));
        let filename = item.get("filename").map_or_else(|| filename.to_owned(), to_str);
        Ok(Secret {
            kind: required("type")?,
            filename: to_local(&filename),
            hash: required("hashed_secret")?,
            value: None,
            line_number: match item.get("line_number") {
                None => 0,
                Some(Value::Int(n)) => *n,
                Some(_) => return crash("TypeError: line_number is not an integer"),
            },
            is_secret: item.get("is_secret").cloned().unwrap_or(Value::Null),
            is_verified: item.get("is_verified").cloned().unwrap_or(Value::Bool(false)),
        })
    }

    pub fn json(&self, with_line_number: bool) -> Object {
        let mut out = Object::new();
        out.insert("type", self.kind.as_str());
        out.insert("filename", self.filename.as_str());
        out.insert("hashed_secret", self.hash.as_str());
        out.insert("is_verified", self.is_verified.clone());
        if with_line_number && self.line_number != 0 {
            out.insert("line_number", self.line_number);
        }
        if self.is_secret != Value::Null {
            out.insert("is_secret", self.is_secret.clone());
        }
        out
    }
}

/// `str(value)` for the scalar types a baseline holds.
fn to_str(value: &Value) -> String {
    match value {
        Value::Str(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => pycompat::json::dumps(other, 0, false),
    }
}

pub fn hash_secret(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha1::digest(value.as_bytes());
    let mut out = String::with_capacity(40);
    for byte in digest {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 15)] as char);
    }
    out
}
