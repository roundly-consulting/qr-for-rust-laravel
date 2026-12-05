//! The `qr` settings: the PHP twin's `config/qr.php`, with its environment variables.

use laravel::config::Section;
use laravel::context::Context;

use crate::color::Color;
use crate::enums::{BySquareVersion, EciMode, EpcCharset, EpcVersion, ErrorCorrection, FinderStyle, ModuleStyle};
use crate::error::QrError;

/// The `qr` settings, read from the same environment variables as the PHP twin.
///
/// Settings without an environment variable (none in PHP either) are changed with
/// `config.section_mut::<QrConfig>()` in `with_config`. The provider checks every value when the
/// application boots and names the setting that is out of shape.
#[derive(Clone, Debug, Section)]
// One flat section, one field per PHP key: the switches are independent settings.
#[allow(clippy::struct_excessive_bools)]
pub struct QrConfig {
    /// The default error-correction level, `L`/`M`/`Q`/`H` or `low`/`medium`/`quartile`/`high`
    /// (`QR_ERROR_CORRECTION`).
    #[env("QR_ERROR_CORRECTION", default = "M")]
    pub error_correction: String,

    /// Raise the level while the data still fits the chosen version
    /// (`QR_BOOST_ERROR_CORRECTION`).
    #[env("QR_BOOST_ERROR_CORRECTION", default = true)]
    pub boost_error_correction: bool,

    /// The smallest version tried (`qr.versions.min`, 1–40).
    #[section(default = 1)]
    pub min_version: u8,

    /// The largest version tried (`qr.versions.max`, 1–40, at least the minimum).
    #[section(default = 40)]
    pub max_version: u8,

    /// A forced mask (`qr.mask`, 0–7); `None` picks the lowest ISO penalty.
    pub mask: Option<u8>,

    /// When to emit an ECI 26 (UTF-8) designator (`QR_ECI`: `auto`, `always`, `never`).
    #[env("QR_ECI", default = EciMode::Auto)]
    pub eci: EciMode,

    /// Whether kanji mode may be used (`qr.kanji`).
    pub kanji: bool,

    /// The SVG width and height in pixels (`qr.svg.size`, 1–8192); `None` is responsive.
    #[section(default = 256)]
    pub svg_size: Option<u32>,

    /// The quiet zone in modules (`qr.svg.margin`, 0–64).
    #[section(default = 4)]
    pub svg_margin: u32,

    /// The dark modules' colour (`qr.svg.foreground`).
    #[section(default = "#000000")]
    pub svg_foreground: String,

    /// The background colour (`qr.svg.background`; `transparent` draws none).
    #[section(default = "#ffffff")]
    pub svg_background: String,

    /// How dark modules are drawn (`qr.svg.module_style`).
    #[section(default = ModuleStyle::Square)]
    pub svg_module_style: ModuleStyle,

    /// The rounded/dot radius in modules (`qr.svg.module_radius`, `0 < r <= 0.5`).
    #[section(default = 0.5)]
    pub svg_module_radius: f64,

    /// How the finders are drawn (`qr.svg.finder_style`).
    #[section(default = FinderStyle::Square)]
    pub svg_finder_style: FinderStyle,

    /// The finders' colour (`qr.svg.finder_color`); `None` uses the foreground.
    pub svg_finder_color: Option<String>,

    /// Whether rendered SVGs start with the XML declaration (`qr.svg.xml_declaration`).
    pub svg_xml_declaration: bool,

    /// `Cache-Control` max-age of public/personal responses, in seconds
    /// (`qr.response.max_age`, 0–31536000).
    #[section(default = 86_400)]
    pub response_max_age: u32,

    /// Whether public responses are `immutable` (`qr.response.immutable`).
    pub response_immutable: bool,

    /// How many public matrices the in-process memo keeps (`qr.memo.entries`, 0–100000; 0 off).
    #[section(default = 64)]
    pub memo_entries: usize,

    /// Whether rendered public SVGs are kept in the cache store (`QR_CACHE`).
    #[env("QR_CACHE", default = false)]
    pub cache_enabled: bool,

    /// The cache store; `None` is the default store (`QR_CACHE_STORE`).
    #[env("QR_CACHE_STORE")]
    pub cache_store: Option<String>,

    /// How long a cached SVG lives, in seconds (`qr.cache.ttl`, 1–31536000).
    #[section(default = 86_400)]
    pub cache_ttl: u64,

    /// The cache key prefix (`qr.cache.prefix`; blank is `qr`).
    #[section(default = "qr")]
    pub cache_prefix: String,

    /// The EPC version (`QR_EPC_VERSION`: `001` or `002`).
    #[env("QR_EPC_VERSION", default = EpcVersion::V002)]
    pub epc_version: EpcVersion,

    /// The EPC character set (`qr.payments.epc.charset`).
    #[section(default = EpcCharset::Utf8)]
    pub epc_charset: EpcCharset,

    /// Whether EPC text must stay inside the SEPA Latin subset (`qr.payments.epc.strict_charset`).
    pub epc_strict_charset: bool,

    /// The PAY by square version (`QR_BYSQUARE_VERSION`: `1.0.0`, `1.1.0`, `1.2.0`).
    #[env("QR_BYSQUARE_VERSION", default = BySquareVersion::V1_2_0)]
    pub bysquare_version: BySquareVersion,

    /// Whether PAY by square text is transliterated to ASCII (`QR_BYSQUARE_DEBURR`).
    #[env("QR_BYSQUARE_DEBURR", default = true)]
    pub bysquare_deburr: bool,

    /// The name of the `MiniJinja` template function that renders a code (`qr.blade.component`,
    /// the PHP twin's `<x-qr-code>` alias): `qr_code` by default; `None` or blank registers none.
    #[section(default = "qr_code")]
    pub template_function: Option<String>,
}

impl QrConfig {
    /// The running application's settings; the defaults outside one.
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// The template function name to register, `None` when it is unset or blank.
    pub fn template_function(&self) -> Option<&str> {
        self.template_function
            .as_deref()
            .filter(|name| !crate::php::trim(name).is_empty())
    }

    /// The default level (Medium when the setting doesn't parse; the boot check reports it).
    pub fn error_correction(&self) -> ErrorCorrection {
        ErrorCorrection::from_input(&self.error_correction).unwrap_or(ErrorCorrection::Medium)
    }

    /// The cache key prefix (`qr` when blank).
    pub fn cache_prefix(&self) -> &str {
        if crate::php::trim(&self.cache_prefix).is_empty() {
            "qr"
        } else {
            &self.cache_prefix
        }
    }

    /// Checks every setting, naming the first one out of shape (the PHP twin's `ConfigGuard`).
    pub fn check(&self) -> Result<(), QrError> {
        if !crate::php::trim(&self.error_correction).is_empty()
            && ErrorCorrection::from_input(&self.error_correction).is_none()
        {
            return Err(QrError::config("qr.error_correction", "expected one of L, M, Q, H"));
        }
        if !(1..=40).contains(&self.min_version) {
            return Err(QrError::config(
                "qr.versions.min",
                "expected an integer between 1 and 40",
            ));
        }
        if !(1..=40).contains(&self.max_version) {
            return Err(QrError::config(
                "qr.versions.max",
                "expected an integer between 1 and 40",
            ));
        }
        if self.min_version > self.max_version {
            return Err(QrError::config("qr.versions.min", "must not exceed qr.versions.max"));
        }
        if self.mask.is_some_and(|mask| mask > 7) {
            return Err(QrError::config(
                "qr.mask",
                "expected null or an integer between 0 and 7",
            ));
        }
        if self.svg_size.is_some_and(|size| !(1..=8192).contains(&size)) {
            return Err(QrError::config(
                "qr.svg.size",
                "expected null or an integer between 1 and 8192",
            ));
        }
        if self.svg_margin > 64 {
            return Err(QrError::config("qr.svg.margin", "expected an integer between 0 and 64"));
        }
        for (key, value) in [
            ("qr.svg.foreground", Some(&self.svg_foreground)),
            ("qr.svg.background", Some(&self.svg_background)),
            ("qr.svg.finder_color", self.svg_finder_color.as_ref()),
        ] {
            if let Some(value) = value
                && !crate::php::trim(value).is_empty()
                && !Color::is_valid(value)
            {
                return Err(QrError::config(
                    key,
                    "expected an allow-listed colour (hex, rgb()/rgba(), a CSS named colour, transparent or currentColor)",
                ));
            }
        }
        if !(self.svg_module_radius > 0.0 && self.svg_module_radius <= 0.5) {
            return Err(QrError::config(
                "qr.svg.module_radius",
                "expected a number with 0 < radius <= 0.5",
            ));
        }
        if self.response_max_age > 31_536_000 {
            return Err(QrError::config(
                "qr.response.max_age",
                "expected an integer between 0 and 31536000",
            ));
        }
        if self.memo_entries > 100_000 {
            return Err(QrError::config(
                "qr.memo.entries",
                "expected an integer between 0 and 100000",
            ));
        }
        if !(1..=31_536_000).contains(&self.cache_ttl) {
            return Err(QrError::config(
                "qr.cache.ttl",
                "expected an integer between 1 and 31536000",
            ));
        }
        if let Some(name) = self.template_function()
            && !is_function_name(name)
        {
            return Err(QrError::config(
                "qr.blade.component",
                "expected null or a template function name such as \"qr_code\"",
            ));
        }
        Ok(())
    }

    /// The resolved colour of a setting (its default when blank or invalid).
    pub(crate) fn color(value: Option<&str>, default: &str) -> Option<Color> {
        let value = value.filter(|value| !crate::php::trim(value).is_empty())?;
        Color::parse(value, "color")
            .ok()
            .or_else(|| Color::parse(default, "color").ok())
    }
}

/// A `MiniJinja` identifier: a letter or `_`, then letters, digits or `_`.
fn is_function_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
