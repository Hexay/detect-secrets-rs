//! Rules out plugins that cannot match a line, from text and run lengths that every match must contain.
//!
//! Requirements only hold for ASCII lines: `re` folds some non-ASCII letters onto ASCII ones, and `\d` accepts digits
//! of other scripts. Such lines go to every plugin.

use aho_corasick::{AhoCorasick, MatchKind};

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
    Requirement { plugin: "CloudantDetector", ignoring_case: &["cl"], min_run: 24, ..ANY },
    Requirement { plugin: "DiscordBotTokenDetector", min_run: 27, also: has_dots_around_six, ..ANY },
    Requirement {
        plugin: "GitHubTokenDetector",
        exact: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        min_run: 40,
        ..ANY
    },
    Requirement {
        plugin: "GitLabTokenDetector",
        exact: &[
            "glpat-", "gldt-", "glft-", "glsoat-", "glrt-", "GR1348941", "glcbt-", "glimt-", "glptt-", "glagent-",
            "gloas-",
        ],
        ..ANY
    },
    Requirement { plugin: "Base64HighEntropyString", also: has_quotes, ..ANY },
    Requirement { plugin: "HexHighEntropyString", also: has_quotes, ..ANY },
    Requirement {
        plugin: "IbmCloudIamDetector",
        ignoring_case: &["key", "pwd", "pass", "token"],
        min_run: 44,
        ..ANY
    },
    Requirement { plugin: "IbmCosHmacDetector", ignoring_case: &["secret"], min_run: 48, ..ANY },
    Requirement { plugin: "IPPublicDetector", also: has_digits_around_dot, ..ANY },
    Requirement { plugin: "JwtTokenDetector", exact: &["eyJ"], ..ANY },
    Requirement {
        plugin: "KeywordDetector",
        ignoring_case: &[
            "apikey", "api_key", "authkey", "auth_key", "servicekey", "service_key", "accountkey", "account_key",
            "dbkey", "db_key", "databasekey", "database_key", "privkey", "priv_key", "privatekey", "private_key",
            "clientkey", "client_key", "dbpass", "db_pass", "databasepass", "database_pass", "keypass", "key_pass",
            "password", "passwd", "pwd", "secret", "contrasena",
        ],
        ..ANY
    },
    Requirement { plugin: "MailchimpDetector", exact: &["-us"], min_run: 36, ..ANY },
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

fn has_quotes(line: &[u8]) -> bool {
    line.iter().any(|b| matches!(b, b'"' | b'\''))
}

fn has_dots_around_six(line: &[u8]) -> bool {
    line.windows(8).any(|w| w[0] == b'.' && w[7] == b'.')
}

fn has_digits_around_dot(line: &[u8]) -> bool {
    line.windows(3).any(|w| w[1] == b'.' && w[0].is_ascii_digit() && w[2].is_ascii_digit())
}

fn has_digit_before_colon(line: &[u8]) -> bool {
    line.windows(2).any(|w| w[1] == b':' && w[0].is_ascii_digit())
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
        if !line.is_ascii() {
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
            let is_long_enough =
                requirement.min_run == 0 || *run.get_or_insert_with(|| longest_run(bytes)) >= requirement.min_run;
            if !is_long_enough || !(requirement.also)(bytes) {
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
    use crate::plugins::{BUILTIN, build};

    fn check(plugins: &[Plugin], prefilter: &Prefilter, line: &str) {
        let candidates = prefilter.candidates(line);
        for i in bits(prefilter.all & !candidates) {
            for filetype in [FileType::Other, FileType::Yaml, FileType::Go, FileType::CommonC, FileType::CPlusPlus] {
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

    /// Lists files in `PREFILTER_FILES`, one path per line, and checks every line of them.
    #[test]
    #[ignore = "needs a corpus"]
    fn skipped_plugins_find_nothing() {
        let plugins = all_plugins();
        let prefilter = Prefilter::new(&plugins);
        let list = std::fs::read_to_string(std::env::var("PREFILTER_FILES").unwrap()).unwrap();
        let mut count = 0;
        for text in list.lines().filter_map(|path| decode_text(std::fs::read(path).ok()?)) {
            for line in readlines(&text) {
                check(&plugins, &prefilter, rstrip(line));
                count += 1;
            }
        }
        println!("{count} lines");
        assert!(count > 0);
    }
}
