//! Phone numbers, text messages, contacts and places.

use crate::enums::{Segmentation, Sensitivity, SmsFormat};
use crate::error::{Problem, QrError, payload};
use crate::php;

use super::text::assert_address;
use super::{Payload, PayloadRequirements, trans};

/// A `tel:` link (RFC 3966). Visual separators (spaces, dashes, dots, parentheses, slashes)
/// are stripped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    number: String,
}

impl Phone {
    /// A link to call `number`.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] when nothing but separators is given, or the rest isn't an
    /// optional `+` and 3–20 digits.
    pub fn new(number: &str) -> Result<Self, QrError> {
        Ok(Self {
            number: normalize_phone(number, "Phone", "number")?,
        })
    }

    /// The normalised number.
    pub fn number(&self) -> &str {
        &self.number
    }
}

/// Strips the separators and checks the shape.
pub(crate) fn normalize_phone(number: &str, payload_type: &str, field: &str) -> Result<String, QrError> {
    let stripped: String = number
        .chars()
        .filter(|&character| {
            !(php::is_pcre_unicode_space(character) || matches!(character, '\u{A0}' | '-' | '.' | '(' | ')' | '/'))
        })
        .collect();
    if stripped.is_empty() {
        return Err(payload(payload_type, field, Problem::Required));
    }
    let digits = stripped.strip_prefix('+').unwrap_or(&stripped);
    if !(3..=20).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(payload(payload_type, field, Problem::InvalidFormat));
    }
    Ok(stripped)
}

impl Payload for Phone {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(format!("tel:{}", self.number).into_bytes())
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.phone", &[]))
    }
}

/// A text message: `SMSTO:+421…:message`, or the RFC 5724 `sms:+421…?body=message` form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sms {
    number: String,
    message: Option<String>,
    format: SmsFormat,
}

impl Sms {
    /// A message to `number`, in the `SMSTO:` form.
    ///
    /// # Errors
    ///
    /// As [`Phone::new`].
    pub fn new(number: &str) -> Result<Self, QrError> {
        Ok(Self {
            number: normalize_phone(number, "Sms", "number")?,
            message: None,
            format: SmsFormat::Smsto,
        })
    }

    /// With the message text.
    #[must_use]
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// In another format.
    #[must_use]
    pub fn format(mut self, format: SmsFormat) -> Self {
        self.format = format;
        self
    }

    /// The normalised number.
    pub fn number(&self) -> &str {
        &self.number
    }
}

impl Payload for Sms {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok({
            let message = self.message.as_deref().filter(|message| !message.is_empty());
            match (self.format, message) {
                (SmsFormat::Smsto, Some(message)) => format!("SMSTO:{}:{message}", self.number),
                (SmsFormat::Smsto, None) => format!("SMSTO:{}", self.number),
                (SmsFormat::Uri, Some(message)) => {
                    format!("sms:{}?body={}", self.number, php::rawurlencode(message.as_bytes()))
                }
                (SmsFormat::Uri, None) => format!("sms:{}", self.number),
            }
            .into_bytes()
        })
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.sms", &[]))
    }
}

/// A vCard 3.0 contact (RFC 2426): CRLF line breaks, `\ , ;` and newlines escaped in text
/// values, the `URL` written as a URI, no line folding.
///
/// The name is the display name (`FN`). The structured name (`N`) comes from the optional
/// name parts; with none given, the whole display name goes into the given-name component
/// (`N:;Jana Nováková;;;`) and is never guessed apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VCard {
    name: String,
    organization: Option<String>,
    title: Option<String>,
    phones: Vec<String>,
    emails: Vec<String>,
    url: Option<String>,
    address: Option<String>,
    note: Option<String>,
    parts: [String; 5],
}

/// Builds a [`VCard`]; [`VCardBuilder::build`] checks it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[must_use]
pub struct VCardBuilder {
    name: String,
    organization: Option<String>,
    title: Option<String>,
    phones: Vec<String>,
    emails: Vec<String>,
    url: Option<String>,
    address: Option<String>,
    note: Option<String>,
    family_name: Option<String>,
    given_name: Option<String>,
    additional_names: Option<String>,
    honorific_prefixes: Option<String>,
    honorific_suffixes: Option<String>,
}

macro_rules! setters {
    ($($(#[$meta:meta])* $field:ident),+ $(,)?) => {
        $(
            $(#[$meta])*
            pub fn $field(mut self, value: impl Into<String>) -> Self {
                self.$field = Some(value.into());
                self
            }
        )+
    };
}

impl VCardBuilder {
    setters! {
        /// The organisation (`ORG`).
        organization,
        /// The job title (`TITLE`).
        title,
        /// The website (`URL`).
        url,
        /// The address (`ADR`, as the street component).
        address,
        /// A note (`NOTE`).
        note,
        /// The family name (`N`).
        family_name,
        /// The given name (`N`).
        given_name,
        /// Additional names (`N`).
        additional_names,
        /// Honorific prefixes (`N`).
        honorific_prefixes,
        /// Honorific suffixes (`N`).
        honorific_suffixes,
    }

    /// Phone numbers (`TEL`), normalised as [`Phone`] does.
    pub fn phones<I: IntoIterator<Item = S>, S: Into<String>>(mut self, phones: I) -> Self {
        self.phones = phones.into_iter().map(Into::into).collect();
        self
    }

    /// E-mail addresses (`EMAIL`).
    pub fn emails<I: IntoIterator<Item = S>, S: Into<String>>(mut self, emails: I) -> Self {
        self.emails = emails.into_iter().map(Into::into).collect();
        self
    }

    /// The checked contact.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a blank name, a name or name part over 255 characters, an
    /// invalid e-mail address or an invalid phone number.
    pub fn build(self) -> Result<VCard, QrError> {
        if php::trim(&self.name).is_empty() {
            return Err(payload("VCard", "name", Problem::Required));
        }
        if self.name.chars().count() > 255 {
            return Err(payload("VCard", "name", Problem::TooLong(255)));
        }
        let trimmed = |value: &Option<String>| php::trim(value.as_deref().unwrap_or_default()).to_owned();
        let parts = [
            trimmed(&self.family_name),
            trimmed(&self.given_name),
            trimmed(&self.additional_names),
            trimmed(&self.honorific_prefixes),
            trimmed(&self.honorific_suffixes),
        ];
        let fields = [
            "familyName",
            "givenName",
            "additionalNames",
            "honorificPrefixes",
            "honorificSuffixes",
        ];
        for (part, field) in parts.iter().zip(fields) {
            if part.chars().count() > 255 {
                return Err(payload("VCard", field, Problem::TooLong(255)));
            }
        }
        for email in &self.emails {
            assert_address(email, "VCard", "emails")?;
        }
        let phones = self
            .phones
            .iter()
            .map(|phone| normalize_phone(phone, "VCard", "phones"))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(VCard {
            name: self.name,
            organization: self.organization,
            title: self.title,
            phones,
            emails: self.emails,
            url: self.url,
            address: self.address,
            note: self.note,
            parts,
        })
    }
}

impl VCard {
    /// A contact named `name` (the display name).
    pub fn builder(name: impl Into<String>) -> VCardBuilder {
        VCardBuilder {
            name: name.into(),
            ..VCardBuilder::default()
        }
    }

    /// The display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The normalised phone numbers.
    pub fn phones(&self) -> &[String] {
        &self.phones
    }
}

/// TEXT escaping: `\`, `,`, `;` and line breaks.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace("\r\n", "\\n")
        .replace(['\r', '\n'], "\\n")
}

/// URI values: spaces and controls percent-encoded.
fn uri(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for character in value.chars() {
        if character <= ' ' || character == '\x7F' {
            encoded.push_str(&php::rawurlencode(
                &[u8::try_from(u32::from(character)).unwrap_or(b'?')],
            ));
        } else {
            encoded.push(character);
        }
    }
    encoded
}

fn present(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|value| !value.is_empty())
}

impl Payload for VCard {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok({
            let parts: Vec<String> = self.parts.iter().map(|part| escape(part)).collect();
            let structured = if parts.iter().all(String::is_empty) {
                format!(";{};;;", escape(&self.name))
            } else {
                parts.join(";")
            };
            let mut lines = vec![
                "BEGIN:VCARD".to_owned(),
                "VERSION:3.0".to_owned(),
                format!("N:{structured}"),
                format!("FN:{}", escape(&self.name)),
            ];
            for (property, value) in [("ORG", self.organization.as_ref()), ("TITLE", self.title.as_ref())] {
                if let Some(value) = present(value) {
                    lines.push(format!("{property}:{}", escape(value)));
                }
            }
            lines.extend(self.phones.iter().map(|phone| format!("TEL:{phone}")));
            lines.extend(self.emails.iter().map(|email| format!("EMAIL:{}", escape(email))));
            if let Some(url) = present(self.url.as_ref()) {
                lines.push(format!("URL:{}", uri(url)));
            }
            if let Some(address) = present(self.address.as_ref()) {
                lines.push(format!("ADR:;;{};;;;", escape(address)));
            }
            if let Some(note) = present(self.note.as_ref()) {
                lines.push(format!("NOTE:{}", escape(note)));
            }
            lines.push("END:VCARD".to_owned());
            lines.join("\r\n").into_bytes()
        })
    }

    fn requirements(&self) -> PayloadRequirements {
        PayloadRequirements {
            segmentation: Some(Segmentation::Byte),
            ..PayloadRequirements::default()
        }
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.vcard", &[]))
    }
}

/// A `geo:` URI (RFC 5870) with up to seven decimals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    latitude: f64,
    longitude: f64,
}

impl Geo {
    /// A place.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a latitude outside ±90 or a longitude outside ±180 (or
    /// either not finite).
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, QrError> {
        if !latitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
            return Err(payload("Geo", "latitude", Problem::OutOfRange));
        }
        if !longitude.is_finite() || !(-180.0..=180.0).contains(&longitude) {
            return Err(payload("Geo", "longitude", Problem::OutOfRange));
        }
        Ok(Self { latitude, longitude })
    }

    /// The latitude.
    pub fn latitude(&self) -> f64 {
        self.latitude
    }

    /// The longitude.
    pub fn longitude(&self) -> f64 {
        self.longitude
    }
}

fn coordinate(value: f64) -> String {
    let formatted = php::trim_fixed(value, 7);
    if formatted == "-0" { "0".to_owned() } else { formatted }
}

impl Payload for Geo {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(format!("geo:{},{}", coordinate(self.latitude), coordinate(self.longitude)).into_bytes())
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Personal
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.geo", &[]))
    }
}
