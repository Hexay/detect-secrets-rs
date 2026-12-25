//! Built-in regexes, compiled when first used: most runs need only a few of them.

use std::borrow::Cow;
use std::ops::Deref;
use std::sync::OnceLock;

use pyre::Regex;

pub struct LazyRegex {
    pattern: Cow<'static, str>,
    flags: u32,
    compiled: OnceLock<Regex>,
}

impl LazyRegex {
    pub fn new(pattern: impl Into<Cow<'static, str>>, flags: u32) -> Self {
        LazyRegex { pattern: pattern.into(), flags, compiled: OnceLock::new() }
    }
}

impl Deref for LazyRegex {
    type Target = Regex;

    fn deref(&self) -> &Regex {
        self.compiled.get_or_init(|| Regex::new(&self.pattern, self.flags).expect("built-in regex"))
    }
}
