//! PHP's `parse_url()` (as far as the `Url` payload reads it) and `FILTER_VALIDATE_EMAIL` with
//! `FILTER_FLAG_EMAIL_UNICODE`, ported from `ext/standard/url.c` and `ext/filter`, so the twins
//! accept and refuse exactly the same links and addresses (the `url-email` golden).

use std::sync::LazyLock;

use regex::Regex;

/// `parse_url()`: `None` when PHP returns `false`, otherwise the scheme (when it has one).
// `None` = PHP's `false` (unparseable), `Some(None)` = no scheme, as `parse_url()` reports them.
#[allow(clippy::option_option)]
pub(crate) fn parse_url_scheme(url: &[u8]) -> Option<Option<String>> {
    let parsed = Parser { url, port: 0 }.parse()?;
    Some(parsed.map(|scheme| String::from_utf8_lossy(scheme).into_owned()))
}

struct Parser<'a> {
    url: &'a [u8],
    port: u16,
}

fn find(haystack: &[u8], from: usize, to: usize, needle: u8) -> Option<usize> {
    haystack
        .get(from..to)?
        .iter()
        .position(|&byte| byte == needle)
        .map(|index| from + index)
}

fn rfind(haystack: &[u8], from: usize, to: usize, needle: u8) -> Option<usize> {
    haystack
        .get(from..to)?
        .iter()
        .rposition(|&byte| byte == needle)
        .map(|index| from + index)
}

fn cspn(haystack: &[u8], from: usize, set: &[u8]) -> usize {
    haystack
        .get(from..)
        .and_then(|rest| rest.iter().position(|byte| set.contains(byte)))
        .map_or(haystack.len(), |index| from + index)
}

/// C's `strtol(buffer, &end, 10)`: `None` when no digit was read.
fn strtol(buffer: &[u8]) -> Option<i64> {
    let mut index = 0;
    while buffer
        .get(index)
        .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r'))
    {
        index += 1;
    }
    let negative = match buffer.get(index) {
        Some(b'-') => {
            index += 1;
            true
        }
        Some(b'+') => {
            index += 1;
            false
        }
        _ => false,
    };
    let digits: Vec<u8> = buffer[index.min(buffer.len())..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .copied()
        .collect();
    if digits.is_empty() {
        return None;
    }
    let value = digits.iter().fold(0i64, |value, digit| {
        value.saturating_mul(10).saturating_add(i64::from(digit - b'0'))
    });
    Some(if negative { -value } else { value })
}

fn is_relative_scheme(url: &[u8], s: usize) -> bool {
    url.get(s) == Some(&b'/') && url.get(s + 1) == Some(&b'/')
}

enum Step {
    Host(usize),
    Path,
    Fail,
}

impl<'a> Parser<'a> {
    /// `Some(scheme)` for a parsed URL, `None` for `false`.
    #[allow(clippy::option_option)] // as parse_url_scheme
    fn parse(mut self) -> Option<Option<&'a [u8]>> {
        let url = self.url;
        let ue = url.len();
        let s = 0;
        let mut scheme: Option<&[u8]> = None;
        let colon = find(url, 0, ue, b':');
        let step = match colon {
            Some(e) if e != s => {
                let valid = url[s..e]
                    .iter()
                    .all(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-'));
                if valid {
                    if e + 1 == ue {
                        return Some(Some(&url[s..e]));
                    }
                    if url[e + 1] == b'/' {
                        scheme = Some(&url[s..e]);
                        if e + 2 < ue && url[e + 2] == b'/' {
                            if scheme.is_some_and(|name| name.eq_ignore_ascii_case(b"file"))
                                && e + 3 < ue
                                && url[e + 3] == b'/'
                            {
                                Step::Path
                            } else {
                                Step::Host(e + 3)
                            }
                        } else {
                            Step::Path
                        }
                    } else {
                        let mut p = e + 1;
                        while p < ue && url[p].is_ascii_digit() {
                            p += 1;
                        }
                        if (p == ue || url[p] == b'/') && p - e < 7 {
                            self.parse_port(s, e)
                        } else {
                            return Some(Some(&url[s..e]));
                        }
                    }
                } else if e + 1 < ue && e < cspn(url, s, b"?#") {
                    self.parse_port(s, e)
                } else if s + 1 < ue && is_relative_scheme(url, s) {
                    Step::Host(s + 2)
                } else {
                    Step::Path
                }
            }
            Some(e) => self.parse_port(s, e),
            None if s + 1 < ue && is_relative_scheme(url, s) => Step::Host(s + 2),
            None => Step::Path,
        };
        match step {
            Step::Fail => None,
            Step::Path => Some(scheme),
            Step::Host(s) => self.parse_host(s).then_some(scheme),
        }
    }

    fn parse_port(&mut self, s: usize, e: usize) -> Step {
        let url = self.url;
        let ue = url.len();
        let p = e + 1;
        let mut pp = p;
        while pp < ue && pp - p < 6 && url[pp].is_ascii_digit() {
            pp += 1;
        }
        if pp - p > 0 && pp - p < 6 && (pp == ue || url[pp] == b'/') {
            match strtol(&url[p..pp]) {
                Some(port @ 0..=65535) => {
                    self.port = u16::try_from(port).unwrap_or(0);
                    if s + 1 < ue && is_relative_scheme(url, s) {
                        Step::Host(s + 2)
                    } else {
                        Step::Host(s)
                    }
                }
                _ => Step::Fail,
            }
        } else if p == pp && pp == ue {
            Step::Fail
        } else if s + 1 < ue && is_relative_scheme(url, s) {
            Step::Host(s + 2)
        } else {
            Step::Path
        }
    }

    fn parse_host(&mut self, mut s: usize) -> bool {
        let url = self.url;
        let ue = url.len();
        let e = cspn(url, s, b"/?#");
        if let Some(at) = rfind(url, s, e, b'@') {
            s = at + 1;
        }
        let bracketed = s < ue && url[s] == b'[' && e > 0 && url[e - 1] == b']';
        let colon = if bracketed { None } else { rfind(url, s, e, b':') };
        let host_end = match colon {
            Some(p) => {
                // PHP's quirk: a port of 0 counts as no port, so it is read again here.
                if self.port == 0 {
                    let digits = p + 1;
                    if e.saturating_sub(digits) > 5 {
                        return false;
                    } else if e > digits {
                        match strtol(&url[digits..e]) {
                            Some(port @ 0..=65535) => self.port = u16::try_from(port).unwrap_or(0),
                            _ => return false,
                        }
                    }
                }
                p
            }
            None => e,
        };
        host_end > s
    }
}

const ATOM: &str = r"[\x21\x23-\x27\x2A\x2B\x2D\x2F-\x39\x3D\x3F\x5E-\x7E\pL\pN]+";
const QUOTED: &str = r"\x22(?:[\x01-\x08\x0B\x0C\x0E-\x1F\x21\x23-\x5B\x5D-\x7F\pL\pN]|(?:\x5C[\x00-\x7F]))*\x22";
const OCTET: &str = r"(?:(?:25[0-5])|(?:2[0-4][0-9])|(?:1[0-9]{2})|(?:[1-9]?[0-9]))";

fn compile(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

static LOCAL: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(&format!(r"(?i)^(?:{ATOM}|{QUOTED})(?:\.(?:{ATOM}|{QUOTED}))*$")));
static HOSTNAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(
        r"(?i)^(?:(?:xn--)?[a-z0-9]+(?:-+[a-z0-9]+)*\.)+(?:(?:[a-z][a-z0-9]*)|(?:(?:xn--)[a-z0-9]+))(?:-+[a-z0-9]+)*$",
    )
});
static IPV6_FULL: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"(?i)^\[IPv6:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){7}\]$"));
static IPV6_COMPRESSED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(r"(?i)^\[IPv6:(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?::(?:[a-f0-9]{1,4}(?::[a-f0-9]{1,4}){0,5})?\]$")
});
static IPV4: LazyLock<Option<Regex>> = LazyLock::new(|| compile(&format!(r"^\[{OCTET}(?:\.{OCTET}){{3}}\]$")));
static IPV6_FULL_IPV4: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(&format!(
        r"(?i)^\[IPv6:[a-f0-9]{{1,4}}(?::[a-f0-9]{{1,4}}){{5}}:{OCTET}(?:\.{OCTET}){{3}}\]$"
    ))
});
static IPV6_COMPRESSED_IPV4: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(&format!(
        r"(?i)^\[IPv6:(?:[a-f0-9]{{1,4}}(?::[a-f0-9]{{1,4}}){{0,3}})?::(?:[a-f0-9]{{1,4}}(?::[a-f0-9]{{1,4}}){{0,3}}:)?{OCTET}(?:\.{OCTET}){{3}}\]$"
    ))
});

fn is(regex: &LazyLock<Option<Regex>>, value: &str) -> bool {
    regex.as_ref().is_some_and(|regex| regex.is_match(value))
}

/// The "units" of the local-part lookaheads: an optional quote, a core (a backslash and an ASCII
/// character, or any character but a backslash or quote), an optional quote. Returns whether
/// 255 or more units can be matched from the start, or 65 or more units followed by `@`.
fn too_many_units(value: &str) -> bool {
    let characters: Vec<char> = value.chars().collect();
    let mut position = 0;
    let mut units = 0usize;
    loop {
        let mut cursor = position;
        if characters.get(cursor) == Some(&'"') {
            cursor += 1;
        }
        match characters.get(cursor) {
            Some('\\') if characters.get(cursor + 1).is_some_and(|next| u32::from(*next) <= 0x7E) => cursor += 2,
            Some(character) if *character != '\\' && *character != '"' => cursor += 1,
            _ => break,
        }
        units += 1;
        if units >= 255 {
            return true;
        }
        let at_after = |index: usize| characters.get(index) == Some(&'@');
        if units >= 65 && (at_after(cursor) || (characters.get(cursor) == Some(&'"') && at_after(cursor + 1))) {
            return true;
        }
        if characters.get(cursor) == Some(&'"') {
            cursor += 1;
        }
        position = cursor;
    }
    false
}

fn count_pairs(value: &str, second: &[u8]) -> usize {
    value
        .as_bytes()
        .windows(2)
        .filter(|pair| pair[0].is_ascii_hexdigit() && second.contains(&pair[1]))
        .count()
}

/// `filter_var($address, FILTER_VALIDATE_EMAIL, FILTER_FLAG_EMAIL_UNICODE) !== false`.
pub(crate) fn is_valid_email(address: &str) -> bool {
    if address.len() > 320 || too_many_units(address) {
        return false;
    }
    // The domain can't hold an `@`, so the local part ends at the last one.
    let Some(at) = address.rfind('@') else {
        return false;
    };
    let (local, domain) = (&address[..at], &address[at + 1..]);
    if !is(&LOCAL, local) {
        return false;
    }
    if is(&HOSTNAME, domain) {
        // (?!.*[^.]{64,}): no run of 64 non-dots.
        return !domain.split('.').any(|label| label.chars().count() >= 64);
    }
    if is(&IPV4, domain) || is(&IPV6_FULL, domain) || is(&IPV6_FULL_IPV4, domain) {
        return true;
    }
    let rest = domain.get(6..).unwrap_or_default();
    (is(&IPV6_COMPRESSED, domain) && count_pairs(rest, b":]") < 7)
        || (is(&IPV6_COMPRESSED_IPV4, domain) && count_pairs(rest, b":") < 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> serde_json::Value {
        let path = format!("{}/tests/goldens/contract/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn parse_url_reads_every_scheme_like_php() {
        let fixture = golden("url-email");
        for case in fixture["urls"].as_array().unwrap() {
            let url = case["url"].as_str().unwrap();
            let expected = case["parse"]
                .as_object()
                .map(|parts| parts["scheme"].as_str().map(str::to_owned));
            assert_eq!(parse_url_scheme(url.as_bytes()), expected, "{url:?}");
        }
    }

    #[test]
    fn email_validation_matches_filter_var() {
        let fixture = golden("url-email");
        let emails = fixture["emails"].as_array().unwrap();
        for case in emails {
            let email = case["email"].as_str().unwrap();
            assert_eq!(is_valid_email(email), case["valid"].as_bool().unwrap(), "{email:?}");
        }
        assert_eq!(emails.len(), 70);
    }

    #[test]
    fn strtol_reads_like_c() {
        assert_eq!(strtol(b"8a"), Some(8));
        assert_eq!(strtol(b"+80"), Some(80));
        assert_eq!(strtol(b"-1"), Some(-1));
        assert_eq!(strtol(b"x"), None);
    }

    #[test]
    fn parses_like_php() {
        assert_eq!(parse_url_scheme(b"https://a.b"), Some(Some("https".to_owned())));
        assert_eq!(parse_url_scheme(b"http://a:65536"), None);
        assert_eq!(parse_url_scheme(b"//a"), Some(None));
    }
}
