//! Free text, links and `mailto:` links.

use crate::enums::{Segmentation, Sensitivity};
use crate::error::{Problem, QrError, payload};
use crate::php;

use super::{Payload, PayloadRequirements, raw_description_key, raw_requirements, raw_sensitivity, trans, web};

/// Free text, encoded as given (any bytes).
///
/// Raw text that is really a 2FA seed or a Wi-Fi credential (`otpauth:`, `otpauth-migration:`,
/// `WIFI:` after leading spaces, in any case) is a secret; the otpauth forms also lock the
/// sensitivity so it can't be lowered.
#[derive(Clone, PartialEq, Eq)]
pub struct Text {
    text: Vec<u8>,
}

impl Text {
    /// The text (a `&str`, `String` or raw bytes).
    pub fn new(text: impl Into<Vec<u8>>) -> Self {
        Self { text: text.into() }
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.text
    }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if raw_sensitivity(&self.text) == Sensitivity::Secret {
            formatter.write_str("Text([secret])")
        } else {
            formatter
                .debug_tuple("Text")
                .field(&String::from_utf8_lossy(&self.text))
                .finish()
        }
    }
}

impl Payload for Text {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(self.text.clone())
    }

    fn requirements(&self) -> PayloadRequirements {
        raw_requirements(&self.text, None)
    }

    fn sensitivity(&self) -> Sensitivity {
        raw_sensitivity(&self.text)
    }

    fn description(&self) -> Option<String> {
        Some(trans(
            &format!("descriptions.{}", raw_description_key(&self.text, "text")),
            &[],
        ))
    }
}

/// A link. Its scheme must be allow-listed (`http` and `https` by default), so a code never
/// carries `javascript:`, `data:` or `file:` unless the host opts in.
///
/// An opted-in `otpauth`, `otpauth-migration` or `wifi` URL is a secret, as the raw string
/// would be through [`Text`].
#[derive(Clone, PartialEq, Eq)]
pub struct Url {
    value: String,
    scheme: String,
    host: String,
}

/// The WHATWG URL Standard's special schemes, whose authority a backslash ends.
const SPECIAL_SCHEMES: [&str; 6] = ["ftp", "file", "http", "https", "ws", "wss"];

impl Url {
    /// The longest URL accepted, in bytes.
    pub const MAX_LENGTH: usize = 4096;

    /// An `http`/`https` link.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an empty, over-long or malformed URL, or another scheme.
    pub fn new(url: impl Into<String>) -> Result<Self, QrError> {
        Self::with_schemes(url, &["http", "https"])
    }

    /// A link with one of `schemes` (compared case-insensitively).
    ///
    /// # Errors
    ///
    /// As [`Url::new`].
    pub fn with_schemes(url: impl Into<String>, schemes: &[&str]) -> Result<Self, QrError> {
        let url = url.into();
        let invalid = || payload("Url", "url", Problem::InvalidFormat);
        if url.is_empty() {
            return Err(payload("Url", "url", Problem::Required));
        }
        if url.len() > Self::MAX_LENGTH {
            return Err(payload("Url", "url", Problem::TooLong(Self::MAX_LENGTH)));
        }
        if url.bytes().any(|byte| byte <= 0x20 || byte == 0x7F) {
            return Err(invalid());
        }
        let scheme = web::parse_url_scheme(url.as_bytes())
            .flatten()
            .ok_or_else(invalid)?
            .to_ascii_lowercase();
        if !schemes.iter().any(|allowed| allowed.to_ascii_lowercase() == scheme) {
            return Err(payload("Url", "url", Problem::UnsupportedScheme));
        }
        // The host is read from the raw authority: drop user info, then a port or IPv6 brackets.
        let authority = authority(&url);
        // Browsers end a special scheme's authority at `\` as well as `/`, so
        // `https://evil.example\@bank.example/` opens evil.example: refuse it.
        if authority.contains('\\') && SPECIAL_SCHEMES.contains(&scheme.as_str()) {
            return Err(invalid());
        }
        let authority = authority.rfind('@').map_or(authority, |at| &authority[at + 1..]);
        let host = if authority.starts_with('[') {
            authority.find(']').map_or(&authority[..1], |end| &authority[..=end])
        } else {
            authority.split(':').next().unwrap_or_default()
        };
        if host.is_empty() && (scheme == "http" || scheme == "https") {
            return Err(invalid());
        }
        let host = host.to_owned();
        Ok(Self {
            value: url,
            scheme,
            host,
        })
    }

    /// The URL as given.
    pub fn as_str(&self) -> &str {
        &self.value
    }

    /// The lower-cased scheme.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// The host as written (empty for schemes without one).
    pub fn host(&self) -> &str {
        &self.host
    }
}

/// `#^[^:/?\#]+://([^/?\#]*)#`: the authority after the first `scheme://`, or empty.
fn authority(url: &str) -> &str {
    let Some(scheme_end) = url.find([':', '/', '?', '#']) else {
        return "";
    };
    if scheme_end == 0 || !url[scheme_end..].starts_with("://") {
        return "";
    }
    let rest = &url[scheme_end + 3..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &rest[..end]
}

impl std::fmt::Debug for Url {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if raw_sensitivity(self.value.as_bytes()) == Sensitivity::Secret {
            formatter.write_str("Url([secret])")
        } else {
            formatter.debug_tuple("Url").field(&self.value).finish()
        }
    }
}

impl Payload for Url {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(self.value.clone().into_bytes())
    }

    fn requirements(&self) -> PayloadRequirements {
        raw_requirements(self.value.as_bytes(), Some(Segmentation::Optimal))
    }

    fn sensitivity(&self) -> Sensitivity {
        raw_sensitivity(self.value.as_bytes())
    }

    fn description(&self) -> Option<String> {
        let key = raw_description_key(self.value.as_bytes(), "url");
        let host = if self.host.is_empty() { &self.scheme } else { &self.host };
        Some(trans(&format!("descriptions.{key}"), &[("host", host)]))
    }
}

/// A `mailto:` link (RFC 6068) with an optional subject and body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email {
    to: String,
    subject: Option<String>,
    body: Option<String>,
}

impl Email {
    /// A link to write to `to`.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an empty or invalid address (PHP's
    /// `FILTER_VALIDATE_EMAIL` with Unicode local parts).
    pub fn new(to: impl Into<String>) -> Result<Self, QrError> {
        let to = to.into();
        assert_address(&to, "Email", "to")?;
        Ok(Self {
            to,
            subject: None,
            body: None,
        })
    }

    /// With a subject.
    #[must_use]
    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    /// With a body.
    #[must_use]
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// The address.
    pub fn to(&self) -> &str {
        &self.to
    }
}

/// Checks an e-mail address field.
pub(crate) fn assert_address(address: &str, payload_type: &str, field: &str) -> Result<(), QrError> {
    if address.is_empty() {
        return Err(payload(payload_type, field, Problem::Required));
    }
    if !web::is_valid_email(address) {
        return Err(payload(payload_type, field, Problem::InvalidFormat));
    }
    Ok(())
}

/// RFC 6068 §2: everything but `A-Za-z0-9-._~!$'()*+:@` is percent-encoded, so an address can't
/// add a header or a recipient.
fn encode_address(address: &str) -> String {
    let mut encoded = String::with_capacity(address.len());
    for byte in address.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$'()*+:@".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&php::rawurlencode(&[byte]));
        }
    }
    encoded
}

impl Payload for Email {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok({
            let mut query = Vec::new();
            if let Some(subject) = self.subject.as_deref().filter(|subject| !subject.is_empty()) {
                query.push(format!("subject={}", php::rawurlencode(subject.as_bytes())));
            }
            if let Some(body) = self.body.as_deref().filter(|body| !body.is_empty()) {
                query.push(format!("body={}", php::rawurlencode(body.as_bytes())));
            }
            let query = if query.is_empty() {
                String::new()
            } else {
                format!("?{}", query.join("&"))
            };
            format!("mailto:{}{query}", encode_address(&self.to)).into_bytes()
        })
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.email", &[]))
    }
}
