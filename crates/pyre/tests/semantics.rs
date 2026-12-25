//! Spot checks with results taken from CPython 3.14; tools/pyre_fuzz.py is the broad comparison.

use pyre::{ASCII, DOTALL, IGNORECASE, MULTILINE, Regex, VERBOSE};

type Spans = Vec<Option<(usize, usize)>>;

fn search(pattern: &str, flags: u32, hay: &str) -> Option<Spans> {
    Regex::new(pattern, flags).unwrap().search(hay).map(|caps| caps.0)
}

fn all(pattern: &str, flags: u32, hay: &str) -> Vec<(usize, usize)> {
    Regex::new(pattern, flags).unwrap().find_iter(hay).iter().map(|caps| caps.0[0].unwrap()).collect()
}

fn error(pattern: &str) -> String {
    Regex::new(pattern, 0).err().unwrap().to_string()
}

#[test]
fn groups_and_backtracking() {
    assert_eq!(search(r"(a|ab)(c|bcd)(d*)", 0, "abcd"), Some(vec![Some((0, 4)), Some((0, 1)), Some((1, 4)), Some((4, 4))]));
    assert_eq!(search(r"(?:(a)|b)*", 0, "ab"), Some(vec![Some((0, 2)), Some((0, 1))]));
    assert_eq!(search(r"(a)?(?(1)b|c)", 0, "xc"), Some(vec![Some((1, 2)), None]));
    assert_eq!(
        search(r"(((a.)|(?(1)])a)?)(1)", 0, "a1"),
        Some(vec![Some((0, 2)), Some((0, 1)), Some((0, 1)), None, Some((1, 2))])
    );
    assert_eq!(search(r#"(['"])(.*?)\1"#, 0, r#"x='a"b'"#), Some(vec![Some((2, 7)), Some((2, 3)), Some((3, 6))]));
}

#[test]
fn atomic_and_possessive() {
    assert_eq!(search(r"(?>a+)ab", 0, "aaab"), None);
    assert_eq!(search(r"a++b", 0, "aab"), Some(vec![Some((0, 3))]));
    assert_eq!(search(r"(?:ab)*+a", 0, "ababa"), Some(vec![Some((0, 5))]));
    assert_eq!(search(r"(?:a|ab){2}+c", 0, "abac"), None);
}

#[test]
fn empty_matches() {
    assert_eq!(all("a*", 0, "baac"), [(0, 0), (1, 3), (3, 3), (4, 4)]);
    assert_eq!(all(r"\b|\w+", 0, "ab c"), [(0, 0), (0, 2), (2, 2), (3, 3), (3, 4), (4, 4)]);
    assert_eq!(all("", 0, "é"), [(0, 0), (2, 2)]);
}

#[test]
fn anchors_and_flags() {
    assert_eq!(all("$", 0, "a\n"), [(1, 1), (2, 2)]);
    assert_eq!(all("^.", MULTILINE, "ab\nc"), [(0, 1), (3, 4)]);
    assert_eq!(all(".", 0, "\r\n"), [(0, 1)]);
    assert_eq!(all(".", DOTALL, "\r\n"), [(0, 1), (1, 2)]);
    assert_eq!(all(" a # b\n [ ]", VERBOSE, "a "), [(0, 2)]);
    assert_eq!(all(r"\w\Z", 0, "ab\n"), []);
}

#[test]
fn unicode() {
    assert_eq!(all(r"\d+", 0, "1٣"), [(0, 3)]);
    assert_eq!(all(r"\d+", ASCII, "1٣"), [(0, 1)]);
    assert_eq!(all("[k-s]", IGNORECASE, "\u{212a}ſ"), [(0, 3), (3, 5)]);
    assert_eq!(all("ẞ", IGNORECASE, "ß"), [(0, 2)]);
    assert_eq!(all("[ẞ1]", IGNORECASE, "ẞß"), [(0, 3), (3, 5)]);
    assert_eq!(all(r"(?a:\S)", 0, "\u{85}"), []);
    assert!(Regex::new(r"(?a:\S)", 0).unwrap().match_start("\u{85}").is_some());
    assert_eq!(all(r"(?<=é)a", 0, "aéa"), [(3, 4)]);
}

#[test]
fn end_position_acts_as_the_end() {
    let re = Regex::new(r"a$", 0).unwrap();
    assert!(!re.is_match("ab"));
    assert!(re.is_match_to("ab", 1));
}

#[test]
fn errors() {
    assert_eq!(error("a**"), "multiple repeat at position 2");
    assert_eq!(error("(a"), "missing ), unterminated subpattern at position 0");
    assert_eq!(error("a\n)"), "unbalanced parenthesis at position 2 (line 2, column 1)");
    assert_eq!(error("a(?i)"), "global flags not at the start of the expression at position 1");
    assert_eq!(error("(?<=a+)b"), "look-behind requires fixed-width pattern");
}

/// Backtracking state lives on the heap, so a small stack is enough for any line.
#[test]
fn megabyte_lines() {
    let run = || {
        let hay = "ab".repeat(1 << 20);
        let n = hay.len();
        assert_eq!(search("(?:ab)*", 0, &hay), Some(vec![Some((0, n))]));
        assert_eq!(search("(a|b)*c", 0, &hay[..2000]), None);
        assert_eq!(search("^(a|b)*c", 0, &hay), None);
        assert_eq!(search("^(?:a|b)*?$", 0, &hay), Some(vec![Some((0, n))]));
        assert_eq!(search("((?:a(?=b)|b)*)$", 0, &hay), Some(vec![Some((0, n)), Some((0, n))]));
        assert_eq!(all(".*x.*", 0, &hay), []);
        assert_eq!(all(r"([^=]*)\s*=", 0, &hay), []);
    };
    std::thread::Builder::new().stack_size(128 << 10).spawn(run).unwrap().join().unwrap();
}

#[test]
fn deep_nesting_is_an_error_not_an_overflow() {
    assert!(Regex::new(&"(".repeat(100_000), 0).is_err());
    assert!(Regex::new(&format!("{}a{}", "(".repeat(100), ")".repeat(100)), 0).is_ok());
}

#[test]
fn hints() {
    let re = Regex::new("(?:foo|ba[rz])+=", 0).unwrap();
    let first = re.first_bytes().unwrap();
    assert!(first[usize::from(b'f')] && first[usize::from(b'b')] && !first[usize::from(b'o')]);
    assert_eq!(re.required_literals().unwrap(), ["foo", "ba"]);
    assert_eq!(Regex::new("a*", 0).unwrap().first_bytes(), None);
}
