//! `repr(str)` over all of Unicode.

const UNPRINTABLE: &[(u32, u32)] = &include!("unprintable.in");

fn is_printable(c: char) -> bool {
    let code = c as u32;
    let after = UNPRINTABLE.partition_point(|&(start, _)| start <= code);
    after == 0 || UNPRINTABLE[after - 1].1 < code
}

pub fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            _ if c == quote || c == '\\' => out.extend(['\\', c]),
            _ if is_printable(c) => out.push(c),
            _ => match c as u32 {
                code @ ..=0xff => out += &format!("\\x{code:02x}"),
                code @ ..=0xffff => out += &format!("\\u{code:04x}"),
                code => out += &format!("\\U{code:08x}"),
            },
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::repr;

    #[test]
    fn escapes_follow_python() {
        assert_eq!(repr("a'b\\\u{200b}\u{a0}\u{e9}\u{10ffff}\n"), "\"a'b\\\\\\u200b\\xa0\u{e9}\\U0010ffff\\n\"");
        assert_eq!(repr("'\""), "'\\'\"'");
    }
}
