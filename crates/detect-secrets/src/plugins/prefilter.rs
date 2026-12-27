//! Rules out plugins that cannot match a line, from text and run lengths that every match must contain.
//!
//! Requirements are written in ASCII, but `re` folds some other letters onto ASCII ones, and `\d` accepts digits of
//! other scripts. Lines with such characters go to every plugin.

use super::Plugin;
pub use super::needles::Mask;
use super::needles::Needles;
use super::requirements::{REQUIREMENTS, Requirement, has_token};

/// Whether a non-ASCII character can stand in for an ASCII one: dotted and dotless i, long s, Kelvin sign, digits.
pub fn acts_as_ascii(c: char) -> bool {
    !c.is_ascii() && (matches!(c, '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}') || c.is_numeric())
}

/// Cut short after three letters, since every needle adds to the time it takes to start.
fn vendor_needles(vendor: &'static str) -> impl Iterator<Item = String> {
    ["", "_", "-"].into_iter().flat_map(move |separator| {
        ["api", "key", "pw", "pas", "tok"].into_iter().map(move |word| format!("{vendor}{separator}{word}"))
    })
}

pub struct Prefilter {
    needles: Needles,
    requirements: Vec<&'static Requirement>,
    all: Mask,
    /// Plugins without required text.
    textless: Mask,
}

impl Prefilter {
    pub fn new(plugins: &[Plugin]) -> Self {
        let mut any_case = Vec::new();
        let mut exact = Vec::new();
        let mut requirements = Vec::new();
        let mut textless = 0;
        for (i, plugin) in plugins.iter().enumerate() {
            let found = REQUIREMENTS.iter().find(|r| r.plugin == plugin.name());
            let requirement = found.expect("every built-in plugin has an entry");
            if requirement.exact.is_empty() && requirement.ignoring_case.is_empty() {
                textless |= 1 << i;
            }
            exact.extend(requirement.exact.iter().map(|&text| (text, 1 << i)));
            any_case.extend(requirement.ignoring_case.iter().map(|&text| (text.to_owned(), 1 << i)));
            any_case.extend(requirement.vendors.iter().flat_map(|v| vendor_needles(v)).map(|text| (text, 1 << i)));
            requirements.push(requirement);
        }
        let all = ((1u64 << plugins.len()) - 1) as Mask;
        Prefilter { needles: Needles::new(&any_case, &exact), requirements, all, textless }
    }

    /// The plugins that may find something in `line`.
    pub fn candidates(&self, line: &str) -> Mask {
        if !line.is_ascii() && line.chars().any(acts_as_ascii) {
            return self.all;
        }
        let bytes = line.as_bytes();
        let mut candidates = self.textless | self.needles.plugins(bytes);
        for i in bits(candidates) {
            let Requirement { min_run, also, .. } = *self.requirements[i];
            if bytes.len() < min_run || !also(bytes) || min_run > 0 && !has_token(bytes, min_run) {
                candidates &= !(1 << i);
            }
        }
        candidates
    }
}

/// Indices of the set bits, lowest first.
pub fn bits(mut mask: Mask) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let index = mask.trailing_zeros() as usize;
        (mask != 0).then(|| {
            mask &= mask - 1;
            index
        })
    })
}

#[cfg(test)]
mod tests {
    use pycompat::json::Object;
    use pycompat::text::{decode_text, readlines, rstrip};

    use super::*;
    use crate::filetype::FileType;
    use crate::plugins::keyword::Keyword;
    use crate::plugins::{BUILTIN, build};

    /// Compares the shortcuts inside the keyword plugin with running each regex on its own.
    fn check_keywords(keyword: &Keyword, line: &str) {
        for filetype in FILETYPES {
            let mut found = Vec::new();
            keyword.analyze(filetype, line, &mut found);
            assert_eq!(found, keyword.analyze_plainly(filetype, line), "{line:?}");
        }
    }

    const FILETYPES: [FileType; 5] =
        [FileType::Other, FileType::Yaml, FileType::Go, FileType::CommonC, FileType::CPlusPlus];

    fn check(plugins: &[Plugin], prefilter: &Prefilter, line: &str) {
        let candidates = prefilter.candidates(line);
        for i in bits(prefilter.all & !candidates) {
            for filetype in FILETYPES {
                let found = plugins[i].analyze_line(filetype, line, false);
                assert!(found.is_empty(), "{} skipped {line:?}", plugins[i].name());
                if plugins[i].name() != "KeywordDetector" {
                    break;
                }
            }
        }
    }

    fn all_plugins() -> Vec<Plugin> {
        let mut config = Object::new();
        BUILTIN.iter().for_each(|spec| config.insert(spec.name, Object::new()));
        build(&config).unwrap()
    }

    #[test]
    fn knows_every_character_that_acts_as_ascii() {
        let folded = pyre::Regex::new(r"[\x00-\x7f]", pyre::IGNORECASE).unwrap();
        let digit = pyre::Regex::new(r"\d", 0).unwrap();
        for c in ('\u{80}'..=char::MAX).filter(|&c| !acts_as_ascii(c)) {
            let text = c.to_string();
            assert!(!folded.is_match(&text) && !digit.is_match(&text), "{c:?}");
        }
    }

    /// Lists files in `PREFILTER_FILES`, one path per line, and checks every line of them.
    #[test]
    #[ignore = "needs a corpus"]
    fn skipped_plugins_find_nothing() {
        let plugins = all_plugins();
        let prefilter = Prefilter::new(&plugins);
        let keyword_index = plugins.iter().position(|p| p.name() == "KeywordDetector").unwrap();
        let list = std::fs::read_to_string(std::env::var("PREFILTER_FILES").unwrap()).unwrap();
        let keyword = Keyword::new(None).unwrap();
        let mut count = 0;
        for text in list.lines().filter_map(|path| decode_text(std::fs::read(path).ok()?)) {
            for line in readlines(&text) {
                let line = rstrip(line);
                check(&plugins, &prefilter, line);
                if prefilter.candidates(line) & 1 << keyword_index != 0 {
                    check_keywords(&keyword, line);
                }
                count += 1;
            }
        }
        println!("{count} lines");
        assert!(count > 0);
    }
}
