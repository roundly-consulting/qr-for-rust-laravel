//! The closed option sets, with the PHP twin's values.

use std::fmt;
use std::str::FromStr;

use enums_for_rust_laravel::Helpers;
use serde::{Deserialize, Serialize};

macro_rules! options {
    ($(#[$meta:meta])* $name:ident { $($(#[$variant_meta:meta])* $variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Helpers)]
        pub enum $name {
            $($(#[$variant_meta])* #[serde(rename = $value)] $variant),+
        }

        impl $name {
            /// The PHP twin's value.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $value),+ }
            }

            /// Every value, in declaration order.
            pub const VALUES: &'static [&'static str] = &[$($value),+];

            /// Every case, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The case whose value is exactly `value` (PHP's `tryFrom`).
            pub fn try_from_value(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match crate::php::trim(value) {
                    $($value => Ok(Self::$variant),)+
                    other => Err(format!("`{other}` is not one of: {}", Self::VALUES.join(", "))),
                }
            }
        }

        impl From<&str> for $name {
            /// Parses a compile-time default.
            ///
            /// # Panics
            ///
            /// When the value isn't one of the variants: a programmer error in a default.
            fn from(value: &str) -> Self {
                value.parse().unwrap_or_else(|error: String| panic!("{error}"))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

options! {
    /// The four ISO/IEC 18004:2015 error-correction levels (§7.5.1).
    ErrorCorrection {
        /// About 7 % of the codewords can be restored.
        Low = "L",
        /// About 15 %.
        Medium = "M",
        /// About 25 %.
        Quartile = "Q",
        /// About 30 %.
        High = "H",
    }
}

impl ErrorCorrection {
    /// The two-bit indicator in the format information (ISO §7.9.1, Table 12).
    pub const fn format_bits(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 0,
            Self::Quartile => 3,
            Self::High => 2,
        }
    }

    /// The row in the error-correction tables (L, M, Q, H).
    pub const fn ordinal(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::Quartile => 2,
            Self::High => 3,
        }
    }

    /// The approximate share of codewords that can be restored.
    pub const fn recovery_percent(self) -> u8 {
        match self {
            Self::Low => 7,
            Self::Medium => 15,
            Self::Quartile => 25,
            Self::High => 30,
        }
    }

    /// The next stronger level; `None` for H.
    pub const fn stronger(self) -> Option<Self> {
        match self {
            Self::Low => Some(Self::Medium),
            Self::Medium => Some(Self::Quartile),
            Self::Quartile => Some(Self::High),
            Self::High => None,
        }
    }

    /// A lenient parse: a letter (`L`/`M`/`Q`/`H`) or a name (`low`, `medium`, `quartile`,
    /// `high`), any case, surrounding whitespace ignored.
    ///
    /// ```
    /// use qr_for_rust_laravel::ErrorCorrection;
    ///
    /// assert_eq!(ErrorCorrection::from_input(" quartile "), Some(ErrorCorrection::Quartile));
    /// assert_eq!(ErrorCorrection::from_input("x"), None);
    /// ```
    pub fn from_input(value: &str) -> Option<Self> {
        match crate::php::trim(value).to_ascii_uppercase().as_str() {
            "L" | "LOW" => Some(Self::Low),
            "M" | "MEDIUM" => Some(Self::Medium),
            "Q" | "QUARTILE" => Some(Self::Quartile),
            "H" | "HIGH" => Some(Self::High),
            _ => None,
        }
    }
}

/// Segment modes and their 4-bit indicators (ISO/IEC 18004:2015 §7.4.1, Table 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Digits, 10 bits per three.
    Numeric,
    /// `0-9A-Z $%*+-./:`, 11 bits per two.
    Alphanumeric,
    /// Raw bytes.
    Byte,
    /// Shift JIS double-byte characters, 13 bits each.
    Kanji,
    /// An Extended Channel Interpretation designator.
    Eci,
}

impl Mode {
    /// The 4-bit mode indicator.
    pub const fn indicator(self) -> u32 {
        match self {
            Self::Numeric => 0b0001,
            Self::Alphanumeric => 0b0010,
            Self::Byte => 0b0100,
            Self::Kanji => 0b1000,
            Self::Eci => 0b0111,
        }
    }

    /// The character-count indicator's length at `version` (ISO §7.4.1, Table 3); ECI has none.
    pub const fn char_count_bits(self, version: u8) -> usize {
        let group = if version <= 9 {
            0
        } else if version <= 26 {
            1
        } else {
            2
        };
        match self {
            Self::Numeric => [10, 12, 14][group],
            Self::Alphanumeric => [9, 11, 13][group],
            Self::Byte => [8, 16, 16][group],
            Self::Kanji => [8, 10, 12][group],
            Self::Eci => 0,
        }
    }

    /// The lower-case label used in reports and fixtures: `numeric`, `byte`, …
    pub const fn key(self) -> &'static str {
        match self {
            Self::Numeric => "numeric",
            Self::Alphanumeric => "alphanumeric",
            Self::Byte => "byte",
            Self::Kanji => "kanji",
            Self::Eci => "eci",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.key())
    }
}

options! {
    /// When to prefix the symbol with an ECI 26 (UTF-8) designator.
    EciMode {
        /// Only when the input is valid UTF-8 and a byte segment carries a non-ASCII byte. Kanji
        /// segments are never combined with a designator.
        Auto = "auto",
        /// Always; kanji characters are then encoded as UTF-8 bytes instead of kanji segments.
        Always = "always",
        /// Never.
        Never = "never",
    }
}

options! {
    /// How input text is split into mode segments.
    Segmentation {
        /// The shortest bit stream over mixed numeric/alphanumeric/byte(/kanji) segments.
        Optimal = "optimal",
        /// One segment in the tightest mode covering the whole input.
        Single = "single",
        /// One byte-mode segment of the raw bytes.
        Byte = "byte",
    }
}

options! {
    /// How much the encoded content may be shared: drives the memo, the SVG cache and the HTTP
    /// caching headers.
    Sensitivity {
        /// Anything a stranger may see (URLs, public text): memoised, cacheable, `public`.
        Public = "public",
        /// Personal data (payments, contact details): never shared-cached, served `private`.
        Personal = "personal",
        /// Secrets (2FA seeds, Wi-Fi passwords): never memoised or cached, served `no-store`.
        Secret = "secret",
    }
}

impl Sensitivity {
    /// Whether the content may be memoised and cached.
    pub const fn is_cacheable(self) -> bool {
        matches!(self, Self::Public)
    }

    /// The `Cache-Control` header for this sensitivity.
    pub fn cache_control(self, max_age: u32, immutable: bool) -> String {
        match self {
            Self::Public => format!(
                "public, max-age={max_age}{}",
                if immutable { ", immutable" } else { "" }
            ),
            Self::Personal => format!("private, max-age={max_age}"),
            Self::Secret => "no-store, max-age=0".to_owned(),
        }
    }
}

options! {
    /// How dark modules are drawn.
    ModuleStyle {
        /// Square modules, traced as outlines.
        Square = "square",
        /// Outlines with rounded convex corners.
        Rounded = "rounded",
        /// A circle per module.
        Dots = "dots",
    }
}

options! {
    /// How the three finder patterns are drawn.
    FinderStyle {
        /// Square rings and centres.
        Square = "square",
        /// Rounded rings and centres.
        Rounded = "rounded",
    }
}

options! {
    /// How a data URI encodes the SVG.
    DataUriEncoding {
        /// Percent-encoded (`data:image/svg+xml,…`): smaller for SVG.
        Percent = "percent",
        /// Base64 (`data:image/svg+xml;base64,…`).
        Base64 = "base64",
    }
}

options! {
    /// The text-message format.
    SmsFormat {
        /// `SMSTO:+421900000000:message`: the form most camera apps understand.
        Smsto = "smsto",
        /// `sms:+421900000000?body=message` (RFC 5724).
        Uri = "sms",
    }
}

options! {
    /// The `T:` field of a `WIFI:` network configuration code.
    WifiSecurity {
        /// WPA/WPA2 personal.
        Wpa = "WPA",
        /// WEP.
        Wep = "WEP",
        /// WPA3 personal (simultaneous authentication of equals).
        Sae = "SAE",
        /// An open network.
        None = "nopass",
    }
}

options! {
    /// The EPC069-12 v3.1 §2.2 "Version": 001 requires a BIC, 002 makes it optional for EEA IBANs.
    EpcVersion {
        /// Version 001.
        V001 = "001",
        /// Version 002.
        V002 = "002",
    }
}

impl EpcVersion {
    /// Whether a payment to `iban` must carry a BIC: always in 001, outside the EEA in 002.
    pub fn bic_required_for(self, iban: &crate::banking::Iban) -> bool {
        self == Self::V001 || !iban.is_eea()
    }
}

options! {
    /// EPC069-12 v3.1 §2.2 "Character set" codes 1–8.
    EpcCharset {
        /// UTF-8 (code 1).
        Utf8 = "utf-8",
        /// ISO-8859-1 (code 2).
        Iso88591 = "iso-8859-1",
        /// ISO-8859-2 (code 3).
        Iso88592 = "iso-8859-2",
        /// ISO-8859-4 (code 4).
        Iso88594 = "iso-8859-4",
        /// ISO-8859-5 (code 5).
        Iso88595 = "iso-8859-5",
        /// ISO-8859-7 (code 6).
        Iso88597 = "iso-8859-7",
        /// ISO-8859-10 (code 7).
        Iso885910 = "iso-8859-10",
        /// ISO-8859-15 (code 8).
        Iso885915 = "iso-8859-15",
    }
}

impl EpcCharset {
    /// The character-set code.
    pub const fn code(self) -> u8 {
        match self {
            Self::Utf8 => 1,
            Self::Iso88591 => 2,
            Self::Iso88592 => 3,
            Self::Iso88594 => 4,
            Self::Iso88595 => 5,
            Self::Iso88597 => 6,
            Self::Iso885910 => 7,
            Self::Iso885915 => 8,
        }
    }

    /// The charset with `code`.
    pub fn from_code(code: i64) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|charset| i64::from(charset.code()) == code)
    }

    /// The upper-case encoding name: `ISO-8859-2`.
    pub fn encoding_name(self) -> String {
        self.as_str().to_ascii_uppercase()
    }
}

options! {
    /// The by square specification version, in the low nibble of the first header byte.
    BySquareVersion {
        /// 1.0.0 (2013-02-22).
        V1_0_0 = "1.0.0",
        /// 1.1.0 (2015-06-24): adds the beneficiary name/street/city block.
        V1_1_0 = "1.1.0",
        /// 1.2.0 (2025-04-01): the beneficiary name becomes mandatory.
        V1_2_0 = "1.2.0",
    }
}

impl BySquareVersion {
    /// The header nibble.
    pub const fn number(self) -> u8 {
        match self {
            Self::V1_0_0 => 0,
            Self::V1_1_0 => 1,
            Self::V1_2_0 => 2,
        }
    }

    /// The version with header nibble `number`.
    pub const fn from_number(number: u8) -> Option<Self> {
        match number {
            0 => Some(Self::V1_0_0),
            1 => Some(Self::V1_1_0),
            2 => Some(Self::V1_2_0),
            _ => None,
        }
    }

    /// `1.2.0`.
    pub const fn semver(self) -> &'static str {
        self.as_str()
    }

    /// Whether the beneficiary name is mandatory.
    pub const fn requires_beneficiary_name(self) -> bool {
        matches!(self, Self::V1_2_0)
    }

    /// Whether the beneficiary block exists.
    pub const fn has_beneficiary_block(self) -> bool {
        !matches!(self, Self::V1_0_0)
    }
}

options! {
    /// How often a standing order runs.
    Periodicity {
        /// Daily.
        Daily = "d",
        /// Weekly.
        Weekly = "w",
        /// Every two weeks.
        Biweekly = "b",
        /// Monthly.
        Monthly = "m",
        /// Every two months.
        Bimonthly = "B",
        /// Quarterly.
        Quarterly = "q",
        /// Twice a year.
        Semiannually = "s",
        /// Yearly.
        Annually = "a",
    }
}

impl Periodicity {
    /// Weekly periods address the execution day as a weekday (1–7), not a day of the month.
    pub const fn uses_weekday(self) -> bool {
        matches!(self, Self::Weekly | Self::Biweekly)
    }
}

macro_rules! int_options {
    ($(#[$meta:meta])* $name:ident { $($(#[$variant_meta:meta])* $variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$variant_meta])* $variant),+
        }

        impl $name {
            /// The PHP twin's integer value.
            pub const fn value(self) -> u32 {
                match self { $(Self::$variant => $value),+ }
            }

            /// The case with `value`.
            pub const fn from_value(value: i64) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// Every case, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
        }
    };
}

int_options! {
    /// A PAY by square payment's type.
    PaymentType {
        /// A one-off payment order.
        PaymentOrder = 1,
        /// A standing order.
        StandingOrder = 2,
        /// A direct debit.
        DirectDebit = 4,
    }
}

int_options! {
    /// A direct debit's scheme.
    DirectDebitScheme {
        /// Other.
        Other = 0,
        /// SEPA.
        Sepa = 1,
    }
}

int_options! {
    /// A direct debit's type.
    DirectDebitType {
        /// One-off.
        OneOff = 0,
        /// Recurrent.
        Recurrent = 1,
    }
}

int_options! {
    /// Standing-order execution months, as the bit flags the month mask sums.
    Month {
        /// January.
        January = 1,
        /// February.
        February = 2,
        /// March.
        March = 4,
        /// April.
        April = 8,
        /// May.
        May = 16,
        /// June.
        June = 32,
        /// July.
        July = 64,
        /// August.
        August = 128,
        /// September.
        September = 256,
        /// October.
        October = 512,
        /// November.
        November = 1024,
        /// December.
        December = 2048,
    }
}

impl Month {
    /// The mask of `months`.
    pub fn mask(months: &[Self]) -> u32 {
        months.iter().fold(0, |mask, month| mask | month.value())
    }

    /// The months in `mask`, in calendar order.
    pub fn from_mask(mask: u32) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|month| mask & month.value() != 0)
            .collect()
    }
}

options! {
    /// The two one-time password types of the Key URI format.
    OtpType {
        /// Time-based (RFC 6238).
        Totp = "totp",
        /// Counter-based (RFC 4226).
        Hotp = "hotp",
    }
}
