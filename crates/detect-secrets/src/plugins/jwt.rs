//! `plugins.jwt`: a token counts only if its first two parts decode to JSON.

pub const PATTERN: &str = r"eyJ[A-Za-z0-9-_=]+\.[A-Za-z0-9-_=]+\.?[A-Za-z0-9-_.+/=]*?";

pub fn is_formally_valid(token: &str) -> bool {
    token.split('.').enumerate().all(|(i, part)| {
        let padding = match part.len() % 4 {
            0 => "",
            1 => return false,
            2 => "==",
            _ => "===",
        };
        let Some(decoded) = decode(part.bytes().chain(padding.bytes())) else { return false };
        i >= 2 || std::str::from_utf8(&decoded).is_ok_and(|text| pycompat::json::loads(text).is_ok())
    })
}

/// `base64.urlsafe_b64decode`, which is lenient: stray characters are skipped and complete padding ends the data.
fn decode(input: impl Iterator<Item = u8>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut quad, mut pads, mut left) = (0u8, 0u8, 0u8);
    for c in input {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                if quad >= 2 {
                    pads += 1;
                    if quad + pads >= 4 {
                        return Some(out);
                    }
                }
                continue;
            }
            _ => continue,
        };
        pads = 0;
        match quad {
            0 => left = value,
            1 => {
                out.push(left << 2 | value >> 4);
                left = value & 0x0f;
            }
            2 => {
                out.push(left << 4 | value >> 2);
                left = value & 0x03;
            }
            _ => out.push(left << 6 | value),
        }
        quad = (quad + 1) % 4;
    }
    (quad == 0).then_some(out)
}
