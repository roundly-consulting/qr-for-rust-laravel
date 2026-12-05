//! The crate's errors: one [`QrError`] mirroring the PHP twin's exception classes.
//!
//! `Display` is the PHP twin's fixed English developer message, word for word: it names the
//! field or option and never a value (2FA seeds, IBANs, names and amounts end up in logs
//! otherwise). [`QrError::reason`] is the stable snake-case key a host translates for end users
//! with [`QrError::user_message`] (`qr::qr.errors.<reason>`).

use std::fmt;

use package_toolkit_for_rust_laravel::translation;

use crate::enums::{ErrorCorrection, Mode};
use crate::php;

/// Everything that can go wrong in the crate.
#[derive(Debug, Clone, PartialEq, thiserror::Error, laravel::errors::Status)]
pub enum QrError {
    /// An encoding or rendering option is out of range, or a payload locks it (PHP:
    /// `InvalidOptionException`, `InvalidColorException`).
    #[error(transparent)]
    #[status(422)]
    InvalidOption(#[from] InvalidOption),
    /// A payload field is missing or invalid (PHP: `InvalidPayloadException` and the banking,
    /// currency and payment-length exceptions extending it).
    #[error(transparent)]
    #[status(422)]
    InvalidPayload(#[from] InvalidPayload),
    /// The data does not fit any symbol of the allowed version window.
    #[error(
        "The data needs {needed_bits} bits but versions {min_version}-{max_version} at error correction {error_correction} hold at most {capacity_bits} bits."
    )]
    #[status(422)]
    DataTooLong {
        /// The bits the data needs at the largest allowed version.
        needed_bits: usize,
        /// The bits the largest allowed version holds.
        capacity_bits: usize,
        /// The smallest allowed version.
        min_version: u8,
        /// The largest allowed version.
        max_version: u8,
        /// The error-correction level asked for.
        error_correction: ErrorCorrection,
    },
    /// The input is longer than any QR symbol can hold.
    #[error("The input is {bytes} bytes long; no QR symbol holds more than {max_bytes} characters.")]
    #[status(422)]
    InputTooLong {
        /// The input's length in bytes.
        bytes: usize,
        /// The longest input accepted.
        max_bytes: usize,
    },
    /// A segment forced into numeric, alphanumeric or kanji mode holds a character that mode
    /// can't carry.
    #[error("The character at position {position} cannot be encoded in {} mode.", mode.key())]
    #[status(422)]
    UnencodableCharacter {
        /// The segment's mode.
        mode: Mode,
        /// The character's position in the segment.
        position: usize,
    },
    /// A `qr` setting is out of shape.
    #[error("Invalid QR configuration value for [{key}]: {expectation}.")]
    #[status(500)]
    InvalidConfig {
        /// The setting, as the PHP twin names it (`qr.svg.size`).
        key: String,
        /// What the setting should be.
        expectation: String,
    },
    /// A PAY by square string could not be decoded.
    #[error(transparent)]
    #[status(422)]
    BySquareDecode(#[from] BySquareDecode),
    /// [`MatrixDecoder`](crate::testing::MatrixDecoder) could not read a matrix.
    #[error(transparent)]
    #[status(422)]
    MatrixDecode(#[from] MatrixDecode),
}

impl QrError {
    /// The stable snake-case reason key, also the `qr::qr.errors.<reason>` translation key.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::InvalidOption(error) => error.reason(),
            Self::InvalidPayload(error) => error.problem.reason(),
            Self::DataTooLong { .. } => "data_too_long",
            Self::InputTooLong { .. } => "input_too_long",
            Self::UnencodableCharacter { .. } => "unencodable_character",
            Self::InvalidConfig { .. } => "invalid_config",
            Self::BySquareDecode(error) => error.reason(),
            Self::MatrixDecode(error) => error.reason(),
        }
    }

    /// The offending field or option, when there is one.
    pub fn field(&self) -> Option<&str> {
        match self {
            Self::InvalidOption(error) => Some(error.field()),
            Self::InvalidPayload(error) => Some(&error.field),
            Self::UnencodableCharacter { .. } => Some("data"),
            Self::InvalidConfig { key, .. } => Some(key),
            Self::BySquareDecode(BySquareDecode::Value { field }) => Some(field),
            _ => None,
        }
    }

    /// The payload type an [`InvalidPayload`] error names (`Wifi`, `IBAN`, `EPC`).
    pub fn payload_type(&self) -> Option<&str> {
        match self {
            Self::InvalidPayload(error) => Some(&error.payload_type),
            _ => None,
        }
    }

    /// The end-user message in the current locale: `qr::qr.errors.<reason>`, with `:field`.
    pub fn user_message(&self) -> String {
        crate::register_translations();
        translation::trans_with(
            &format!("qr::qr.errors.{}", self.reason()),
            &[("field", self.field().unwrap_or_default())],
        )
    }

    pub(crate) fn config(key: impl Into<String>, expectation: impl Into<String>) -> Self {
        Self::InvalidConfig {
            key: key.into(),
            expectation: expectation.into(),
        }
    }
}

/// An option out of range, or fixed by the payload.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InvalidOption {
    /// The version window isn't `1 <= min <= max <= 40`.
    #[error("Invalid version range {min}-{max}: expected 1 <= min <= max <= 40.")]
    VersionRange {
        /// The smallest version asked for.
        min: i64,
        /// The largest version asked for.
        max: i64,
    },
    /// The mask isn't 0–7.
    #[error("Invalid mask {0}: expected 0-7 or null for automatic selection.")]
    Mask(i64),
    /// The size isn't 1–8192 pixels.
    #[error("Invalid size {0}: expected 1-8192 pixels or null for a responsive symbol.")]
    Size(i64),
    /// The margin isn't 0–64 modules.
    #[error("Invalid margin {0}: expected 0-64 modules.")]
    Margin(i64),
    /// The module radius isn't `0 < radius <= 0.5`.
    #[error("Invalid module radius {}: expected 0 < radius <= 0.5.", php::trim_fixed(*.0, 4))]
    Radius(f64),
    /// An SVG/img attribute name isn't on the allow-list.
    #[error("An SVG/img attribute name is not on the allow-list (class, style, id, data-*, aria-*).")]
    Attribute,
    /// An unknown error-correction level.
    #[error("Invalid error correction level: expected one of L, M, Q, H.")]
    ErrorCorrection,
    /// The payload fixes this option.
    #[error("The [{option}] option is fixed by the {payload_type} payload specification and cannot be overridden.")]
    LockedByPayload {
        /// The option (`errorCorrection`, `eci`, …).
        option: &'static str,
        /// The payload type (`EpcPayment`, `PayBySquare`, `Otpauth`).
        payload_type: &'static str,
    },
    /// A module coordinate outside the matrix.
    #[error("Module ({x}, {y}) is outside the {size}x{size} matrix.")]
    OutOfBounds {
        /// The column.
        x: i64,
        /// The row.
        y: i64,
        /// The matrix's side.
        size: usize,
    },
    /// An ECI designator outside 0–999999.
    #[error("Invalid ECI designator {0}: expected 0-999999.")]
    Eci(i64),
    /// A colour outside the SVG allow-list (the value is never echoed).
    #[error(
        "Invalid colour for [{0}]: expected #rgb, #rgba, #rrggbb, #rrggbbaa, rgb()/rgba(), a CSS named colour, transparent or currentColor."
    )]
    Color(String),
    /// A console option that must be an integer.
    #[error("The --{0} option must be an integer.")]
    Integer(String),
    /// The template function's `as` is neither `svg` nor `img`.
    #[error("Invalid render mode: expected \"svg\" or \"img\".")]
    RenderAs,
}

impl InvalidOption {
    /// The reason key.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::VersionRange { .. } => "version_range",
            Self::Mask(_) => "mask",
            Self::Size(_) => "size",
            Self::Margin(_) => "margin",
            Self::Radius(_) => "radius",
            Self::Attribute => "attribute",
            Self::ErrorCorrection => "error_correction",
            Self::LockedByPayload { .. } => "locked_by_payload",
            Self::OutOfBounds { .. } => "out_of_bounds",
            Self::Eci(_) => "eci",
            Self::Color(_) => "color",
            Self::Integer(_) => "error",
            Self::RenderAs => "render_as",
        }
    }

    /// The option the error is about.
    pub fn field(&self) -> &str {
        match self {
            Self::VersionRange { .. } => "version",
            Self::Mask(_) => "mask",
            Self::Size(_) => "size",
            Self::Margin(_) => "margin",
            Self::Radius(_) => "radius",
            Self::Attribute => "attribute",
            Self::ErrorCorrection => "errorCorrection",
            Self::LockedByPayload { option, .. } => option,
            Self::OutOfBounds { .. } => "module",
            Self::Eci(_) => "eci",
            Self::Color(option) | Self::Integer(option) => option,
            Self::RenderAs => "as",
        }
    }
}

/// A payload field is missing or invalid: the payload type, the field and the problem, never
/// the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidPayload {
    /// The payload type: `Wifi`, `EPC`, `PAY by square`, `IBAN`, …
    pub payload_type: String,
    /// The field (`password`, `beneficiary.name`).
    pub field: String,
    /// What is wrong with it.
    pub problem: Problem,
}

impl InvalidPayload {
    /// A payload error.
    pub fn new(payload_type: impl Into<String>, field: impl Into<String>, problem: Problem) -> Self {
        Self {
            payload_type: payload_type.into(),
            field: field.into(),
            problem,
        }
    }
}

impl fmt::Display for InvalidPayload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Invalid {} payload: [{}] {}.",
            self.payload_type, self.field, self.problem
        )
    }
}

impl std::error::Error for InvalidPayload {}

/// What is wrong with a payload field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Missing or blank.
    Required,
    /// Longer than the maximum.
    TooLong(usize),
    /// Shorter than the minimum.
    TooShort(usize),
    /// Not in a valid format.
    InvalidFormat,
    /// Out of range.
    OutOfRange,
    /// A URL scheme that isn't allowed.
    UnsupportedScheme,
    /// Combined with another field it excludes.
    MutuallyExclusive(String),
    /// Not supported by the standard's version.
    UnsupportedInVersion(String),
    /// Characters the charset can't represent.
    Unrepresentable(String),
    /// Not shaped like an IBAN.
    IbanFormat,
    /// A country without an IBAN format.
    IbanCountry,
    /// The wrong length for the country.
    IbanLength,
    /// Fails MOD 97-10.
    IbanChecksum,
    /// Not an ISO 9362 BIC.
    BicFormat,
    /// A BIC with an unknown country.
    BicCountry,
    /// Not an ISO 11649 RF reference.
    CreditorReferenceFormat,
    /// Fails MOD 97-10.
    CreditorReferenceChecksum,
    /// Not in euro.
    CurrencyNotEur,
    /// Not an ISO 4217 currency.
    CurrencyNotIso,
    /// Not the payment's currency.
    CurrencyMismatch,
    /// The serialised payment is over the standard's byte limit.
    PayloadTooLong {
        /// The serialised size.
        bytes: usize,
        /// The limit.
        limit: usize,
    },
}

impl Problem {
    /// The reason key.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::TooLong(_) => "too_long",
            Self::TooShort(_) => "too_short",
            Self::InvalidFormat => "invalid_format",
            Self::OutOfRange => "out_of_range",
            Self::UnsupportedScheme => "unsupported_scheme",
            Self::MutuallyExclusive(_) => "mutually_exclusive",
            Self::UnsupportedInVersion(_) => "unsupported_in_version",
            Self::Unrepresentable(_) => "unrepresentable",
            Self::IbanFormat => "iban_format",
            Self::IbanCountry => "iban_country",
            Self::IbanLength => "iban_length",
            Self::IbanChecksum => "iban_checksum",
            Self::BicFormat => "bic_format",
            Self::BicCountry => "bic_country",
            Self::CreditorReferenceFormat => "creditor_reference_format",
            Self::CreditorReferenceChecksum => "creditor_reference_checksum",
            Self::CurrencyNotEur => "currency_not_eur",
            Self::CurrencyNotIso => "currency_not_iso",
            Self::CurrencyMismatch => "currency_mismatch",
            Self::PayloadTooLong { .. } => "payload_too_long",
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Required => formatter.write_str("is required"),
            Self::TooLong(max) => write!(formatter, "exceeds the maximum length of {max}"),
            Self::TooShort(min) => write!(formatter, "is shorter than the minimum length of {min}"),
            Self::InvalidFormat => formatter.write_str("is not in a valid format"),
            Self::OutOfRange => formatter.write_str("is out of range"),
            Self::UnsupportedScheme => formatter.write_str("uses a scheme that is not allowed"),
            Self::MutuallyExclusive(other) => write!(formatter, "cannot be combined with [{other}]"),
            Self::UnsupportedInVersion(version) => write!(formatter, "is not supported by version {version}"),
            Self::Unrepresentable(charset) => write!(formatter, "contains characters that {charset} cannot represent"),
            Self::IbanFormat => formatter.write_str("does not have the structure of an IBAN"),
            Self::IbanCountry => formatter.write_str("uses a country code without an IBAN format"),
            Self::IbanLength => formatter.write_str("has the wrong length for its country"),
            Self::IbanChecksum | Self::CreditorReferenceChecksum => {
                formatter.write_str("fails the ISO 7064 MOD 97-10 check")
            }
            Self::BicFormat => formatter.write_str("is not an ISO 9362 BIC (8 or 11 characters)"),
            Self::BicCountry => formatter.write_str("contains an unknown country code"),
            Self::CreditorReferenceFormat => formatter.write_str("is not an ISO 11649 RF reference"),
            Self::CurrencyNotEur => formatter.write_str("must be in euro"),
            Self::CurrencyNotIso => formatter.write_str("must use an ISO 4217 currency"),
            Self::CurrencyMismatch => formatter.write_str("must use the same currency as the payment"),
            Self::PayloadTooLong { bytes, limit } => write!(formatter, "is {bytes} bytes; the limit is {limit}"),
        }
    }
}

/// The stage a PAY by square string failed to decode at.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BySquareDecode {
    /// Not base32hex.
    #[error("The PAY by square string is not valid base32hex.")]
    Base32Hex,
    /// The header isn't a supported payment document.
    #[error("The PAY by square header does not describe a supported payment document.")]
    Header,
    /// The length field doesn't match the data.
    #[error("The PAY by square length field is inconsistent with the data.")]
    Length,
    /// The CRC32 doesn't match.
    #[error("The PAY by square checksum does not match the data.")]
    Crc,
    /// The wrong number of fields.
    #[error("The PAY by square data has the wrong number of fields for its version.")]
    Fields,
    /// A field holds an invalid value.
    #[error("The PAY by square field [{field}] holds an invalid value.")]
    Value {
        /// The field.
        field: String,
    },
    /// The LZMA stream is corrupt.
    #[error("Corrupt LZMA stream: {0}.")]
    Lzma(&'static str),
}

impl BySquareDecode {
    /// The reason key.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Base32Hex => "bysquare_base32hex",
            Self::Header => "bysquare_header",
            Self::Length => "bysquare_length",
            Self::Crc => "bysquare_crc",
            Self::Fields => "bysquare_fields",
            Self::Value { .. } => "bysquare_value",
            Self::Lzma(_) => "bysquare_lzma",
        }
    }

    pub(crate) fn value(field: impl Into<String>) -> QrError {
        Self::Value { field: field.into() }.into()
    }
}

/// Why a matrix could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MatrixDecode {
    /// Not a Model 2 symbol size.
    #[error("A {0}-module matrix is not a QR Code Model 2 symbol size (21-177, step 4).")]
    Size(usize),
    /// Neither copy of the format information decodes.
    #[error("Neither copy of the format information decodes to a valid BCH code word.")]
    Format,
    /// The version information doesn't match the size.
    #[error("The version information does not match the symbol size.")]
    Version,
    /// A block's Reed-Solomon syndrome isn't zero.
    #[error("Block {0} has a non-zero Reed-Solomon syndrome.")]
    ErrorCorrection(usize),
    /// The segment stream is malformed.
    #[error("Malformed segment stream: {0}.")]
    Segment(&'static str),
}

impl MatrixDecode {
    /// The reason key.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Size(_) => "decode_size",
            Self::Format => "decode_format",
            Self::Version => "decode_version",
            Self::ErrorCorrection(_) => "decode_error_correction",
            Self::Segment(_) => "decode_segment",
        }
    }
}

/// Shorthand for an [`InvalidPayload`] error.
pub(crate) fn payload(payload_type: &str, field: &str, problem: Problem) -> QrError {
    InvalidPayload::new(payload_type, field, problem).into()
}
