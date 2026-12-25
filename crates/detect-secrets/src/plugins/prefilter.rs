//! Rules out plugins that cannot match a line, from text and run lengths that every match must contain.
//!
//! Requirements are written in ASCII, but `re` folds some other letters onto ASCII ones, and `\d` accepts digits of
//! other scripts. Lines with such characters go to every plugin.

use aho_corasick::{AhoCorasick, MatchKind};
use memchr::{memchr_iter, memchr2};

use super::Plugin;

/// One bit per plugin, in plugin order.
pub type Mask = u32;

struct Requirement {
    plugin: &'static str,
    /// Alternatives, of which a match contains at least one. Empty if there is no such text.
    exact: &'static [&'static str],
    ignoring_case: &'static [&'static str],
    /// Length of the longest run of `[A-Za-z0-9_-]` a match contains.
    min_run: usize,
    also: fn(&[u8]) -> bool,
}

const ANY: Requirement = Requirement { plugin: "", exact: &[], ignoring_case: &[], min_run: 0, also: |_| true };

/// Every spelling of the names in `keyword::DENYLIST`; one is cut short before its non-ASCII letter.
pub const SECRET_NAMES: &[&str] = &[
    "apikey",
    "api_key",
    "authkey",
    "auth_key",
    "servicekey",
    "service_key",
    "accountkey",
    "account_key",
    "dbkey",
    "db_key",
    "databasekey",
    "database_key",
    "privkey",
    "priv_key",
    "privatekey",
    "private_key",
    "clientkey",
    "client_key",
    "dbpass",
    "db_pass",
    "databasepass",
    "database_pass",
    "keypass",
    "key_pass",
    "password",
    "passwd",
    "pwd",
    "secret",
    "contrase",
];

const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        plugin: "ArtifactoryDetector",
        exact: &[
            "AKC", "AP0", "AP1", "AP2", "AP3", "AP4", "AP5", "AP6", "AP7", "AP8", "AP9", "APA", "APB", "APC", "APD",
            "APE", "APF",
        ],
        min_run: 11,
        ..ANY
    },
    Requirement {
        plugin: "AWSKeyDetector",
        exact: &["A3T", "ABIA", "ACCA", "AKIA", "ASIA"],
        ignoring_case: &["aws"],
        ..ANY
    },
    Requirement { plugin: "AzureStorageKeyDetector", exact: &["AccountKey="], ..ANY },
    Requirement { plugin: "BasicAuthDetector", exact: &["://"], also: |line| line.contains(&b'@'), ..ANY },
    Requirement { plugin: "CloudantDetector", ignoring_case: &["cl"], also: has_24_alphanumeric, ..ANY },
    Requirement { plugin: "DiscordBotTokenDetector", min_run: 27, also: has_dots_around_six, ..ANY },
    Requirement { plugin: "GitHubTokenDetector", exact: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"], min_run: 40, ..ANY },
    Requirement {
        plugin: "GitLabTokenDetector",
        exact: &[
            "glpat-",
            "gldt-",
            "glft-",
            "glsoat-",
            "glrt-",
            "GR1348941",
            "glcbt-",
            "glimt-",
            "glptt-",
            "glagent-",
            "gloas-",
        ],
        ..ANY
    },
    Requirement { plugin: "Base64HighEntropyString", also: has_quotes, ..ANY },
    Requirement { plugin: "HexHighEntropyString", also: has_quotes, ..ANY },
    Requirement { plugin: "IbmCloudIamDetector", ignoring_case: &["key", "pwd", "pass", "token"], min_run: 44, ..ANY },
    Requirement { plugin: "IbmCosHmacDetector", ignoring_case: &["secret"], min_run: 48, ..ANY },
    Requirement { plugin: "IPPublicDetector", also: has_dotted_quad, ..ANY },
    Requirement { plugin: "JwtTokenDetector", exact: &["eyJ"], ..ANY },
    Requirement { plugin: "KeywordDetector", ignoring_case: SECRET_NAMES, ..ANY },
    Requirement {
        plugin: "MailchimpDetector",
        exact: &["-us0", "-us1", "-us2", "-us3", "-us4", "-us5", "-us6", "-us7", "-us8", "-us9"],
        min_run: 36,
        ..ANY
    },
    Requirement { plugin: "NpmDetector", exact: &["/:_authToken="], ..ANY },
    Requirement { plugin: "OpenAIDetector", exact: &["T3BlbkFJ"], ..ANY },
    Requirement { plugin: "PrivateKeyDetector", exact: &["PRIVATE KEY", "PuTTY-User-Key-File-2"], ..ANY },
    Requirement { plugin: "PypiTokenDetector", exact: &["pypi-Ag"], ..ANY },
    Requirement { plugin: "SendGridDetector", exact: &["SG."], ..ANY },
    Requirement { plugin: "SlackDetector", ignoring_case: &["xox", "hooks.slack.com/services/"], ..ANY },
    Requirement { plugin: "SoftlayerDetector", ignoring_case: &["sl", "softlayer"], min_run: 64, ..ANY },
    Requirement { plugin: "SquareOAuthDetector", exact: &["sq0csp-"], ..ANY },
    Requirement { plugin: "StripeDetector", exact: &["k_live_"], ..ANY },
    Requirement { plugin: "TelegramBotTokenDetector", min_run: 35, also: has_digit_before_colon, ..ANY },
    Requirement { plugin: "TwilioKeyDetector", exact: &["AC", "SK"], min_run: 34, ..ANY },
];

/// Whether a non-ASCII character can stand in for an ASCII one: dotted and dotless i, long s, Kelvin sign, digits.
pub fn acts_as_ascii(c: char) -> bool {
    !c.is_ascii() && (matches!(c, '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}') || c.is_numeric())
}

fn has_quotes(line: &[u8]) -> bool {
    memchr2(b'"', b'\'', line).is_some()
}

fn has_dots_around_six(line: &[u8]) -> bool {
    memchr_iter(b'.', line).any(|i| line.get(i + 7) == Some(&b'.'))
}

/// Four numbers of up to three digits; the first one may be the end of a longer number.
fn has_dotted_quad(line: &[u8]) -> bool {
    let digits = |start: usize| line[start..].iter().take(4).take_while(|b| b.is_ascii_digit()).count();
    memchr_iter(b'.', line).any(|dot| {
        if dot == 0 || !line[dot - 1].is_ascii_digit() {
            return false;
        }
        let second_dot = dot + 1 + digits(dot + 1);
        if line.get(second_dot) != Some(&b'.') {
            return false;
        }
        let third_dot = second_dot + 1 + digits(second_dot + 1);
        line.get(third_dot) == Some(&b'.') && line.get(third_dot + 1).is_some_and(u8::is_ascii_digit)
    })
}

fn has_24_alphanumeric(line: &[u8]) -> bool {
    line.split(|b| !b.is_ascii_alphanumeric()).any(|run| run.len() >= 24)
}

fn has_digit_before_colon(line: &[u8]) -> bool {
    memchr_iter(b':', line).any(|i| i > 0 && line[i - 1].is_ascii_digit())
}

fn longest_run(line: &[u8]) -> usize {
    line.split(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))).map(<[u8]>::len).max().unwrap_or(0)
}

struct Needle {
    /// Set if the case has to match as well.
    exact: Option<&'static [u8]>,
    plugins: Mask,
}

pub struct Prefilter {
    searcher: AhoCorasick,
    needles: Vec<Needle>,
    requirements: Vec<&'static Requirement>,
    all: Mask,
    /// Plugins without required text.
    textless: Mask,
}

impl Prefilter {
    pub fn new(plugins: &[Plugin]) -> Self {
        let mut texts = Vec::new();
        let mut needles = Vec::new();
        let mut requirements = Vec::new();
        let mut textless = 0;
        for (i, plugin) in plugins.iter().enumerate() {
            let found = REQUIREMENTS.iter().find(|r| r.plugin == plugin.name());
            let requirement = found.expect("every built-in plugin has an entry");
            if requirement.exact.is_empty() && requirement.ignoring_case.is_empty() {
                textless |= 1 << i;
            }
            for text in requirement.exact {
                texts.push(*text);
                needles.push(Needle { exact: Some(text.as_bytes()), plugins: 1 << i });
            }
            for text in requirement.ignoring_case {
                texts.push(*text);
                needles.push(Needle { exact: None, plugins: 1 << i });
            }
            requirements.push(requirement);
        }
        let searcher = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .match_kind(MatchKind::Standard)
            .kind(Some(aho_corasick::AhoCorasickKind::DFA))
            .build(&texts)
            .expect("a small fixed set of needles");
        let all = ((1u64 << plugins.len()) - 1) as Mask;
        Prefilter { searcher, needles, requirements, all, textless }
    }

    /// The plugins that may find something in `line`.
    pub fn candidates(&self, line: &str) -> Mask {
        if !line.is_ascii() && line.chars().any(acts_as_ascii) {
            return self.all;
        }
        let bytes = line.as_bytes();
        let mut candidates = self.textless;
        for m in self.searcher.find_overlapping_iter(line) {
            let needle = &self.needles[m.pattern().as_usize()];
            if needle.exact.is_none_or(|text| &bytes[m.start()..m.end()] == text) {
                candidates |= needle.plugins;
            }
        }
        let mut run = None;
        for i in bits(candidates) {
            let requirement = self.requirements[i];
            let mut is_long_enough =
                || requirement.min_run == 0 || *run.get_or_insert_with(|| longest_run(bytes)) >= requirement.min_run;
            if bytes.len() < requirement.min_run || !(requirement.also)(bytes) || !is_long_enough() {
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
