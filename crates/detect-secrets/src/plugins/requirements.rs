//! What a line must contain for each plugin to find something in it.

use memchr::{memchr_iter, memchr2, memchr2_iter};

pub struct Requirement {
    pub plugin: &'static str,
    /// Alternatives, of which a match contains at least one. Empty if there is no such text.
    pub exact: &'static [&'static str],
    pub ignoring_case: &'static [&'static str],
    /// Names that, ignoring case, may also come before `[_-]?(api|key|pw|pass|token)`.
    pub vendors: &'static [&'static str],
    /// Length of the longest run of `[A-Za-z0-9_-]` a match contains.
    pub min_run: usize,
    pub also: fn(&[u8]) -> bool,
}

const ANY: Requirement =
    Requirement { plugin: "", exact: &[], ignoring_case: &[], vendors: &[], min_run: 0, also: |_| true };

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

pub const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        plugin: "ArtifactoryDetector",
        exact: &[
            "AKC", "AP0", "AP1", "AP2", "AP3", "AP4", "AP5", "AP6", "AP7", "AP8", "AP9", "APA", "APB", "APC", "APD",
            "APE", "APF",
        ],
        min_run: 11,
        also: has_artifactory_start,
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
    Requirement {
        plugin: "CloudantDetector",
        ignoring_case: &["cloudant"],
        vendors: &["cl", "clou"],
        also: |line| has_run(line, 24, |b| b.is_ascii_alphanumeric()),
        ..ANY
    },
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
    Requirement { plugin: "SoftlayerDetector", ignoring_case: &["softlayer", "sl__", "sl_-", "sl-_", "sl--"], vendors: &["sl"], min_run: 64, ..ANY },
    Requirement { plugin: "SquareOAuthDetector", exact: &["sq0csp-"], ..ANY },
    Requirement { plugin: "StripeDetector", exact: &["k_live_"], ..ANY },
    Requirement { plugin: "TelegramBotTokenDetector", min_run: 35, also: has_digit_before_colon, ..ANY },
    Requirement { plugin: "TwilioKeyDetector", exact: &["AC", "SK"], also: has_twilio_key, ..ANY },
];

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

/// `AKC` or `AP` at the start of the line, or after `[\s=:"]`.
fn has_artifactory_start(line: &[u8]) -> bool {
    memchr_iter(b'A', line).any(|i| {
        matches!(line.get(i + 1), Some(b'K' | b'P'))
            && (i == 0 || !line[i - 1].is_ascii_graphic() || matches!(line[i - 1], b'=' | b':' | b'"'))
    })
}

/// `(AC|SK)[a-z0-9]{32}`.
fn has_twilio_key(line: &[u8]) -> bool {
    memchr2_iter(b'C', b'K', line).any(|i| {
        i > 0
            && matches!(&line[i - 1..=i], b"AC" | b"SK")
            && line.get(i + 1..i + 33).is_some_and(|key| key.iter().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9')))
    })
}

fn has_digit_before_colon(line: &[u8]) -> bool {
    memchr_iter(b':', line).any(|i| i > 0 && line[i - 1].is_ascii_digit())
}

/// Whether at least `len` bytes in a row belong. Looks at the end of each window first, so it skips most of the line.
fn has_run(line: &[u8], len: usize, belongs: impl Fn(u8) -> bool) -> bool {
    let mut start = 0;
    while let Some(window) = line.get(start..start + len) {
        match window.iter().rposition(|&b| !belongs(b)) {
            Some(i) => start += i + 1,
            None => return true,
        }
    }
    false
}

pub fn has_token(line: &[u8], len: usize) -> bool {
    has_run(line, len, |b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
