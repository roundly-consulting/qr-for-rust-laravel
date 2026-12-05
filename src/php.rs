//! PHP string semantics the wire formats depend on, ported exactly.

use std::fmt::Write as _;

/// The characters PHP's `trim()` strips by default.
pub(crate) const TRIM: &[char] = &[' ', '\t', '\n', '\r', '\0', '\x0B'];

/// PHP's `trim()` with the default character set.
pub(crate) fn trim(value: &str) -> &str {
    value.trim_matches(TRIM)
}

/// `sprintf('%.<decimals>F', $value)`: correctly rounded, like Rust's formatter, except that
/// PHP prints an exact negative zero without its sign.
pub(crate) fn fixed(value: f64, decimals: usize) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value:.decimals$}")
}

/// `rtrim(rtrim(sprintf('%.<decimals>F', $value), '0'), '.')`.
pub(crate) fn trim_fixed(value: f64, decimals: usize) -> String {
    let formatted = fixed(value, decimals);
    formatted.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// PHP's `rawurlencode()`: everything but `A-Z a-z 0-9 - _ . ~` as upper-case `%XX`.
pub(crate) fn rawurlencode(value: &[u8]) -> String {
    let mut encoded = String::with_capacity(value.len());
    for &byte in value {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// PHP's `rawurldecode()`: `%XX` (either case) decoded, anything else kept.
pub(crate) fn rawurldecode(value: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        if value[index] == b'%'
            && let (Some(high), Some(low)) = (
                value.get(index + 1).and_then(|byte| hex_value(*byte)),
                value.get(index + 2).and_then(|byte| hex_value(*byte)),
            )
        {
            decoded.push(high << 4 | low);
            index += 3;
            continue;
        }
        decoded.push(value[index]);
        index += 1;
    }
    decoded
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// PCRE `\s` under the `u` flag (PHP sets `PCRE2_UCP`): the Unicode separators (`\p{Z}`),
/// horizontal whitespace (`\h`) and vertical whitespace (`\v`).
pub(crate) fn is_pcre_unicode_space(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{85}' | '\u{A0}' | '\u{1680}' | '\u{180E}' | '\u{2000}'
            ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// PHP's `ctype_xdigit()`: a non-empty string of hex digits.
pub(crate) fn is_xdigit(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// PHP's `ctype_digit()`: a non-empty string of ASCII digits.
pub(crate) fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// PCRE `$` without the `D` flag: the end of the subject, or before a final `\n`.
pub(crate) fn strip_final_newline(value: &str) -> &str {
    value.strip_suffix('\n').unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_like_php() {
        assert_eq!(trim("\0\x0B a \t\r\n"), "a");
        assert_eq!(trim("\u{A0}a"), "\u{A0}a");
    }

    #[test]
    fn formats_like_sprintf() {
        assert_eq!(fixed(-0.0, 2), "0.00");
        assert_eq!(fixed(-0.001, 2), "-0.00");
        assert_eq!(fixed(1.005, 2), "1.00");
        assert_eq!(trim_fixed(0.5, 4), "0.5");
        assert_eq!(trim_fixed(0.0, 4), "0");
    }

    #[test]
    fn url_codecs_match_php() {
        assert_eq!(rawurlencode("a b~ž".as_bytes()), "a%20b~%C5%BE");
        assert_eq!(rawurldecode(b"%41%zz%4"), b"A%zz%4");
    }

    #[test]
    fn classifies_like_pcre_and_ctype() {
        assert!(is_pcre_unicode_space('\u{180E}'));
        assert!(!is_pcre_unicode_space('\u{200B}'));
        assert!(is_xdigit("0aF") && !is_xdigit("") && !is_xdigit("g"));
        assert!(is_digits("09") && !is_digits("") && !is_digits("1a"));
        assert_eq!(strip_final_newline("a\n"), "a");
    }
}
