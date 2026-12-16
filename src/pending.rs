//! A QR code under construction.

use std::sync::Arc;

use crypto_for_rust_laravel::hash::{Digest, HashAlgorithm};

use crate::color::Color;
use crate::config::QrConfig;
use crate::data::QrOptions;
use crate::encoder::{EncodeOptions, Encoder, EncodingInfo, QrMatrix};
use crate::enums::{DataUriEncoding, EciMode, ErrorCorrection, FinderStyle, ModuleStyle, Segmentation, Sensitivity};
use crate::error::{InvalidOption, QrError};
use crate::payloads::{LockedOption, Payload, PayloadRequirements, trans};
use crate::svg::{self, MAX_MARGIN, MAX_SIZE, Svg, SvgOptions};
use crate::{memo, payload_type};

/// Bump when the rendered output or the stored format changes.
const CACHE_FORMAT_VERSION: &str = "qr-svg-2";

/// An immutable, fluent QR code under construction: every setter returns a modified copy.
///
/// Precedence: explicit overrides (setters and [`PendingQr::with_options`], last write wins) ›
/// the payload's requirements › configuration. A payload's maximum version is a hard cap, and
/// options a payload locks (the EPC and PAY by square settings, the sensitivity of a 2FA seed)
/// fail when overridden with a different value.
#[derive(Clone)]
#[must_use]
pub struct PendingQr {
    payload: Arc<dyn Payload>,
    error_correction: Option<ErrorCorrection>,
    min_version: Option<u8>,
    max_version: Option<u8>,
    // Outer `None` = not set here (the config decides); `Some(None)` = automatic.
    #[allow(clippy::option_option)]
    mask: Option<Option<u8>>,
    boost: Option<bool>,
    eci: Option<EciMode>,
    segmentation: Option<Segmentation>,
    kanji: Option<bool>,
    // Outer `None` = not set here; `Some(None)` = no fixed size.
    #[allow(clippy::option_option)]
    size: Option<Option<u32>>,
    margin: Option<u32>,
    foreground: Option<Color>,
    background: Option<Color>,
    module_style: Option<ModuleStyle>,
    module_radius: Option<f64>,
    finder_style: Option<FinderStyle>,
    finder_color: Option<Color>,
    title: Option<String>,
    description: Option<String>,
    xml_declaration: Option<bool>,
    sensitivity: Option<Sensitivity>,
}

impl std::fmt::Debug for PendingQr {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingQr")
            .field("payload", &payload_type(&*self.payload))
            .finish_non_exhaustive()
    }
}

impl PendingQr {
    pub(crate) fn new(payload: Arc<dyn Payload>) -> Self {
        Self {
            payload,
            error_correction: None,
            min_version: None,
            max_version: None,
            mask: None,
            boost: None,
            eci: None,
            segmentation: None,
            kanji: None,
            size: None,
            margin: None,
            foreground: None,
            background: None,
            module_style: None,
            module_radius: None,
            finder_style: None,
            finder_color: None,
            title: None,
            description: None,
            xml_declaration: None,
            sensitivity: None,
        }
    }

    /// The payload.
    pub fn payload(&self) -> &dyn Payload {
        &*self.payload
    }

    /// The error-correction level.
    pub fn error_correction(mut self, level: ErrorCorrection) -> Self {
        self.error_correction = Some(level);
        self
    }

    /// The error-correction level by name: `L`/`M`/`Q`/`H` or `low`/`medium`/`quartile`/`high`,
    /// in any case.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::ErrorCorrection`] for any other name.
    pub fn error_correction_named(self, level: &str) -> Result<Self, QrError> {
        let level = ErrorCorrection::from_input(level).ok_or(InvalidOption::ErrorCorrection)?;
        Ok(self.error_correction(level))
    }

    /// One exact version.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::VersionRange`] outside 1–40.
    pub fn version(self, exact: u8) -> Result<Self, QrError> {
        self.versions(exact, exact)
    }

    /// The version window.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::VersionRange`] unless `1 <= min <= max <= 40`.
    pub fn versions(mut self, min: u8, max: u8) -> Result<Self, QrError> {
        if min < 1 || max > 40 || min > max {
            return Err(InvalidOption::VersionRange {
                min: i64::from(min),
                max: i64::from(max),
            }
            .into());
        }
        self.min_version = Some(min);
        self.max_version = Some(max);
        Ok(self)
    }

    /// Forces a mask (0–7), or `None` for the lowest-penalty mask.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Mask`] above 7.
    pub fn mask(mut self, mask: Option<u8>) -> Result<Self, QrError> {
        if let Some(mask) = mask.filter(|mask| *mask > 7) {
            return Err(InvalidOption::Mask(i64::from(mask)).into());
        }
        self.mask = Some(mask);
        Ok(self)
    }

    /// Whether the level is raised while the data still fits.
    pub fn boost_error_correction(mut self, boost: bool) -> Self {
        self.boost = Some(boost);
        self
    }

    /// When an ECI designator is emitted.
    pub fn eci(mut self, mode: EciMode) -> Self {
        self.eci = Some(mode);
        self
    }

    /// How the data is split into segments.
    pub fn segmentation(mut self, strategy: Segmentation) -> Self {
        self.segmentation = Some(strategy);
        self
    }

    /// Whether kanji mode may be used.
    pub fn kanji(mut self, enabled: bool) -> Self {
        self.kanji = Some(enabled);
        self
    }

    /// The rendered width/height in pixels, or `None` for a responsive symbol (viewBox only).
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Size`] outside 1–8192.
    pub fn size(mut self, pixels: Option<u32>) -> Result<Self, QrError> {
        if let Some(pixels) = pixels.filter(|pixels| !(1..=MAX_SIZE).contains(pixels)) {
            return Err(InvalidOption::Size(i64::from(pixels)).into());
        }
        self.size = Some(pixels);
        Ok(self)
    }

    /// The quiet zone, in modules.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Margin`] above 64.
    pub fn margin(mut self, modules: u32) -> Result<Self, QrError> {
        if modules > MAX_MARGIN {
            return Err(InvalidOption::Margin(i64::from(modules)).into());
        }
        self.margin = Some(modules);
        Ok(self)
    }

    /// The dark modules' colour.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Color`] for a colour outside the allow-list.
    pub fn foreground(mut self, color: &str) -> Result<Self, QrError> {
        self.foreground = Some(Color::parse(color, "foreground")?);
        Ok(self)
    }

    /// The background colour; `transparent` omits the background rectangle.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Color`] for a colour outside the allow-list.
    pub fn background(mut self, color: &str) -> Result<Self, QrError> {
        self.background = Some(Color::parse(color, "background")?);
        Ok(self)
    }

    /// How dark modules are drawn, with an optional corner/dot radius.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Radius`] unless `0 < radius <= 0.5`.
    pub fn module_style(mut self, style: ModuleStyle, radius: Option<f64>) -> Result<Self, QrError> {
        if let Some(radius) = radius.filter(|radius| !(*radius > 0.0 && *radius <= 0.5)) {
            return Err(InvalidOption::Radius(radius).into());
        }
        self.module_style = Some(style);
        self.module_radius = radius.or(self.module_radius);
        Ok(self)
    }

    /// How the finders are drawn, with an optional colour of their own.
    ///
    /// # Errors
    ///
    /// [`InvalidOption::Color`] for a colour outside the allow-list.
    pub fn finder_style(mut self, style: FinderStyle, color: Option<&str>) -> Result<Self, QrError> {
        self.finder_style = Some(style);
        if let Some(color) = color {
            self.finder_color = Some(Color::parse(color, "finderColor")?);
        }
        Ok(self)
    }

    /// The accessible title (the translated "QR code" when unset).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The accessible description (the payload's when unset; empty for none).
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Whether the markup starts with the XML declaration.
    pub fn xml_declaration(mut self, include: bool) -> Self {
        self.xml_declaration = Some(include);
        self
    }

    /// Overrides the payload's sensitivity (a payment code printed on a public invoice page, for
    /// example). 2FA seeds are locked at secret.
    pub fn sensitivity(mut self, sensitivity: Sensitivity) -> Self {
        self.sensitivity = Some(sensitivity);
        self
    }

    /// Applies every set field of `options`, as if each setter were called.
    ///
    /// # Errors
    ///
    /// As the setters.
    pub fn with_options(self, options: &QrOptions) -> Result<Self, QrError> {
        let mut pending = self;
        if let Some(size) = options.size {
            pending = pending.size(Some(size))?;
        }
        if let Some(margin) = options.margin {
            pending = pending.margin(margin)?;
        }
        if let Some(level) = options.error_correction {
            pending = pending.error_correction(level);
        }
        if options.min_version.is_some() || options.max_version.is_some() {
            let min = options.min_version.or(pending.min_version);
            let max = options.max_version.or(pending.max_version);
            // A bound left unset comes from the configuration, narrowed towards the one given so
            // a single valid bound never conflicts with the configured window.
            let config = QrConfig::current();
            let min_bound = min.unwrap_or_else(|| config.min_version.min(max.unwrap_or(40)));
            let max_bound = max.unwrap_or_else(|| config.max_version.max(min.unwrap_or(1)));
            pending = pending.versions(min_bound, max_bound)?;
        }
        if let Some(mask) = options.mask {
            pending = pending.mask(Some(mask))?;
        }
        if let Some(color) = &options.foreground {
            pending = pending.foreground(color)?;
        }
        if let Some(color) = &options.background {
            pending = pending.background(color)?;
        }
        if let Some(style) = options.module_style {
            pending = pending.module_style(style, None)?;
        }
        if let Some(style) = options.finder_style {
            pending = pending.finder_style(style, None)?;
        }
        if let Some(title) = &options.title {
            pending = pending.title(title.clone());
        }
        if let Some(description) = &options.description {
            pending = pending.description(description.clone());
        }
        if let Some(eci) = options.eci {
            pending = pending.eci(eci);
        }
        if let Some(sensitivity) = options.sensitivity {
            pending = pending.sensitivity(sensitivity);
        }
        Ok(pending)
    }

    /// The encoded symbol.
    ///
    /// # Errors
    ///
    /// [`QrError`] when the payload can't be written, an option is locked by the payload or out
    /// of range, the configuration is invalid, or the data doesn't fit.
    pub fn matrix(&self) -> Result<QrMatrix, QrError> {
        let data = self.payload.to_qr_bytes()?;
        let options = self.encode_options()?;
        let sensitivity = self.resolved_sensitivity()?;
        Ok(encode(&data, &options, sensitivity)?.as_ref().clone())
    }

    /// What the encoder chose (version, level, mask, segments, …).
    ///
    /// # Errors
    ///
    /// As [`PendingQr::matrix`].
    pub fn info(&self) -> Result<EncodingInfo, QrError> {
        Ok(self.matrix()?.info().clone())
    }

    /// Whether the code fits with its current settings, without building it.
    ///
    /// # Errors
    ///
    /// When the payload can't be written, an option is locked, the configuration is invalid, or
    /// the version window is empty (as [`PendingQr::matrix`]).
    pub fn fits(&self) -> Result<bool, QrError> {
        let data = self.payload.to_qr_bytes()?;
        Ok(Encoder.fits(&data, &self.encode_options()?))
    }

    /// Renders the SVG, through the in-process memo for public content; never touches the cache
    /// store (see [`PendingQr::svg`]).
    ///
    /// # Errors
    ///
    /// As [`PendingQr::matrix`].
    pub fn render(&self) -> Result<Svg, QrError> {
        let resolved = self.resolve()?;
        let matrix = encode(&resolved.data, &resolved.encode, resolved.sensitivity)?;
        resolved.render(&matrix)
    }

    /// Renders the SVG, through the configured cache store for public content when `QR_CACHE`
    /// is on (entries are plain JSON, keyed by every input and the resolved title and
    /// description, so a translated default never leaks across locales).
    ///
    /// # Errors
    ///
    /// As [`PendingQr::matrix`]. A cache store that fails is skipped, never an error.
    pub async fn svg(&self) -> Result<Svg, QrError> {
        let resolved = self.resolve()?;
        let config = QrConfig::current();
        // The cache store lives in the application, so outside one there is nothing to use.
        let in_app = laravel::context::Context::current().is_some();
        if !resolved.sensitivity.is_cacheable() || !config.cache_enabled || !in_app {
            let matrix = encode(&resolved.data, &resolved.encode, resolved.sensitivity)?;
            return resolved.render(&matrix);
        }
        let key = format!(
            "{}:{}",
            config.cache_prefix(),
            Digest::new(HashAlgorithm::Sha256).hex(resolved.fingerprint())
        );
        let manager = laravel::cache::manager();
        let store = match &config.cache_store {
            Some(name) => manager.store(name),
            None => manager.default_store(),
        };
        let cached: Option<String> = match &store {
            Ok(store) => store.get(&key).await.ok().flatten(),
            Err(_) => None,
        };
        let (data, options, sensitivity) = (resolved.data.clone(), resolved.encode, resolved.sensitivity);
        let reencode: crate::svg::Reencode = Arc::new(move || encode(&data, &options, sensitivity));
        if let Some(svg) = cached.and_then(|cached| Svg::from_cache_payload(&cached, reencode)) {
            return Ok(svg);
        }
        let matrix = encode(&resolved.data, &resolved.encode, resolved.sensitivity)?;
        let svg = resolved.render(&matrix)?;
        if let Ok(store) = &store {
            let ttl = laravel::time::SignedDuration::from_secs(i64::try_from(config.cache_ttl).unwrap_or(i64::MAX));
            // A cache that can't be written only costs the next render.
            let _ = store.put(&key, svg.to_cache_payload(), ttl).await;
        }
        Ok(svg)
    }

    /// The SVG as a `data:` URI.
    ///
    /// # Errors
    ///
    /// As [`PendingQr::render`].
    pub fn to_data_uri(&self, encoding: DataUriEncoding) -> Result<String, QrError> {
        Ok(self.render()?.to_data_uri(encoding))
    }

    /// The inline SVG markup.
    ///
    /// # Errors
    ///
    /// As [`PendingQr::render`].
    pub fn to_html(&self) -> Result<String, QrError> {
        Ok(self.render()?.to_html())
    }

    fn resolve(&self) -> Result<Resolved, QrError> {
        let encode = self.encode_options()?;
        let sensitivity = self.resolved_sensitivity()?;
        let data = self.payload.to_qr_bytes()?;
        let svg = self.svg_options()?;
        let title = self.title.clone().unwrap_or_else(|| trans("title", &[]));
        let description = self.description.clone().or_else(|| self.payload.description());
        Ok(Resolved {
            data,
            encode,
            svg,
            title,
            description,
            sensitivity,
        })
    }

    fn encode_options(&self) -> Result<EncodeOptions, QrError> {
        let config = QrConfig::current();
        config.check()?;
        let requirements = self.payload.requirements();
        self.assert_locked(
            &requirements,
            LockedOption::ErrorCorrection,
            self.error_correction,
            requirements.error_correction,
        )?;
        self.assert_locked(&requirements, LockedOption::Eci, self.eci, requirements.eci)?;
        self.assert_locked(
            &requirements,
            LockedOption::Segmentation,
            self.segmentation,
            requirements.segmentation,
        )?;
        self.assert_locked(
            &requirements,
            LockedOption::BoostErrorCorrection,
            self.boost,
            requirements.boost_error_correction,
        )?;
        let max_version = self.max_version.unwrap_or(config.max_version);
        let options = EncodeOptions {
            error_correction: self
                .error_correction
                .or(requirements.error_correction)
                .unwrap_or_else(|| config.error_correction()),
            min_version: self.min_version.unwrap_or(config.min_version),
            max_version: requirements.max_version.map_or(max_version, |cap| max_version.min(cap)),
            mask: self.mask.unwrap_or(config.mask),
            boost_error_correction: self
                .boost
                .or(requirements.boost_error_correction)
                .unwrap_or(config.boost_error_correction),
            eci: self.eci.or(requirements.eci).unwrap_or(config.eci),
            segmentation: self
                .segmentation
                .or(requirements.segmentation)
                .unwrap_or(Segmentation::Optimal),
            kanji: self.kanji.unwrap_or(config.kanji),
        };
        // PHP's `EncodeOptions` constructor throws here, so `fits()` fails as `matrix()` does.
        options.validate()?;
        Ok(options)
    }

    fn svg_options(&self) -> Result<SvgOptions, QrError> {
        let config = QrConfig::current();
        config.check()?;
        let color = |value: Option<&str>, fallback: &str| QrConfig::color(value, fallback);
        Ok(SvgOptions {
            size: self.size.unwrap_or(config.svg_size),
            margin: self.margin.unwrap_or(config.svg_margin),
            foreground: self
                .foreground
                .clone()
                .or_else(|| color(Some(&config.svg_foreground), "#000000"))
                .unwrap_or_else(Color::black),
            background: self
                .background
                .clone()
                .or_else(|| color(Some(&config.svg_background), "#ffffff"))
                .unwrap_or_else(Color::white),
            module_style: self.module_style.unwrap_or(config.svg_module_style),
            module_radius: self.module_radius.unwrap_or(config.svg_module_radius),
            finder_style: self.finder_style.unwrap_or(config.svg_finder_style),
            finder_color: self
                .finder_color
                .clone()
                .or_else(|| color(config.svg_finder_color.as_deref(), "")),
            xml_declaration: self.xml_declaration.unwrap_or(config.svg_xml_declaration),
        })
    }

    fn resolved_sensitivity(&self) -> Result<Sensitivity, QrError> {
        let default = self.payload.sensitivity();
        let requirements = self.payload.requirements();
        self.assert_locked(
            &requirements,
            LockedOption::Sensitivity,
            self.sensitivity,
            Some(default),
        )?;
        Ok(self.sensitivity.unwrap_or(default))
    }

    fn assert_locked<T: PartialEq + Copy>(
        &self,
        requirements: &PayloadRequirements,
        option: LockedOption,
        value: Option<T>,
        required: Option<T>,
    ) -> Result<(), QrError> {
        if value.is_some() && requirements.locks(option) && value != required {
            return Err(InvalidOption::LockedByPayload {
                option: option.as_str(),
                payload_type: payload_type(&*self.payload),
            }
            .into());
        }
        Ok(())
    }
}

/// Everything a render needs, resolved once.
struct Resolved {
    data: Vec<u8>,
    encode: EncodeOptions,
    svg: SvgOptions,
    title: String,
    description: Option<String>,
    sensitivity: Sensitivity,
}

impl Resolved {
    /// Every input of the render, each part length-prefixed so no two renders share a key.
    fn fingerprint(&self) -> Vec<u8> {
        let encode = format!("{:?}", self.encode);
        let svg = format!("{:?}", self.svg);
        let description = self
            .description
            .as_deref()
            .map_or_else(|| "-".to_owned(), |text| format!("+{text}"));
        let parts: [&[u8]; 6] = [
            CACHE_FORMAT_VERSION.as_bytes(),
            &self.data,
            encode.as_bytes(),
            svg.as_bytes(),
            self.title.as_bytes(),
            description.as_bytes(),
        ];
        let mut fingerprint = Vec::new();
        for part in parts {
            fingerprint.extend_from_slice(&(part.len() as u64).to_be_bytes());
            fingerprint.extend_from_slice(part);
        }
        fingerprint
    }

    fn render(&self, matrix: &QrMatrix) -> Result<Svg, QrError> {
        svg::render(
            matrix,
            &self.svg,
            Some(&self.title),
            self.description.as_deref(),
            self.sensitivity,
        )
    }
}

/// Encodes, through the memo only for public content.
fn encode(data: &[u8], options: &EncodeOptions, sensitivity: Sensitivity) -> Result<Arc<QrMatrix>, QrError> {
    if !sensitivity.is_cacheable() {
        return Encoder.encode(data, options).map(Arc::new);
    }
    let mut keyed = data.to_vec();
    keyed.push(0);
    keyed.extend_from_slice(format!("{options:?}").as_bytes());
    let key = Digest::new(HashAlgorithm::Sha256).hex(&keyed);
    memo::remember(&key, QrConfig::current().memo_entries, || Encoder.encode(data, options))
}
