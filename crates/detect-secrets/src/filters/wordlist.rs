//! `filters.wordlist` (upstream's `word_list` extra).

use aho_corasick::AhoCorasick;
use pycompat::json::{Object, Value};
use pycompat::text::{decode_text, readlines, strip};
use sha1::{Digest, Sha1};

use crate::crash::{Result, Stop, crash, key_error};
use crate::settings::string;

pub struct WordList(AhoCorasick);

/// `initialize`: the filter configuration that ends up in the baseline.
pub fn describe(filename: &str, min_length: Value) -> Result<Object> {
    let mut config = Object::new();
    config.insert("min_length", min_length);
    config.insert("file_name", filename);
    config.insert("file_hash", file_hash(filename)?);
    Ok(config)
}

pub fn file_hash(filename: &str) -> Result<String> {
    let digest = Sha1::digest(read(filename)?);
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn read(filename: &str) -> Result<Vec<u8>> {
    std::fs::read(filename).map_err(|e| Stop::Crash(format!("OSError: {e}: '{filename}'")))
}

impl WordList {
    pub fn from_config(config: &Object) -> Result<Self> {
        let required = |key: &str| config.get(key).ok_or_else(|| key_error(key));
        let min_length = required("min_length")?.as_f64().unwrap_or(0.0);
        let Some(text) = decode_text(read(string(required("file_name")?)?)?) else {
            return crash("UnicodeDecodeError: word list is not UTF-8");
        };
        let lower = text.to_lowercase();
        let words: Vec<&str> =
            readlines(&lower).into_iter().map(strip).filter(|w| w.chars().count() as f64 >= min_length).collect();
        if words.is_empty() {
            return crash("AttributeError: Not an Aho-Corasick automaton yet");
        }
        AhoCorasick::new(words).map(WordList).map_err(|e| Stop::Crash(e.to_string()))
    }

    pub fn matches(&self, secret: &str) -> bool {
        self.0.is_match(&secret.to_lowercase())
    }
}
