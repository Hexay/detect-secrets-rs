//! The parts of `urllib.parse.urlparse` that detect-secrets reads: `scheme` and `path`.

use std::net::Ipv6Addr;

#[derive(Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    /// Still includes `;params` for schemes where urlparse would split them off; `file` is not one of those.
    pub path: String,
}

/// `None` is `ValueError`.
pub fn parse(url: &str) -> Option<Url> {
    let mut rest = url.trim_start_matches(|c| c <= ' ').replace(['\t', '\r', '\n'], "");
    let mut scheme = String::new();
    if let Some(colon) = rest.find(':')
        && rest.starts_with(|c: char| c.is_ascii_alphabetic())
        && rest[..colon].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        scheme = rest[..colon].to_ascii_lowercase();
        rest.drain(..=colon);
    }
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let (netloc, path) = after.split_at(end);
        if !is_valid_netloc(netloc) {
            return None;
        }
        rest = path.to_owned();
    }
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    rest.truncate(end);
    Some(Url { scheme, path: rest })
}

fn is_valid_netloc(netloc: &str) -> bool {
    let (open, close) = (netloc.contains('['), netloc.contains(']'));
    open == close && (!open || has_valid_brackets(netloc)) && !netloc.contains(expands_to_delimiter)
}

/// Characters whose NFKC form contains one of `/?#@:`.
fn expands_to_delimiter(c: char) -> bool {
    matches!(
        c,
        '\u{2047}'..='\u{2049}'
            | '\u{2100}'..='\u{2101}'
            | '\u{2105}'..='\u{2106}'
            | '\u{2a74}'
            | '\u{fe13}'
            | '\u{fe16}'
            | '\u{fe55}'..='\u{fe56}'
            | '\u{fe5f}'
            | '\u{fe6b}'
            | '\u{ff03}'
            | '\u{ff0f}'
            | '\u{ff1a}'
            | '\u{ff1f}'..='\u{ff20}'
    )
}

fn has_valid_brackets(netloc: &str) -> bool {
    let host = netloc.rsplit_once('@').map_or(netloc, |(_, host)| host);
    let hostname = match host.split_once('[') {
        Some((before, bracketed)) => {
            let (hostname, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !before.is_empty() || !(port.is_empty() || port.starts_with(':')) {
                return false;
            }
            hostname
        }
        None => host.split_once(':').map_or(host, |(name, _)| name),
    };
    if let Some(future) = hostname.strip_prefix('v') {
        return future.split_once('.').is_some_and(|(version, address)| {
            !version.is_empty()
                && version.bytes().all(|b| b.is_ascii_hexdigit())
                && !address.is_empty()
                && !address.contains('\n')
        });
    }
    let (address, scope) = hostname.split_once('%').map_or((hostname, None), |(a, s)| (a, Some(s)));
    address.parse::<Ipv6Addr>().is_ok() && scope.is_none_or(|s| !s.is_empty() && !s.contains('%'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_and_path() {
        let get = |u| parse(u).map(|u| (u.scheme, u.path));
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(get(" FILE://a/b.py::c?x"), pair("file", "/b.py::c"));
        assert_eq!(get("a.b::c"), pair("a.b", ":c"));
        assert_eq!(get("a/b::c"), pair("", "a/b::c"));
        assert_eq!(get("http://[::1"), None);
        assert_eq!(get("http://[1.2.3.4]/"), None);
        assert_eq!(get("http://[::1]:80/x"), pair("http", "/x"));
    }
}
