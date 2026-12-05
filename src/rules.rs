//! Validation rules (`qr::qr.validation.*` messages).
//!
//! As Laravel does for rules that aren't implicit, a missing field or a blank string is left to
//! `required`; a present `null` or a non-text value fails.
//!
//! ```ignore
//! #[laravel::input]
//! #[validate(anyone)]
//! pub struct StorePayee {
//!     #[validate(required, qr_for_rust_laravel::rules::Iban::eea_only())]
//!     iban: String,
//!     #[validate(qr_for_rust_laravel::rules::Bic)]
//!     bic: Option<String>,
//! }
//! ```

use laravel::validation::{Field, InputValue, RuleError, ValidationRule};

use crate::enums::{ErrorCorrection, Segmentation};
use crate::payloads::trans;
use crate::{banking, php};

/// The value to check: `Ok(None)` when the rule doesn't apply, `Err(())` for a non-text value.
fn text<'a>(field: &'a Field<'_>) -> Result<Option<std::borrow::Cow<'a, str>>, ()> {
    match field.value {
        None => Ok(None),
        Some(InputValue::String(value)) if php::trim(value).is_empty() => Ok(None),
        Some(InputValue::String(value)) => Ok(Some(value.as_str().into())),
        Some(InputValue::Number(number)) => Ok(Some(number.as_str().to_owned().into())),
        Some(_) => Err(()),
    }
}

fn reject(field: &Field<'_>, key: &str) -> RuleError {
    field.reject(trans(&format!("validation.{key}"), &[]))
}

/// A valid IBAN (ISO 13616, the bundled IBAN registry), optionally from the EEA only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Iban {
    eea_only: bool,
}

impl Iban {
    /// Any registered country.
    pub const fn new() -> Self {
        Self { eea_only: false }
    }

    /// Only countries of the European Economic Area (the SEPA reach of EPC codes).
    pub const fn eea_only() -> Self {
        Self { eea_only: true }
    }
}

impl ValidationRule for Iban {
    // The trait's `validate` is async; these checks are pure.
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let value = match text(field) {
            Ok(None) => return Ok(()),
            Ok(Some(value)) => value,
            Err(()) => return Err(reject(field, "iban")),
        };
        let Ok(iban) = banking::Iban::parse(&value) else {
            return Err(reject(field, "iban"));
        };
        if self.eea_only && !iban.is_eea() {
            return Err(reject(field, "iban_eea"));
        }
        Ok(())
    }
}

/// A valid BIC (ISO 9362).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bic;

impl ValidationRule for Bic {
    // The trait's `validate` is async; these checks are pure.
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match text(field) {
            Ok(None) => Ok(()),
            Ok(Some(value)) if banking::Bic::is_valid(&value) => Ok(()),
            _ => Err(reject(field, "bic")),
        }
    }
}

/// A valid ISO 11649 creditor reference (`RF…`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreditorReference;

impl ValidationRule for CreditorReference {
    // The trait's `validate` is async; these checks are pure.
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match text(field) {
            Ok(None) => Ok(()),
            Ok(Some(value)) if banking::CreditorReference::is_valid(&value) => Ok(()),
            _ => Err(reject(field, "creditor_reference")),
        }
    }
}

/// Text that fits a QR code of at most `max_version` at the given level: the validation face of
/// [`QrManager::fits`](crate::QrManager::fits). Unset settings take the configured defaults, so
/// the rule never passes input the encoder then refuses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FitsInQrCode {
    error_correction: Option<ErrorCorrection>,
    max_version: Option<u8>,
    segmentation: Option<Segmentation>,
}

impl FitsInQrCode {
    /// With the configured settings.
    pub const fn new() -> Self {
        Self {
            error_correction: None,
            max_version: None,
            segmentation: None,
        }
    }

    /// At an error-correction level.
    #[must_use]
    pub const fn error_correction(mut self, level: ErrorCorrection) -> Self {
        self.error_correction = Some(level);
        self
    }

    /// Up to a version (1–40).
    #[must_use]
    pub const fn max_version(mut self, version: u8) -> Self {
        self.max_version = Some(version);
        self
    }

    /// With a segmentation strategy (optimal by default).
    #[must_use]
    pub const fn segmentation(mut self, strategy: Segmentation) -> Self {
        self.segmentation = Some(strategy);
        self
    }
}

impl ValidationRule for FitsInQrCode {
    // The trait's `validate` is async; these checks are pure.
    #[allow(clippy::unused_async_trait_impl)]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let value = match text(field) {
            Ok(None) => return Ok(()),
            Ok(Some(value)) => value,
            Err(()) => return Err(reject(field, "fits_in_qr_code")),
        };
        let fits = crate::qr().fits(
            value.as_ref(),
            self.error_correction,
            self.max_version,
            Some(self.segmentation.unwrap_or(Segmentation::Optimal)),
        );
        if fits.unwrap_or(false) {
            Ok(())
        } else {
            Err(reject(field, "fits_in_qr_code"))
        }
    }
}
