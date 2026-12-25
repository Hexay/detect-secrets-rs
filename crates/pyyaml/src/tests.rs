//! Expected values were taken from detect-secrets 1.5.0 with PyYAML 6.0.5; tools/pyyaml_diff.py compares at scale.

use crate::{Failure, transform};

fn crash_of(content: &str) -> String {
    match transform(content) {
        Err(Failure::Crash(message)) => message,
        other => panic!("{content:?} gave {other:?}"),
    }
}

fn check(cases: &[(&str, &[&str])]) {
    for (content, want) in cases {
        assert_eq!(transform(content).unwrap(), *want, "{content:?}");
    }
}

#[test]
fn values_keep_their_line_and_comment() {
    check(&[
        ("", &[]),
        ("# only\n", &[]),
        ("a: b\n\nc: 'd' # e\n", &["a: \"b\"", "", "c: \"d\" # e"]),
        ("a: 5\nb: \"q\\\"r\"\n", &["", "b: \"q\\\"r\""]),
        ("- x\n- y: z\n", &["", "y: \"z\""]),
        ("a: !!binary Zm9v", &["a: \"Zm9v\""]),
        ("a: !!binary \"Zg==Zg==\"", &["a: \"ZgZg\""]),
    ]);
}

#[test]
fn inline_mappings() {
    check(&[
        ("{a: b, c: d}", &["a: \"b\"", "c: \"d\""]),
        ("{a: b\n, c: d\n}", &["a: \"b\"", "c: \"d\""]),
        ("{\n  a: b,\n\n  c: d}", &["", "a: \"b\"", "", "c: \"d\""]),
    ]);
}

#[test]
fn aliases_and_merges() {
    check(&[
        ("a: &m {k: v}\nb: *m\n", &["k: \"v\""]),
        ("<<: foo", &["<<: \"foo\""]),
        ("{<<: foo, __original_key__: 1.5}", &["1.5: \"foo\""]),
        ("{1: a, 1.0: b, yes: c}", &["yes: \"c\""]),
    ]);
}

#[test]
fn parsing_failures() {
    for bad in ["a: b\n]", "a: b\x07", "--- a\n--- b", "a: *x", "a: =", "a: <<", "a: !x y", "[a]: b", "<<: 5", "\"a"] {
        assert_eq!(transform(bad), Err(Failure::Parsing), "{bad:?}");
    }
}

#[test]
fn crashes() {
    let cases = [
        ("a: 2001-02-30", "ValueError: day 30 must be in range 1..28 for month 2 in year 2001"),
        ("a: 0b_", "ValueError: invalid literal for int() with base 2: ''"),
        ("a: !!int \"\"", "IndexError: string index out of range"),
        ("a: !!bool X", "KeyError: 'x'"),
        ("a: !!timestamp x", "AttributeError: 'NoneType' object has no attribute 'groupdict'"),
        ("!!map foo", "ValueError: not enough values to unpack (expected 2, got 1)"),
        ("[__line__]", "TypeError: list indices must be integers or slices, not str"),
        ("{__line__: 5}", "KeyError: '__original_key__'"),
        ("{<<: foo, __line__: 5}", "IndexError: list index out of range"),
        ("a: \"\\U00110000\"", "ValueError: chr() arg not in range(0x110000)"),
    ];
    for (content, want) in cases {
        assert_eq!(crash_of(content), want, "{content:?}");
    }
}

#[test]
fn deep_and_recursive_documents_end() {
    for content in ["- ".repeat(100_000), "[".repeat(100_000), "&a !!str {=: *a}".into(), "&a [*a]".into()] {
        assert!(crash_of(&content).starts_with("RecursionError: "));
    }
    let laughs: String = (1..60).map(|i| format!("- &a{i} [*a{0}, *a{0}]\n", i - 1)).collect();
    assert_eq!(transform(&format!("- &a0 [{{k: v}}]\n{laughs}")).unwrap(), ["k: \"v\""]);
}
