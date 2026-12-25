//! Tags and the implicit resolvers of `yaml.resolver.Resolver`.

use crate::timestamp;

/// A resolved tag. The `Foreign*` ones have no constructor; only their suffix matters to detect-secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Null,
    Bool,
    Int,
    Float,
    Binary,
    Timestamp,
    Omap,
    Pairs,
    Set,
    Str,
    Seq,
    Map,
    Merge,
    Value,
    ForeignMap,
    ForeignStr,
    ForeignBinary,
    Foreign,
}

impl Tag {
    pub fn new(tag: &str) -> Self {
        match tag.strip_prefix("tag:yaml.org,2002:") {
            Some("null") => Tag::Null,
            Some("bool") => Tag::Bool,
            Some("int") => Tag::Int,
            Some("float") => Tag::Float,
            Some("binary") => Tag::Binary,
            Some("timestamp") => Tag::Timestamp,
            Some("omap") => Tag::Omap,
            Some("pairs") => Tag::Pairs,
            Some("set") => Tag::Set,
            Some("str") => Tag::Str,
            Some("seq") => Tag::Seq,
            Some("map") => Tag::Map,
            Some("merge") => Tag::Merge,
            Some("value") => Tag::Value,
            _ if tag.ends_with(":map") => Tag::ForeignMap,
            _ if tag.ends_with(":str") => Tag::ForeignStr,
            _ if tag.ends_with(":binary") => Tag::ForeignBinary,
            _ => Tag::Foreign,
        }
    }

    pub fn is_map(self) -> bool {
        matches!(self, Tag::Map | Tag::ForeignMap)
    }

    pub fn is_text(self) -> bool {
        matches!(self, Tag::Str | Tag::Binary | Tag::ForeignStr | Tag::ForeignBinary)
    }

    /// The tag a plain scalar gets from its text.
    pub fn of_plain(text: &str) -> Self {
        let Some(&first) = text.as_bytes().first() else { return Tag::Null };
        // `$` also matches before a final newline.
        let body = text.strip_suffix('\n').unwrap_or(text);
        match first {
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let b = body.as_bytes();
                if is_float(b) {
                    Tag::Float
                } else if first != b'.' && is_int(b) {
                    Tag::Int
                } else if first.is_ascii_digit() && timestamp::is_implicit(text) {
                    Tag::Timestamp
                } else {
                    Tag::Str
                }
            }
            b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O' | b'~' | b'<' | b'=' => {
                match body {
                    "yes" | "Yes" | "YES" | "no" | "No" | "NO" | "true" | "True" | "TRUE" | "false" | "False"
                    | "FALSE" | "on" | "On" | "ON" | "off" | "Off" | "OFF" => Tag::Bool,
                    "~" | "null" | "Null" | "NULL" => Tag::Null,
                    "<<" => Tag::Merge,
                    "=" => Tag::Value,
                    _ => Tag::Str,
                }
            }
            b'!' | b'&' | b'*' if body.len() == 1 => Tag::Foreign,
            _ => Tag::Str,
        }
    }
}

fn split_run(b: &[u8], accepted: impl Fn(u8) -> bool) -> (&[u8], &[u8]) {
    b.split_at(b.iter().take_while(|&&c| accepted(c)).count())
}

fn unsigned(b: &[u8]) -> &[u8] {
    b.strip_prefix(b"-").or(b.strip_prefix(b"+")).unwrap_or(b)
}

fn is_digit_or_underscore(c: u8) -> bool {
    c.is_ascii_digit() || c == b'_'
}

/// What follows `(?::[0-5]?[0-9])+`, or `None` when it does not match.
fn after_sexagesimal(mut b: &[u8]) -> Option<&[u8]> {
    let mut matched = false;
    while let [b':', rest @ ..] = b {
        b = match rest {
            [b'0'..=b'5', b'0'..=b'9', rest @ ..] | [b'0'..=b'9', rest @ ..] => rest,
            _ => return None,
        };
        matched = true;
    }
    matched.then_some(b)
}

/// `(?:[eE][-+][0-9]+)?` up to the end.
fn is_exponent_or_end(b: &[u8]) -> bool {
    match b {
        [] => true,
        [b'e' | b'E', b'-' | b'+', digits @ ..] => !digits.is_empty() && digits.iter().all(u8::is_ascii_digit),
        _ => false,
    }
}

fn is_float(b: &[u8]) -> bool {
    let body = unsigned(b);
    match body {
        [b'.', rest @ ..] => match rest {
            b"inf" | b"Inf" | b"INF" => true,
            _ if body.len() != b.len() => false,
            b"nan" | b"NaN" | b"NAN" => true,
            [b'0'..=b'9', ..] => is_exponent_or_end(split_run(rest, is_digit_or_underscore).1),
            _ => false,
        },
        [b'0'..=b'9', ..] => match split_run(body, is_digit_or_underscore).1 {
            [b'.', rest @ ..] => is_exponent_or_end(split_run(rest, is_digit_or_underscore).1),
            rest => match after_sexagesimal(rest) {
                Some([b'.', rest @ ..]) => rest.iter().all(|&c| is_digit_or_underscore(c)),
                _ => false,
            },
        },
        _ => false,
    }
}

fn is_int(b: &[u8]) -> bool {
    let all = |digits: &[u8], accepted: fn(u8) -> bool| !digits.is_empty() && digits.iter().all(|&c| accepted(c));
    match unsigned(b) {
        [b'0'] => true,
        [b'0', b'b', rest @ ..] => all(rest, |c| matches!(c, b'0' | b'1' | b'_')),
        [b'0', b'x', rest @ ..] => all(rest, |c| c.is_ascii_hexdigit() || c == b'_'),
        [b'0', rest @ ..] => all(rest, |c| matches!(c, b'0'..=b'7' | b'_')),
        body @ [b'1'..=b'9', ..] => {
            let rest = split_run(body, is_digit_or_underscore).1;
            rest.is_empty() || after_sexagesimal(rest).is_some_and(<[u8]>::is_empty)
        }
        _ => false,
    }
}
