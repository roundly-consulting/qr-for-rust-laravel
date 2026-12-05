//! QR codes for Laravel Rust: a byte-exact ISO/IEC 18004 encoder, accessible SVG rendering,
//! typed payloads (links, Wi-Fi, contacts, 2FA enrolment) and payment QR (EPC/SEPA, PAY by
//! square). Every symbol, SVG and payment payload matches the PHP twin, `qr-for-laravel`, byte
//! for byte.
//!
//! ```
//! use qr_for_rust_laravel::{ErrorCorrection, qr};
//!
//! let pending = qr().url("https://example.com/tickets/42")?.error_correction(ErrorCorrection::High);
//! let info = pending.info()?;
//! assert_eq!(info.error_correction, ErrorCorrection::High);
//! let html = pending.to_html()?;
//! assert!(html.contains("QR code linking to example.com"));
//! # Ok::<(), qr_for_rust_laravel::QrError>(())
//! ```
//!
//! Register [`QrServiceProvider`] to check the `qr` settings at boot and get the `qr:make`
//! command; everything else works without an application too.

pub mod banking;
mod charsets;
mod color;
mod commands;
mod config;
pub mod data;
pub mod encoder;
mod enums;
mod error;
mod lzma;
mod manager;
mod memo;
pub mod payloads;
pub mod payments;
mod pending;
mod php;
mod provider;
pub mod rules;
pub mod svg;
mod template;
pub mod testing;

use laravel::embed::Embedded;
use package_toolkit_for_rust_laravel::translation;

pub use color::Color;
pub use config::QrConfig;
pub use data::QrOptions;
pub use encoder::{EncodeOptions, Encoder, EncodingInfo, MAX_INPUT_BYTES, QrMatrix, Segment, SegmentInfo};
pub use enums::*;
pub use error::*;
pub use manager::QrManager;
pub use payloads::{Payload, PayloadRequirements};
pub use pending::PendingQr;
pub use provider::QrServiceProvider;
pub use svg::{Svg, SvgOptions};

/// The derive and trait behind the enums' `label()` and `to_options()`: import it to call them
/// without adding `enums-for-rust-laravel`.
pub use enums_for_rust_laravel::Helpers;

/// The translation namespace: `qr::qr.title`.
pub const NAMESPACE: &str = "qr";

static LANG: Embedded = laravel::embed!("resources/lang");

/// The QR manager: `qr().text("Hello").render()?`.
pub fn qr() -> QrManager {
    QrManager
}

/// Registers the `qr` translations once, for code that runs without the provider.
pub(crate) fn register_translations() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !translation::is_registered(NAMESPACE) {
            translation::register(NAMESPACE, &LANG);
        }
    });
}

/// A payload's name in errors.
pub(crate) fn payload_type(payload: &dyn Payload) -> &'static str {
    payload.type_name()
}
