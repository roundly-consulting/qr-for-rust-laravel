//! The entry point: builds [`PendingQr`] codes for every payload type.

use std::sync::Arc;

use crate::config::QrConfig;
use crate::data::QrOptions;
use crate::encoder::{EncodingInfo, QrMatrix};
use crate::enums::{ErrorCorrection, Segmentation, WifiSecurity};
use crate::error::QrError;
use crate::payloads::{Email, Geo, Otpauth, Payload, Phone, Sms, Text, Url, VCard, Wifi};
use crate::payments::{EpcPayment, PayBySquare};
use crate::pending::PendingQr;
use crate::svg::Svg;

/// Builds QR codes. Stateless; every call reads the running application's `qr` settings (the
/// defaults outside one), so it works in a handler, a job, a command or a plain test.
///
/// ```
/// use qr_for_rust_laravel::qr;
///
/// let svg = qr().url("https://example.com")?.size(Some(200))?.render()?;
/// assert!(svg.to_markup().starts_with("<svg"));
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QrManager;

impl QrManager {
    /// A code for any payload. Payment payloads get the configured EPC / PAY by square defaults
    /// for every setting they leave unset.
    pub fn make<P: Payload + 'static>(&self, mut payload: P) -> PendingQr {
        payload.apply_config(&QrConfig::current());
        PendingQr::new(Arc::new(payload))
    }

    /// Free text (any bytes).
    pub fn text(&self, text: impl Into<Vec<u8>>) -> PendingQr {
        self.make(Text::new(text))
    }

    /// An `http`/`https` link.
    ///
    /// # Errors
    ///
    /// As [`Url::new`].
    pub fn url(&self, url: impl Into<String>) -> Result<PendingQr, QrError> {
        Ok(self.make(Url::new(url)?))
    }

    /// A link with one of `schemes`.
    ///
    /// # Errors
    ///
    /// As [`Url::with_schemes`].
    pub fn url_with_schemes(&self, url: impl Into<String>, schemes: &[&str]) -> Result<PendingQr, QrError> {
        Ok(self.make(Url::with_schemes(url, schemes)?))
    }

    /// A `mailto:` link (build an [`Email`] for a subject and body).
    ///
    /// # Errors
    ///
    /// As [`Email::new`].
    pub fn email(&self, to: impl Into<String>) -> Result<PendingQr, QrError> {
        Ok(self.make(Email::new(to)?))
    }

    /// A `tel:` link.
    ///
    /// # Errors
    ///
    /// As [`Phone::new`].
    pub fn phone(&self, number: &str) -> Result<PendingQr, QrError> {
        Ok(self.make(Phone::new(number)?))
    }

    /// A text message (build an [`Sms`] for the `sms:` form).
    ///
    /// # Errors
    ///
    /// As [`Sms::new`].
    pub fn sms(&self, number: &str, message: Option<&str>) -> Result<PendingQr, QrError> {
        let sms = Sms::new(number)?;
        Ok(self.make(match message {
            Some(message) => sms.message(message),
            None => sms,
        }))
    }

    /// A Wi-Fi network (always a secret).
    ///
    /// # Errors
    ///
    /// As [`Wifi::new`].
    pub fn wifi(&self, ssid: &str, password: Option<&str>, security: WifiSecurity) -> Result<PendingQr, QrError> {
        Ok(self.make(Wifi::new(ssid, password, security)?))
    }

    /// A contact.
    pub fn vcard(&self, card: VCard) -> PendingQr {
        self.make(card)
    }

    /// A place.
    ///
    /// # Errors
    ///
    /// As [`Geo::new`].
    pub fn geo(&self, latitude: f64, longitude: f64) -> Result<PendingQr, QrError> {
        Ok(self.make(Geo::new(latitude, longitude)?))
    }

    /// A 2FA enrolment code from an `otpauth://` URI, kept byte for byte (build an
    /// [`Otpauth::totp`] to make one from a secret).
    ///
    /// # Errors
    ///
    /// As [`Otpauth::from_uri`].
    pub fn otpauth(&self, uri: impl Into<String>) -> Result<PendingQr, QrError> {
        Ok(self.make(Otpauth::from_uri(uri)?))
    }

    /// A SEPA credit transfer (EPC).
    pub fn epc(&self, payment: EpcPayment) -> PendingQr {
        self.make(payment)
    }

    /// A PAY by square document.
    pub fn pay_by_square(&self, document: PayBySquare) -> PendingQr {
        self.make(document)
    }

    /// Renders `text` with `options` (no cache store; see [`PendingQr::svg`]).
    ///
    /// # Errors
    ///
    /// As [`PendingQr::with_options`] and [`PendingQr::render`].
    pub fn svg(&self, text: impl Into<Vec<u8>>, options: Option<&QrOptions>) -> Result<Svg, QrError> {
        self.with_options(text, options)?.render()
    }

    /// Encodes `text` with `options`.
    ///
    /// # Errors
    ///
    /// As [`PendingQr::with_options`] and [`PendingQr::matrix`].
    pub fn matrix(&self, text: impl Into<Vec<u8>>, options: Option<&QrOptions>) -> Result<QrMatrix, QrError> {
        self.with_options(text, options)?.matrix()
    }

    /// What the encoder chooses for `text` with `options`.
    ///
    /// # Errors
    ///
    /// As [`PendingQr::with_options`] and [`PendingQr::matrix`].
    pub fn info(&self, text: impl Into<Vec<u8>>, options: Option<&QrOptions>) -> Result<EncodingInfo, QrError> {
        self.with_options(text, options)?.info()
    }

    /// Whether `text` fits a code of at most `max_version` (from version 1, so a configured
    /// minimum above it can't turn a fit into an invalid range) at `level`.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidOption`] for a version outside 1–40, or an invalid configuration.
    pub fn fits(
        &self,
        text: impl Into<Vec<u8>>,
        level: Option<ErrorCorrection>,
        max_version: Option<u8>,
        segmentation: Option<Segmentation>,
    ) -> Result<bool, QrError> {
        let mut pending = self.text(text);
        if let Some(level) = level {
            pending = pending.error_correction(level);
        }
        if let Some(strategy) = segmentation {
            pending = pending.segmentation(strategy);
        }
        if let Some(max_version) = max_version {
            pending = pending.versions(1, max_version)?;
        }
        pending.fits()
    }

    fn with_options(self, text: impl Into<Vec<u8>>, options: Option<&QrOptions>) -> Result<PendingQr, QrError> {
        let pending = self.text(text);
        match options {
            Some(options) => pending.with_options(options),
            None => Ok(pending),
        }
    }
}
