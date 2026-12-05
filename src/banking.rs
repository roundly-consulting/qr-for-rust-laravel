//! Bank identifiers: IBAN (ISO 13616, SWIFT IBAN Registry), BIC (ISO 9362) and the ISO 11649
//! creditor reference, validated exactly as the PHP twin does.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Problem, QrError, payload};
use crate::php;

/// The SWIFT IBAN Registry release the table follows.
pub const IBAN_REGISTRY_RELEASE: &str = "2026-09";

/// European Economic Area countries: the EU 27 plus Iceland, Liechtenstein and Norway.
pub const EEA: [&str; 30] = [
    "AT", "BE", "BG", "HR", "CY", "CZ", "DK", "EE", "FI", "FR", "DE", "GR", "HU", "IE", "IT", "LV", "LT", "LU", "MT",
    "NL", "PL", "PT", "RO", "SK", "SI", "ES", "SE", "IS", "LI", "NO",
];

const REGISTRY: [(&str, usize, &str); 89] = [
    ("AD", 24, "4!n4!n12!c"),
    ("AE", 23, "3!n16!n"),
    ("AL", 28, "8!n16!c"),
    ("AT", 20, "5!n11!n"),
    ("AZ", 28, "4!a20!c"),
    ("BA", 20, "3!n3!n8!n2!n"),
    ("BE", 16, "3!n7!n2!n"),
    ("BG", 22, "4!a4!n2!n8!c"),
    ("BH", 22, "4!a14!c"),
    ("BI", 27, "5!n5!n11!n2!n"),
    ("BR", 29, "8!c5!n10!n1!c1!c"),
    ("BY", 28, "4!c4!n16!c"),
    ("CH", 21, "5!n12!c"),
    ("CR", 22, "4!n14!n"),
    ("CY", 28, "3!n5!n16!c"),
    ("CZ", 24, "4!n16!n"),
    ("DE", 22, "8!n10!n"),
    ("DJ", 27, "5!n5!n11!n2!n"),
    ("DK", 18, "4!n9!n1!n"),
    ("DO", 28, "4!c20!n"),
    ("EE", 20, "2!n14!n"),
    ("EG", 29, "4!n4!n17!n"),
    ("ES", 24, "4!n4!n1!n1!n10!n"),
    ("FI", 18, "3!n11!n"),
    ("FK", 18, "2!a12!n"),
    ("FO", 18, "4!n9!n1!n"),
    ("FR", 27, "5!n5!n11!c2!n"),
    ("GB", 22, "4!a6!n8!n"),
    ("GE", 22, "2!a16!n"),
    ("GI", 23, "4!a15!c"),
    ("GL", 18, "4!n9!n1!n"),
    ("GR", 27, "3!n4!n16!c"),
    ("GT", 28, "4!c20!c"),
    ("HN", 28, "4!a20!n"),
    ("HR", 21, "7!n10!n"),
    ("HU", 28, "3!n4!n1!n15!n1!n"),
    ("IE", 22, "4!a6!n8!n"),
    ("IL", 23, "3!n3!n13!n"),
    ("IQ", 23, "4!a3!n12!n"),
    ("IS", 26, "4!n2!n6!n10!n"),
    ("IT", 27, "1!a5!n5!n12!c"),
    ("JO", 30, "4!a4!n18!c"),
    ("KW", 30, "4!a22!c"),
    ("KZ", 20, "3!n13!c"),
    ("LB", 28, "4!n20!c"),
    ("LC", 32, "4!a24!c"),
    ("LI", 21, "5!n12!c"),
    ("LT", 20, "5!n11!n"),
    ("LU", 20, "3!n13!c"),
    ("LV", 21, "4!a13!c"),
    ("LY", 25, "3!n3!n15!n"),
    ("MC", 27, "5!n5!n11!c2!n"),
    ("MD", 24, "2!c18!c"),
    ("ME", 22, "3!n13!n2!n"),
    ("MK", 19, "3!n10!c2!n"),
    ("MN", 20, "4!n12!n"),
    ("MR", 27, "5!n5!n11!n2!n"),
    ("MT", 31, "4!a5!n18!c"),
    ("MU", 30, "4!a2!n2!n12!n3!n3!a"),
    ("NI", 28, "4!a20!n"),
    ("NL", 18, "4!a10!n"),
    ("NO", 15, "4!n6!n1!n"),
    ("OM", 23, "3!n16!c"),
    ("PK", 24, "4!a16!c"),
    ("PL", 28, "8!n16!n"),
    ("PS", 29, "4!a21!c"),
    ("PT", 25, "4!n4!n11!n2!n"),
    ("QA", 29, "4!a21!c"),
    ("RO", 24, "4!a16!c"),
    ("RS", 22, "3!n13!n2!n"),
    ("RU", 33, "9!n5!n15!c"),
    ("SA", 24, "2!n18!c"),
    ("SC", 31, "4!a2!n2!n16!n3!a"),
    ("SD", 18, "2!n12!n"),
    ("SE", 24, "3!n16!n1!n"),
    ("SI", 19, "5!n8!n2!n"),
    ("SK", 24, "4!n6!n10!n"),
    ("SM", 27, "1!a5!n5!n12!c"),
    ("SO", 23, "4!n3!n12!n"),
    ("ST", 25, "4!n4!n11!n2!n"),
    ("SV", 28, "4!a20!n"),
    ("TL", 23, "3!n14!n2!n"),
    ("TN", 24, "2!n3!n13!n2!n"),
    ("TR", 26, "5!n1!n16!c"),
    ("UA", 29, "6!n19!c"),
    ("VA", 22, "3!n15!n"),
    ("VG", 24, "4!a16!n"),
    ("XK", 20, "4!n10!n2!n"),
    ("YE", 30, "4!a4!n18!c"),
];
const COUNTRY_CODES: [&str; 250] = [
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ", "BA", "BB", "BD",
    "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA",
    "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN", "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE",
    "DJ", "DK", "DM", "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA",
    "GB", "GD", "GE", "GF", "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK",
    "HM", "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP",
    "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LS", "LT",
    "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS",
    "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA", "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ",
    "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS",
    "RU", "RW", "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST",
    "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO", "TR", "TT", "TV", "TW",
    "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI", "VN", "VU", "WF", "WS", "YE", "YT", "ZA",
    "ZM", "ZW", "XK",
];

/// Whether `code` is an ISO 3166-1 alpha-2 country code (or XK, Kosovo).
pub fn is_country_code(code: &str) -> bool {
    COUNTRY_CODES.contains(&code)
}

/// The ISO 7064 MOD 97-10 remainder of an alphanumeric string (A = 10 … Z = 35).
pub fn mod97(alphanumeric: &str) -> u32 {
    let mut digits = String::with_capacity(alphanumeric.len() * 2);
    for character in alphanumeric.to_ascii_uppercase().chars() {
        if character.is_ascii_alphabetic() {
            digits.push_str(&(u32::from(character) - 55).to_string());
        } else {
            digits.push(character);
        }
    }
    digits.as_bytes().chunks(7).fold(0, |remainder, chunk| {
        let chunk = std::str::from_utf8(chunk).unwrap_or_default();
        format!("{remainder}{chunk}")
            .parse::<u64>()
            .map_or(0, |value| u32::try_from(value % 97).unwrap_or(0))
    })
}

/// Whether two check digits are ones an issuer can produce (02–98).
fn issuable_check_digits(check_digits: &str) -> bool {
    check_digits.len() == 2
        && php::is_digits(check_digits)
        && check_digits.parse::<u8>().is_ok_and(|value| (2..=98).contains(&value))
}

fn bban_matches(bban: &str, structure: &str) -> bool {
    let mut rest = bban.as_bytes();
    let mut spec = structure;
    while !spec.is_empty() {
        let Some(bang) = spec.find('!') else { return false };
        let Ok(count) = spec[..bang].parse::<usize>() else {
            return false;
        };
        let Some(class) = spec.as_bytes().get(bang + 1).copied() else {
            return false;
        };
        spec = &spec[bang + 2..];
        if rest.len() < count {
            return false;
        }
        let (part, tail) = rest.split_at(count);
        let valid = part.iter().all(|byte| match class {
            b'n' => byte.is_ascii_digit(),
            b'a' => byte.is_ascii_uppercase(),
            _ => byte.is_ascii_digit() || byte.is_ascii_uppercase(),
        });
        if !valid {
            return false;
        }
        rest = tail;
    }
    rest.is_empty()
}

fn groups_of_four(value: &str) -> String {
    value
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A validated International Bank Account Number: known country, exact length, the registry's
/// BBAN structure and MOD 97-10 check digits in 02–98.
///
/// ```
/// use qr_for_rust_laravel::banking::Iban;
///
/// let iban = Iban::parse("sk96 1100 0000 0029 1859 9669")?;
/// assert_eq!(iban.electronic(), "SK9611000000002918599669");
/// assert_eq!(iban.formatted(), "SK96 1100 0000 0029 1859 9669");
/// assert!(iban.is_eea());
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Iban(String);

impl Iban {
    /// Parses an IBAN: Unicode spaces, no-break spaces and dashes are stripped and letters
    /// upper-cased.
    pub fn parse(value: &str) -> Result<Self, QrError> {
        let error = |problem| payload("IBAN", "iban", problem);
        let iban: String = value
            .chars()
            .filter(|&character| !(php::is_pcre_unicode_space(character) || character == '-'))
            .collect::<String>()
            .to_ascii_uppercase();
        let bytes = iban.as_bytes();
        let shaped = bytes.len() > 4
            && bytes[..2].iter().all(u8::is_ascii_uppercase)
            && bytes[2..4].iter().all(u8::is_ascii_digit)
            && bytes[4..]
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit());
        if !shaped {
            return Err(error(Problem::IbanFormat));
        }
        let country = &iban[..2];
        let Some((_, length, structure)) = REGISTRY.iter().find(|(code, ..)| *code == country) else {
            return Err(error(Problem::IbanCountry));
        };
        if iban.len() != *length {
            return Err(error(Problem::IbanLength));
        }
        if !bban_matches(&iban[4..], structure) {
            return Err(error(Problem::IbanFormat));
        }
        if !issuable_check_digits(&iban[2..4]) || mod97(&format!("{}{}", &iban[4..], &iban[..4])) != 1 {
            return Err(error(Problem::IbanChecksum));
        }
        Ok(Self(iban))
    }

    /// Whether `value` parses.
    pub fn is_valid(value: &str) -> bool {
        Self::parse(value).is_ok()
    }

    /// The country: `SK`.
    pub fn country(&self) -> &str {
        &self.0[..2]
    }

    /// The check digits: `96`.
    pub fn check_digits(&self) -> &str {
        &self.0[2..4]
    }

    /// The BBAN.
    pub fn bban(&self) -> &str {
        &self.0[4..]
    }

    /// The compact form: `SK9611000000002918599669`.
    pub fn electronic(&self) -> &str {
        &self.0
    }

    /// The print form in groups of four: `SK96 1100 0000 0029 1859 9669`.
    pub fn formatted(&self) -> String {
        groups_of_four(&self.0)
    }

    /// Whether the country is in the EEA.
    pub fn is_eea(&self) -> bool {
        EEA.contains(&self.country())
    }

    /// The value to store in a column (the PHP twin's `AsIban` cast): the compact form.
    pub fn to_column(&self) -> String {
        self.0.clone()
    }

    /// Reads a stored column: `None` for `NULL` or an empty value, an error for an invalid one.
    pub fn from_column(value: Option<&str>) -> Result<Option<Self>, QrError> {
        value.filter(|value| !value.is_empty()).map(Self::parse).transpose()
    }
}

impl fmt::Display for Iban {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::str::FromStr for Iban {
    type Err = QrError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl Serialize for Iban {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Iban {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

/// PCRE `\s` without the `u` flag: ASCII whitespace.
fn strip_ascii_space(value: &str) -> String {
    value
        .chars()
        .filter(|character| !matches!(character, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
        .collect::<String>()
        .to_ascii_uppercase()
}

/// A Business Identifier Code (ISO 9362): 4 letters institution, 2 letters country,
/// 2 alphanumerics location and an optional 3-alphanumeric branch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bic(String);

impl Bic {
    /// Parses a BIC: ASCII whitespace stripped, letters upper-cased.
    pub fn parse(value: &str) -> Result<Self, QrError> {
        let bic = strip_ascii_space(value);
        let bytes = bic.as_bytes();
        let alnum = |byte: &u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
        let shaped = (bytes.len() == 8 || bytes.len() == 11)
            && bytes[..6].iter().all(u8::is_ascii_uppercase)
            && bytes[6..].iter().all(alnum);
        if !shaped {
            return Err(payload("BIC", "bic", Problem::BicFormat));
        }
        if !is_country_code(&bic[4..6]) {
            return Err(payload("BIC", "bic", Problem::BicCountry));
        }
        Ok(Self(bic))
    }

    /// Whether `value` parses.
    pub fn is_valid(value: &str) -> bool {
        Self::parse(value).is_ok()
    }

    /// The institution code.
    pub fn institution(&self) -> &str {
        &self.0[..4]
    }

    /// The country.
    pub fn country(&self) -> &str {
        &self.0[4..6]
    }

    /// The location.
    pub fn location(&self) -> &str {
        &self.0[6..8]
    }

    /// The branch, for an 11-character BIC.
    pub fn branch(&self) -> Option<&str> {
        self.0.get(8..11)
    }

    /// Whether it is a test BIC (`0` as the second location character).
    pub fn is_test_code(&self) -> bool {
        self.0.as_bytes().get(7) == Some(&b'0')
    }

    /// The BIC.
    pub fn value(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Bic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An ISO 11649 structured creditor reference: `RF`, two check digits and 1–21 alphanumerics.
///
/// ```
/// use qr_for_rust_laravel::banking::CreditorReference;
///
/// assert_eq!(CreditorReference::generate("539007547034")?.electronic(), "RF18539007547034");
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CreditorReference(String);

fn alphanumeric_reference(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

impl CreditorReference {
    /// Parses a reference: ASCII whitespace stripped, letters upper-cased.
    pub fn parse(value: &str) -> Result<Self, QrError> {
        let reference = strip_ascii_space(value);
        let shaped = reference.starts_with("RF")
            && reference.len() >= 5
            && reference.as_bytes()[2..4].iter().all(u8::is_ascii_digit)
            && alphanumeric_reference(&reference[4..], 1, 21);
        if !shaped {
            return Err(payload(
                "Creditor reference",
                "reference",
                Problem::CreditorReferenceFormat,
            ));
        }
        if !issuable_check_digits(&reference[2..4]) || mod97(&format!("{}{}", &reference[4..], &reference[..4])) != 1 {
            return Err(payload(
                "Creditor reference",
                "reference",
                Problem::CreditorReferenceChecksum,
            ));
        }
        Ok(Self(reference))
    }

    /// Computes the check digits for a reference (`539007547034` → `RF18539007547034`).
    pub fn generate(reference: &str) -> Result<Self, QrError> {
        let reference = strip_ascii_space(reference);
        if !alphanumeric_reference(&reference, 1, 21) {
            return Err(payload(
                "Creditor reference",
                "reference",
                Problem::CreditorReferenceFormat,
            ));
        }
        let check = 98 - mod97(&format!("{reference}RF00"));
        Ok(Self(format!("RF{check:02}{reference}")))
    }

    /// Whether `value` parses.
    pub fn is_valid(value: &str) -> bool {
        Self::parse(value).is_ok()
    }

    /// The compact form.
    pub fn electronic(&self) -> &str {
        &self.0
    }

    /// The print form in groups of four.
    pub fn formatted(&self) -> String {
        groups_of_four(&self.0)
    }
}

impl fmt::Display for CreditorReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
