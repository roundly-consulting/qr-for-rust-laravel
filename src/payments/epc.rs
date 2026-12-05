//! SEPA credit transfer codes (EPC069-12 v3.1, "`GiroCode`").

use money_for_rust_laravel::Money;

use super::amounts;
use crate::banking::{Bic, CreditorReference, Iban};
use crate::charsets;
use crate::enums::{EciMode, EpcCharset, EpcVersion, ErrorCorrection, Segmentation, Sensitivity};
use crate::error::{Problem, QrError, payload};
use crate::payloads::{LockedOption, Payload, PayloadRequirements, clean_text, trans};
use crate::php;

const TYPE: &str = "EPC";

/// A SEPA credit transfer code: LF-separated elements, the last populated element without a
/// trailing separator, at most 331 bytes in the declared character set, error correction M and
/// at most version 13 (both fixed by the standard).
#[derive(Clone, Debug)]
pub struct EpcPayment {
    name: String,
    iban: Iban,
    bic: Option<Bic>,
    amount: Option<Money>,
    purpose: Option<String>,
    reference: Option<CreditorReference>,
    structured_reference: Option<String>,
    text: Option<String>,
    information: Option<String>,
    version: Option<EpcVersion>,
    charset: Option<EpcCharset>,
    strict_charset: Option<bool>,
}

/// Builds an [`EpcPayment`]; [`EpcPaymentBuilder::build`] checks it.
#[derive(Clone, Debug)]
#[must_use]
pub struct EpcPaymentBuilder {
    name: String,
    iban: String,
    bic: Option<String>,
    amount: Option<Money>,
    purpose: Option<String>,
    reference: Option<String>,
    text: Option<String>,
    information: Option<String>,
    version: Option<EpcVersion>,
    charset: Option<EpcCharset>,
    strict_charset: Option<bool>,
}

impl EpcPaymentBuilder {
    /// The beneficiary's BIC (blank is none; version 001 requires it, 002 only outside the EEA).
    pub fn bic(mut self, bic: impl Into<String>) -> Self {
        self.bic = Some(bic.into());
        self
    }

    /// The amount: euro, 0.01 to 999 999 999.99.
    pub fn amount(mut self, amount: Money) -> Self {
        self.amount = Some(amount);
        self
    }

    /// The purpose code (1–4 upper-case letters or digits, e.g. `GDDS`).
    pub fn purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = Some(purpose.into());
        self
    }

    /// The structured reference: an ISO 11649 `RF` reference (checked), or any other 1–35
    /// characters. Excludes [`text`](Self::text).
    pub fn reference(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    /// The unstructured remittance text (up to 140 characters).
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// The beneficiary-to-originator information (up to 70 characters).
    pub fn information(mut self, information: impl Into<String>) -> Self {
        self.information = Some(information.into());
        self
    }

    /// The EPC version (the `qr` configuration's when unset).
    pub fn version(mut self, version: EpcVersion) -> Self {
        self.version = Some(version);
        self
    }

    /// The character set (the configuration's when unset).
    pub fn charset(mut self, charset: EpcCharset) -> Self {
        self.charset = Some(charset);
        self
    }

    /// Whether text must stay inside the SEPA Latin subset (the configuration's when unset).
    pub fn strict_charset(mut self, strict: bool) -> Self {
        self.strict_charset = Some(strict);
        self
    }

    /// The checked payment.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a blank or over-70-character name, an invalid IBAN or BIC,
    /// over-long text, information or reference, an invalid RF reference, a non-euro or
    /// out-of-range amount, a malformed purpose code, or a reference together with text.
    pub fn build(self) -> Result<EpcPayment, QrError> {
        let name = text(Some(&self.name), "name", 70, true)?.unwrap_or_default();
        let iban = Iban::parse(&self.iban)?;
        let bic = match self.bic.as_deref() {
            Some(bic) if !php::trim(bic).is_empty() => Some(Bic::parse(bic)?),
            _ => None,
        };
        let text_value = text(self.text.as_deref(), "text", 140, false)?;
        let information = text(self.information.as_deref(), "information", 70, false)?;
        if let Some(amount) = &self.amount {
            if !amount.currency().is_iso() {
                return Err(payload(TYPE, "amount", Problem::CurrencyNotIso));
            }
            if amount.currency().code() != "EUR" {
                return Err(payload(TYPE, "amount", Problem::CurrencyNotEur));
            }
            if !amounts::fits_epc_range(amount) {
                return Err(payload(TYPE, "amount", Problem::OutOfRange));
            }
        }
        if let Some(purpose) = &self.purpose
            && !((1..=4).contains(&purpose.len())
                && purpose
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()))
        {
            return Err(payload(TYPE, "purpose", Problem::InvalidFormat));
        }
        let (reference, structured_reference) = parse_reference(self.reference.as_deref())?;
        if structured_reference.is_some() && text_value.is_some() {
            return Err(payload(
                TYPE,
                "text",
                Problem::MutuallyExclusive("reference".to_owned()),
            ));
        }
        Ok(EpcPayment {
            name,
            iban,
            bic,
            amount: self.amount,
            purpose: self.purpose,
            reference,
            structured_reference,
            text: text_value,
            information,
            version: self.version,
            charset: self.charset,
            strict_charset: self.strict_charset,
        })
    }
}

/// A text field: cleaned and trimmed, `None` when blank.
fn text(value: Option<&str>, field: &str, max: usize, required: bool) -> Result<Option<String>, QrError> {
    let value = value
        .map(|value| php::trim(&clean_text(value)).to_owned())
        .filter(|value| !value.is_empty());
    let Some(value) = value else {
        return if required {
            Err(payload(TYPE, field, Problem::Required))
        } else {
            Ok(None)
        };
    };
    if value.chars().count() > max {
        return Err(payload(TYPE, field, Problem::TooLong(max)));
    }
    Ok(Some(value))
}

/// An RF reference is validated as ISO 11649; any other structured reference is kept as given.
fn parse_reference(reference: Option<&str>) -> Result<(Option<CreditorReference>, Option<String>), QrError> {
    let Some(reference) = reference.map(|reference| php::trim(&clean_text(reference)).to_owned()) else {
        return Ok((None, None));
    };
    if reference.is_empty() {
        return Ok((None, None));
    }
    if reference.chars().count() > 35 {
        return Err(payload(TYPE, "reference", Problem::TooLong(35)));
    }
    if reference
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("RF"))
    {
        let creditor = CreditorReference::parse(&reference)?;
        let electronic = creditor.electronic().to_owned();
        return Ok((Some(creditor), Some(electronic)));
    }
    Ok((None, Some(reference)))
}

/// `^[A-Za-z0-9/\-?:().,'+ ]*$`.
fn is_sepa_latin(value: &str) -> bool {
    php::strip_final_newline(value)
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/-?:().,'+ ".contains(&byte))
}

const FIELDS: [&str; 12] = [
    "service",
    "version",
    "charset",
    "identification",
    "bic",
    "name",
    "iban",
    "amount",
    "purpose",
    "reference",
    "text",
    "information",
];

impl EpcPayment {
    /// The longest payload, in bytes.
    pub const MAX_BYTES: usize = 331;

    /// The largest version the standard allows.
    pub const MAX_VERSION: u8 = 13;

    /// A payment to `name` at `iban`.
    pub fn builder(name: impl Into<String>, iban: impl Into<String>) -> EpcPaymentBuilder {
        EpcPaymentBuilder {
            name: name.into(),
            iban: iban.into(),
            bic: None,
            amount: None,
            purpose: None,
            reference: None,
            text: None,
            information: None,
            version: None,
            charset: None,
            strict_charset: None,
        }
    }

    /// Fills the settings left unset (the manager passes the `qr` configuration's).
    #[must_use]
    pub fn with_defaults(mut self, version: EpcVersion, charset: EpcCharset, strict_charset: bool) -> Self {
        self.version = self.version.or(Some(version));
        self.charset = self.charset.or(Some(charset));
        self.strict_charset = self.strict_charset.or(Some(strict_charset));
        self
    }

    /// Parses an EPC payload (LF or CRLF separators) back into a payment.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an over-long payload, the wrong number of elements, a bad
    /// service tag, version, character set or amount, or any field the builder refuses.
    pub fn parse(payload_bytes: &[u8]) -> Result<Self, QrError> {
        if payload_bytes.len() > Self::MAX_BYTES {
            return Err(payload(
                TYPE,
                "payload",
                Problem::PayloadTooLong {
                    bytes: payload_bytes.len(),
                    limit: Self::MAX_BYTES,
                },
            ));
        }
        let mut normalized = Vec::with_capacity(payload_bytes.len());
        let mut index = 0;
        while index < payload_bytes.len() {
            if payload_bytes[index] == b'\r' && payload_bytes.get(index + 1) == Some(&b'\n') {
                index += 1;
            }
            normalized.push(payload_bytes[index]);
            index += 1;
        }
        // EPC069-12 forbids a trailing separator, but one is tolerated consistently.
        if normalized.last() == Some(&b'\n') {
            normalized.pop();
        }
        let mut lines: Vec<&[u8]> = normalized.split(|&byte| byte == b'\n').collect();
        let invalid = |field: &str| payload(TYPE, field, Problem::InvalidFormat);
        if lines.len() < 7 || lines.len() > 12 || lines[0] != b"BCD" || lines[3] != b"SCT" {
            return Err(invalid("payload"));
        }
        let version = std::str::from_utf8(lines[1])
            .ok()
            .and_then(EpcVersion::try_from_value)
            .ok_or_else(|| invalid("version"))?;
        let charset = match lines[2] {
            [digit @ b'1'..=b'8'] => EpcCharset::from_code(i64::from(digit - b'0')),
            _ => None,
        }
        .ok_or_else(|| invalid("charset"))?;
        lines.resize(12, b"");
        let lines: Vec<String> = if charset == EpcCharset::Utf8 {
            lines
                .iter()
                .map(|line| String::from_utf8(line.to_vec()))
                .collect::<Result<_, _>>()
                .map_err(|_| invalid("charset"))?
        } else {
            lines.iter().map(|line| charsets::decode_lossy(line, charset)).collect()
        };
        let mut builder = Self::builder(lines[5].clone(), lines[6].clone())
            .version(version)
            .charset(charset);
        if !lines[7].is_empty() {
            let decimal = lines[7]
                .strip_prefix("EUR")
                .filter(|decimal| is_epc_decimal(decimal))
                .ok_or_else(|| invalid("amount"))?;
            builder = builder.amount(amounts::from_decimal(decimal, "EUR").ok_or_else(|| invalid("amount"))?);
        }
        let optional = |line: &String| (!line.is_empty()).then(|| line.clone());
        builder.bic = optional(&lines[4]);
        builder.purpose = optional(&lines[8]);
        builder.reference = optional(&lines[9]);
        builder.text = optional(&lines[10]);
        builder.information = optional(&lines[11]);
        builder.build()
    }

    /// The beneficiary's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The beneficiary's IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The beneficiary's BIC.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The amount.
    pub fn amount(&self) -> Option<&Money> {
        self.amount.as_ref()
    }

    /// The purpose code.
    pub fn purpose(&self) -> Option<&str> {
        self.purpose.as_deref()
    }

    /// The RF creditor reference, when the reference is one.
    pub fn creditor_reference(&self) -> Option<&CreditorReference> {
        self.reference.as_ref()
    }

    /// The structured reference as written into the code.
    pub fn reference(&self) -> Option<&str> {
        self.structured_reference.as_deref()
    }

    /// The remittance text.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The beneficiary-to-originator information.
    pub fn information(&self) -> Option<&str> {
        self.information.as_deref()
    }

    /// The version, when set.
    pub fn version(&self) -> Option<EpcVersion> {
        self.version
    }

    /// The character set, when set.
    pub fn charset(&self) -> Option<EpcCharset> {
        self.charset
    }
}

/// `^[0-9]{1,9}(\.[0-9]{1,2})?$`.
fn is_epc_decimal(decimal: &str) -> bool {
    let (whole, fraction) = match decimal.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (decimal, None),
    };
    (1..=9).contains(&whole.len())
        && php::is_digits(whole)
        && fraction.is_none_or(|fraction| (1..=2).contains(&fraction.len()) && php::is_digits(fraction))
}

impl Payload for EpcPayment {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        let version = self.version.unwrap_or(EpcVersion::V002);
        let charset = self.charset.unwrap_or(EpcCharset::Utf8);
        if self.bic.is_none() && version.bic_required_for(&self.iban) {
            return Err(payload(TYPE, "bic", Problem::Required));
        }
        if self.strict_charset == Some(true) {
            for (field, value) in [
                ("name", Some(&self.name)),
                ("text", self.text.as_ref()),
                ("information", self.information.as_ref()),
                ("reference", self.structured_reference.as_ref()),
            ] {
                if value.is_some_and(|value| !is_sepa_latin(value)) {
                    return Err(payload(
                        TYPE,
                        field,
                        Problem::Unrepresentable("the SEPA Latin character set".to_owned()),
                    ));
                }
            }
        }
        let mut elements = vec![
            "BCD".to_owned(),
            version.as_str().to_owned(),
            charset.code().to_string(),
            "SCT".to_owned(),
            self.bic.as_ref().map_or_default(|bic| bic.value().to_owned()),
            self.name.clone(),
            self.iban.electronic().to_owned(),
            self.amount
                .as_ref()
                .map_or_default(|amount| format!("EUR{}", amounts::decimal(amount))),
            self.purpose.clone().unwrap_or_default(),
            self.structured_reference.clone().unwrap_or_default(),
            self.text.clone().unwrap_or_default(),
            self.information.clone().unwrap_or_default(),
        ];
        while elements.last().is_some_and(String::is_empty) {
            elements.pop();
        }
        let joined = elements.join("\n");
        let bytes = if charset == EpcCharset::Utf8 {
            joined.into_bytes()
        } else {
            charsets::encode(&joined, charset).map_err(|_| {
                let field = elements
                    .iter()
                    .position(|element| charsets::encode(element, charset).is_err())
                    .map_or("payload", |index| FIELDS[index]);
                payload(TYPE, field, Problem::Unrepresentable(charset.encoding_name()))
            })?
        };
        if bytes.len() > Self::MAX_BYTES {
            return Err(payload(
                TYPE,
                "payload",
                Problem::PayloadTooLong {
                    bytes: bytes.len(),
                    limit: Self::MAX_BYTES,
                },
            ));
        }
        Ok(bytes)
    }

    fn requirements(&self) -> PayloadRequirements {
        PayloadRequirements {
            error_correction: Some(ErrorCorrection::Medium),
            max_version: Some(Self::MAX_VERSION),
            segmentation: Some(Segmentation::Byte),
            eci: Some(EciMode::Never),
            boost_error_correction: Some(false),
            locked: vec![
                LockedOption::ErrorCorrection,
                LockedOption::Eci,
                LockedOption::Segmentation,
                LockedOption::BoostErrorCorrection,
            ],
        }
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.epc", &[]))
    }

    fn apply_config(&mut self, config: &crate::QrConfig) {
        self.version = self.version.or(Some(config.epc_version));
        self.charset = self.charset.or(Some(config.epc_charset));
        self.strict_charset = self.strict_charset.or(Some(config.epc_strict_charset));
    }
}
