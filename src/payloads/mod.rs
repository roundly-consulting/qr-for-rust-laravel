//! Typed QR content: what is encoded, what it imposes on encoding, and how sensitive it is.

mod contact;
mod otpauth;
mod text;
pub(crate) mod web;
mod wifi;

use serde::Serialize;

pub use contact::{Geo, Phone, Sms, VCard, VCardBuilder};
/// The algorithm [`Otpauth::totp`] and [`Otpauth::hotp`] take, re-exported so hosts don't add
/// `crypto-for-rust-laravel` for it.
pub use crypto_for_rust_laravel::otp::OtpAlgorithm;
pub use otpauth::Otpauth;
pub use text::{Email, Text, Url};
pub use wifi::Wifi;

use crate::enums::{EciMode, ErrorCorrection, Segmentation, Sensitivity};
use crate::error::QrError;

/// Typed QR content. Implement it for your own formats (tickets, deep links, …).
pub trait Payload: Send + Sync {
    /// The exact bytes encoded into the symbol (UTF-8 unless the payload says otherwise).
    ///
    /// # Errors
    ///
    /// When the content can't be written with its settings (a payment over its byte limit, a
    /// character its character set can't represent, …).
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError>;

    /// Encoding defaults, caps and spec-locked options this payload type imposes.
    fn requirements(&self) -> PayloadRequirements {
        PayloadRequirements::default()
    }

    /// Drives the in-process memo, the rendered-SVG cache and HTTP caching.
    fn sensitivity(&self) -> Sensitivity;

    /// The default accessible description (`<desc>`) in the current locale, or `None`.
    fn description(&self) -> Option<String>;

    /// The payload's name in errors (`EpcPayment`, `Otpauth`, …): the type's own name by default.
    fn type_name(&self) -> &'static str {
        let name = std::any::type_name::<Self>();
        let name = name.split('<').next().unwrap_or(name);
        name.rsplit("::").next().unwrap_or(name)
    }

    /// Fills the settings the payload leaves unset from the `qr` configuration (the payment
    /// payloads' version, character set and transliteration). Nothing by default.
    #[doc(hidden)]
    fn apply_config(&mut self, _config: &crate::QrConfig) {}
}

/// An option a payload type may fix (the PHP twin's `PayloadRequirements` constants).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum LockedOption {
    /// The error-correction level.
    #[serde(rename = "errorCorrection")]
    ErrorCorrection,
    /// The ECI mode.
    #[serde(rename = "eci")]
    Eci,
    /// The segmentation strategy.
    #[serde(rename = "segmentation")]
    Segmentation,
    /// Whether the level is boosted.
    #[serde(rename = "boostErrorCorrection")]
    BoostErrorCorrection,
    /// The sensitivity.
    #[serde(rename = "sensitivity")]
    Sensitivity,
}

impl LockedOption {
    /// The option's name in errors (`errorCorrection`, `eci`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ErrorCorrection => "errorCorrection",
            Self::Eci => "eci",
            Self::Segmentation => "segmentation",
            Self::BoostErrorCorrection => "boostErrorCorrection",
            Self::Sensitivity => "sensitivity",
        }
    }
}

/// What a payload type imposes on encoding. Unset fields fall through to configuration;
/// `max_version` is a hard cap; options in `locked` are spec-mandated and may not be overridden
/// with a different value.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayloadRequirements {
    /// The level to use.
    pub error_correction: Option<ErrorCorrection>,
    /// The largest version allowed.
    pub max_version: Option<u8>,
    /// The segmentation strategy.
    pub segmentation: Option<Segmentation>,
    /// The ECI mode.
    pub eci: Option<EciMode>,
    /// Whether the level is boosted.
    pub boost_error_correction: Option<bool>,
    /// The options fixed by the specification.
    pub locked: Vec<LockedOption>,
}

impl PayloadRequirements {
    /// Whether `option` is fixed.
    pub fn locks(&self, option: LockedOption) -> bool {
        self.locked.contains(&option)
    }
}

/// Translates `qr::qr.<key>` (registering the crate's lines first when no provider has).
pub(crate) fn trans(key: &str, replace: &[(&str, &str)]) -> String {
    crate::register_translations();
    package_toolkit_for_rust_laravel::translation::trans_with(&format!("qr::qr.{key}"), replace)
}

/// Raw data that is really a 2FA seed or a Wi-Fi credential: after leading whitespace (Unicode
/// spaces, NUL and a byte order mark too) and in any case, it starts with `otpauth:`,
/// `otpauth-migration:` or `WIFI:` (the PHP twin's `SecretContent`).
pub(crate) mod secret_content {
    fn starts_with(data: &[u8], prefix: &str) -> bool {
        let text = String::from_utf8_lossy(data);
        let rest = text.trim_start_matches(|character: char| {
            crate::php::is_pcre_unicode_space(character)
                || matches!(character, '\0' | '\u{FEFF}' | '\u{200B}')
                || is_separator(character)
        });
        rest.as_bytes()
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
    }

    /// `\p{Z}`: the space, line and paragraph separators.
    fn is_separator(character: char) -> bool {
        matches!(
            character,
            ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    }

    /// A 2FA seed.
    pub(crate) fn is_otpauth(data: &[u8]) -> bool {
        starts_with(data, "otpauth:") || starts_with(data, "otpauth-migration:")
    }

    /// A Wi-Fi credential.
    pub(crate) fn is_wifi(data: &[u8]) -> bool {
        starts_with(data, "wifi:")
    }

    /// Either.
    pub(crate) fn is_secret(data: &[u8]) -> bool {
        is_otpauth(data) || is_wifi(data)
    }
}

/// The requirements of raw content that may be a secret: the otpauth forms lock sensitivity.
pub(crate) fn raw_requirements(data: &[u8], segmentation: Option<Segmentation>) -> PayloadRequirements {
    PayloadRequirements {
        segmentation,
        locked: if secret_content::is_otpauth(data) {
            vec![LockedOption::Sensitivity]
        } else {
            Vec::new()
        },
        ..PayloadRequirements::default()
    }
}

/// The sensitivity of raw content.
pub(crate) fn raw_sensitivity(data: &[u8]) -> Sensitivity {
    if secret_content::is_secret(data) {
        Sensitivity::Secret
    } else {
        Sensitivity::Public
    }
}

/// The description key of raw content (`otpauth`, `wifi` or `fallback`).
pub(crate) fn raw_description_key<'a>(data: &[u8], fallback: &'a str) -> &'a str {
    if secret_content::is_otpauth(data) {
        "otpauth"
    } else if secret_content::is_wifi(data) {
        "wifi"
    } else {
        fallback
    }
}

/// Payment text hygiene: CR, LF and TAB collapse to one space, then NFC (the PHP twin's
/// `TextNormalizer::clean`).
pub(crate) fn clean_text(value: &str) -> String {
    let mut collapsed = String::with_capacity(value.len());
    let mut in_run = false;
    for character in value.chars() {
        if matches!(character, '\r' | '\n' | '\t') {
            if !in_run {
                collapsed.push(' ');
            }
            in_run = true;
        } else {
            collapsed.push(character);
            in_run = false;
        }
    }
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(&collapsed)
        .into_owned()
}
