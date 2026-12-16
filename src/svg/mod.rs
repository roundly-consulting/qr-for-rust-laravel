//! SVG rendering: one optimised document per symbol, byte-identical to the PHP twin's
//! `SvgRenderer` and `Svg` (pinned by the `svg` contract golden).

mod paths;
mod response;

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use crypto_for_rust_laravel::codec::base64;
use crypto_for_rust_laravel::hash::{Digest, HashAlgorithm};
use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::encoder::QrMatrix;
use crate::enums::{DataUriEncoding, FinderStyle, ModuleStyle, Sensitivity};
use crate::error::{InvalidOption, QrError};
use crate::php;

/// The XML declaration a standalone `.svg` file starts with.
pub const XML_DECLARATION: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
/// The response `Content-Type`.
pub const CONTENT_TYPE: &str = "image/svg+xml; charset=utf-8";
/// The response `Content-Security-Policy`.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'";
/// The largest size in pixels.
pub const MAX_SIZE: u32 = 8192;
/// The largest quiet zone in modules.
pub const MAX_MARGIN: u32 = 64;

/// Fully resolved rendering options.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgOptions {
    /// Width and height in pixels; `None` renders a responsive symbol.
    pub size: Option<u32>,
    /// The quiet zone, in modules.
    pub margin: u32,
    /// The dark modules' colour.
    pub foreground: Color,
    /// The background (`none` draws no rectangle).
    pub background: Color,
    /// How dark modules are drawn.
    pub module_style: ModuleStyle,
    /// The corner or dot radius, in modules (`0 < r <= 0.5`).
    pub module_radius: f64,
    /// How the finders are drawn.
    pub finder_style: FinderStyle,
    /// The finders' colour; `None` uses the foreground.
    pub finder_color: Option<Color>,
    /// Whether the document starts with the XML declaration.
    pub xml_declaration: bool,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            size: Some(256),
            margin: 4,
            foreground: Color::black(),
            background: Color::white(),
            module_style: ModuleStyle::Square,
            module_radius: 0.5,
            finder_style: FinderStyle::Square,
            finder_color: None,
            xml_declaration: false,
        }
    }
}

impl SvgOptions {
    /// Checks the size, margin and radius.
    pub fn validate(&self) -> Result<(), QrError> {
        if let Some(size) = self.size
            && !(1..=MAX_SIZE).contains(&size)
        {
            return Err(InvalidOption::Size(i64::from(size)).into());
        }
        if self.margin > MAX_MARGIN {
            return Err(InvalidOption::Margin(i64::from(self.margin)).into());
        }
        if !(self.module_radius > 0.0 && self.module_radius <= 0.5) {
            return Err(InvalidOption::Radius(self.module_radius).into());
        }
        Ok(())
    }
}

/// Renders a matrix as SVG.
///
/// Fails when the options are out of range.
pub fn render(
    matrix: &QrMatrix,
    options: &SvgOptions,
    title: Option<&str>,
    description: Option<&str>,
    sensitivity: Sensitivity,
) -> Result<Svg, QrError> {
    options.validate()?;
    let size = matrix.size();
    let view_box = size + 2 * options.margin as usize;
    let title = title.unwrap_or("QR code");
    let mut attributes = vec![
        ("xmlns".to_owned(), "http://www.w3.org/2000/svg".to_owned()),
        ("viewBox".to_owned(), format!("0 0 {view_box} {view_box}")),
    ];
    if let Some(pixels) = options.size {
        attributes.push(("width".to_owned(), pixels.to_string()));
        attributes.push(("height".to_owned(), pixels.to_string()));
    }
    attributes.push(("role".to_owned(), "img".to_owned()));
    attributes.push(("aria-label".to_owned(), escape(title)));
    if options.module_style == ModuleStyle::Square {
        attributes.push(("shape-rendering".to_owned(), "crispEdges".to_owned()));
    }
    let mut content = format!("<title>{}</title>", escape(title));
    if let Some(description) = description.filter(|description| !description.is_empty()) {
        let _ = write!(content, "<desc>{}</desc>", escape(description));
    }
    if !options.background.is_transparent() {
        let _ = write!(
            content,
            r#"<rect width="{view_box}" height="{view_box}" fill="{}"/>"#,
            options.background.to_svg()
        );
    }
    content.push_str(&render_paths(matrix, options));
    Ok(Svg {
        attributes,
        content,
        matrix: MatrixSource::Ready(Arc::new(matrix.clone())),
        sensitivity,
        width: options.size,
        view_box,
        xml_declaration: options.xml_declaration,
    })
}

fn render_paths(matrix: &QrMatrix, options: &SvgOptions) -> String {
    let size = matrix.size();
    let modules = matrix.modules();
    let offset = i64::from(options.margin);
    let finder_color = options.finder_color.as_ref().unwrap_or(&options.foreground);
    let separate_color = *finder_color != options.foreground;
    // Finders are drawn on their own whenever their shape could differ from the traced modules,
    // so a square finder style is always square and a colour never changes geometry.
    let separate_finders =
        separate_color || options.finder_style != FinderStyle::Square || options.module_style != ModuleStyle::Square;
    let exclude = move |x: usize, y: usize| separate_finders && paths::is_finder(x, y, size);
    let drawn = match options.module_style {
        ModuleStyle::Square => paths::square(&paths::loops(modules, size, &exclude), offset),
        ModuleStyle::Rounded => paths::rounded(&paths::loops(modules, size, &exclude), offset, options.module_radius),
        ModuleStyle::Dots => paths::dots(modules, size, offset, options.module_radius, &exclude),
    };
    let finders = if separate_finders {
        paths::finders(size, offset, options.finder_style)
    } else {
        String::new()
    };
    if !separate_color {
        return path(options.foreground.to_svg(), &(drawn + &finders));
    }
    path(options.foreground.to_svg(), &drawn) + &path(finder_color.to_svg(), &finders)
}

fn path(fill: &str, data: &str) -> String {
    format!(r#"<path fill="{fill}" fill-rule="evenodd" d="{data}"/>"#)
}

/// Escapes text for an XML text node or attribute: `& < > " '` as entities, and the characters
/// XML 1.0 forbids (C0 controls but TAB/LF/CR, U+FFFE, U+FFFF) dropped.
pub fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\u{0}'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            other => escaped.push(other),
        }
    }
    escaped
}

/// The inverse of [`escape`] for its five entities (PHP: `html_entity_decode`, `ENT_XML1`).
fn unescape(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        rest = &rest[index..];
        let entity = [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&apos;", '\''),
        ]
        .into_iter()
        .find(|(entity, _)| rest.starts_with(entity));
        if let Some((entity, character)) = entity {
            decoded.push(character);
            rest = &rest[entity.len()..];
        } else {
            decoded.push('&');
            rest = &rest[1..];
        }
    }
    decoded.push_str(rest);
    decoded
}

/// An attribute value for [`Svg::with_attributes`] and [`Svg::to_img_tag`].
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeValue {
    /// Text.
    Text(String),
    /// An integer.
    Int(i64),
    /// A float, printed as PHP prints it.
    Float(f64),
    /// `true` / `false`.
    Bool(bool),
}

impl AttributeValue {
    fn render(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Int(value) => value.to_string(),
            Self::Float(value) => php_float(*value),
            Self::Bool(value) => if *value { "true" } else { "false" }.to_owned(),
        }
    }
}

/// PHP's `(string)` of a float under the default `precision=14` (`zend_gcvt`): 14 significant
/// digits, trailing zeros dropped, and the `1.0E+15` / `1.0E-5` form when the decimal point
/// lies past the 14th digit or more than four places after it.
fn php_float(value: f64) -> String {
    /// PHP's default `precision` ini setting.
    const PRECISION: i32 = 14;
    if value.is_nan() {
        return "NAN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value == 0.0 {
        return format!("{sign}0");
    }
    // `d.ddddddddddddde<exponent>`, correctly rounded to 14 significant digits.
    let scientific = format!("{:.*e}", (PRECISION - 1) as usize, value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific.as_str(), "0"));
    let digits = mantissa.replace('.', "");
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    // Where the decimal point sits relative to the first digit, as `zend_dtoa`'s `decpt`.
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let mut out = sign.to_owned();
    if !(-3..=PRECISION).contains(&point) {
        let exponent = point - 1;
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        let _ = write!(out, "{first}.{rest}E{exponent_sign}{}", exponent.unsigned_abs());
    } else if point <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat(point.unsigned_abs() as usize));
        out.push_str(digits);
    } else {
        let point = point.unsigned_abs() as usize;
        if digits.len() > point {
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        } else {
            out.push_str(digits);
            out.push_str(&"0".repeat(point - digits.len()));
        }
    }
    out
}

impl From<&str> for AttributeValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for AttributeValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for AttributeValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for AttributeValue {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for AttributeValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for AttributeValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

pub(crate) fn allowed_attribute(name: &str) -> bool {
    let tail_ok = |tail: &str, digits_and_dash: bool| {
        !tail.is_empty()
            && tail
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || (digits_and_dash && (byte.is_ascii_digit() || byte == b'-')))
    };
    matches!(name, "class" | "style" | "id")
        || name.strip_prefix("data-").is_some_and(|tail| tail_ok(tail, true))
        || name.strip_prefix("aria-").is_some_and(|tail| tail_ok(tail, false))
}

fn allow_listed<N: AsRef<str>, V: Into<AttributeValue>>(
    attributes: impl IntoIterator<Item = (N, V)>,
) -> Result<Vec<(String, String)>, QrError> {
    let mut clean: Vec<(String, String)> = Vec::new();
    for (name, value) in attributes {
        let name = name.as_ref();
        if !allowed_attribute(name) {
            return Err(InvalidOption::Attribute.into());
        }
        let value = escape(&value.into().render());
        // A PHP array: a repeated name keeps its first place and takes the last value.
        if let Some(slot) = clean.iter_mut().find(|(existing, _)| existing == name) {
            slot.1 = value;
        } else {
            clean.push((name.to_owned(), value));
        }
    }
    Ok(clean)
}

/// Re-encodes the matrix behind a cache-store hit (PHP: the `Closure(): QrMatrix` that
/// `SvgCache::remember` hands `Svg::fromCachePayload`).
pub(crate) type Reencode = Arc<dyn Fn() -> Result<Arc<QrMatrix>, QrError> + Send + Sync>;

/// Where an SVG's matrix comes from: the render that made it, or a lazy re-encode for an SVG
/// restored from the cache store (encoded at most once, on the first `matrix()` call).
#[derive(Clone)]
enum MatrixSource {
    Ready(Arc<QrMatrix>),
    Lazy {
        cell: OnceLock<Arc<QrMatrix>>,
        encode: Reencode,
    },
}

/// A rendered QR code. Immutable and deterministic (no ids, no timestamps), so the `ETag` is
/// stable. Its `Debug` prints sizes and sensitivity only: the markup is a scannable copy of the
/// payload, which may be a secret.
#[derive(Clone)]
pub struct Svg {
    attributes: Vec<(String, String)>,
    content: String,
    matrix: MatrixSource,
    sensitivity: Sensitivity,
    width: Option<u32>,
    view_box: usize,
    xml_declaration: bool,
}

impl std::fmt::Debug for Svg {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Svg")
            .field("sensitivity", &self.sensitivity)
            .field("width", &self.width)
            .field("view_box", &self.view_box)
            .field("xml_declaration", &self.xml_declaration)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Svg {
    /// Two SVGs are equal when their markup is.
    fn eq(&self, other: &Self) -> bool {
        self.to_markup() == other.to_markup()
    }
}

impl std::fmt::Display for Svg {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.to_markup())
    }
}

/// The cache representation: plain JSON of the markup parts (PHP: `Svg::toCachePayload`; the
/// attributes are an ordered list of pairs here, so no JSON map can reorder them).
#[derive(Serialize, Deserialize)]
struct CachePayload {
    attributes: Vec<(String, String)>,
    content: String,
    width: Option<u32>,
    #[serde(rename = "viewBox")]
    view_box: usize,
    #[serde(rename = "xmlDeclaration")]
    xml_declaration: bool,
}

impl Svg {
    /// The markup (with the XML declaration when it was asked for).
    pub fn to_markup(&self) -> String {
        let mut markup = String::with_capacity(self.content.len() + 256);
        if self.xml_declaration {
            markup.push_str(XML_DECLARATION);
        }
        markup.push_str("<svg");
        for (name, value) in &self.attributes {
            let _ = write!(markup, r#" {name}="{value}""#);
        }
        markup.push('>');
        markup.push_str(&self.content);
        markup.push_str("</svg>");
        markup
    }

    /// The markup for inline HTML: never with the XML declaration.
    pub fn to_html(&self) -> String {
        self.clone().with_xml_declaration(false).to_markup()
    }

    /// A `data:` URI.
    pub fn to_data_uri(&self, encoding: DataUriEncoding) -> String {
        let markup = self.to_markup();
        match encoding {
            DataUriEncoding::Percent => {
                format!(
                    "data:image/svg+xml;charset=utf-8,{}",
                    php::rawurlencode(markup.as_bytes())
                )
            }
            DataUriEncoding::Base64 => format!("data:image/svg+xml;base64,{}", base64::encode(markup.as_bytes())),
        }
    }

    /// An `<img>` tag carrying the SVG as a percent-encoded data URI. Extra attributes are
    /// allow-listed (`class`, `style`, `id`, `data-*`, `aria-*`) and escaped; a repeated name
    /// keeps its first place and takes the last value.
    ///
    /// Fails for an attribute outside the allow-list.
    pub fn to_img_tag<N: AsRef<str>, V: Into<AttributeValue>>(
        &self,
        alt: Option<&str>,
        attributes: impl IntoIterator<Item = (N, V)>,
    ) -> Result<String, QrError> {
        let alt = alt.map_or_else(|| self.label(), str::to_owned);
        let mut tag = format!(
            r#"<img src="{}" alt="{}""#,
            escape(&self.to_data_uri(DataUriEncoding::Percent)),
            escape(&alt)
        );
        if let Some(width) = self.width {
            let _ = write!(tag, r#" width="{width}" height="{width}""#);
        }
        for (name, value) in allow_listed(attributes)? {
            let _ = write!(tag, r#" {name}="{value}""#);
        }
        Ok(tag + ">")
    }

    /// Extra attributes on the root `<svg>`, allow-listed and escaped; an existing one (such as
    /// `aria-label`) is replaced in place.
    ///
    /// Fails for an attribute outside the allow-list.
    pub fn with_attributes<N: AsRef<str>, V: Into<AttributeValue>>(
        mut self,
        attributes: impl IntoIterator<Item = (N, V)>,
    ) -> Result<Self, QrError> {
        for (name, value) in allow_listed(attributes)? {
            if let Some(slot) = self.attributes.iter_mut().find(|(existing, _)| *existing == name) {
                slot.1 = value;
            } else {
                self.attributes.push((name, value));
            }
        }
        Ok(self)
    }

    /// With or without the XML declaration.
    #[must_use]
    pub fn with_xml_declaration(mut self, include: bool) -> Self {
        self.xml_declaration = include;
        self
    }

    /// The symbol. An SVG restored from the cache store re-encodes it on the first call (as
    /// PHP's `Svg::matrix()`), so a hit that never asks for it never pays for the encode.
    ///
    /// # Errors
    ///
    /// Only for an SVG restored from the cache store: as [`PendingQr::matrix`](crate::PendingQr::matrix)
    /// when the re-encode fails (for example, a configuration changed since the render).
    pub fn matrix(&self) -> Result<&QrMatrix, QrError> {
        match &self.matrix {
            MatrixSource::Ready(matrix) => Ok(matrix),
            MatrixSource::Lazy { cell, encode } => {
                if let Some(matrix) = cell.get() {
                    return Ok(matrix);
                }
                let matrix = encode()?;
                Ok(cell.get_or_init(|| matrix))
            }
        }
    }

    /// The content's sensitivity.
    pub fn sensitivity(&self) -> Sensitivity {
        self.sensitivity
    }

    /// A strong `ETag` over the markup without the declaration: the first 32 hex characters of
    /// its SHA-256, quoted.
    pub fn etag(&self) -> String {
        let digest = Digest::new(HashAlgorithm::Sha256).hex(self.to_html().as_bytes());
        format!("\"{}\"", digest.get(..32).unwrap_or(&digest))
    }

    /// The pixel size; `None` when responsive.
    pub fn width(&self) -> Option<u32> {
        self.width
    }

    /// The view box side, in modules.
    pub fn view_box_size(&self) -> usize {
        self.view_box
    }

    fn label(&self) -> String {
        self.attributes
            .iter()
            .find(|(name, _)| name == "aria-label")
            .map_or_else(|| "QR code".to_owned(), |(_, value)| unescape(value))
    }

    /// The JSON the store cache keeps (`qr-svg-2` entries).
    pub(crate) fn to_cache_payload(&self) -> String {
        let payload = CachePayload {
            attributes: self.attributes.clone(),
            content: self.content.clone(),
            width: self.width,
            view_box: self.view_box,
            xml_declaration: self.xml_declaration,
        };
        serde_json::to_string(&payload).unwrap_or_default()
    }

    /// Restores a cached public SVG, its matrix re-encoded lazily by `encode`; `None` when the
    /// entry is unreadable.
    pub(crate) fn from_cache_payload(payload: &str, encode: Reencode) -> Option<Self> {
        let payload: CachePayload = serde_json::from_str(payload).ok()?;
        Some(Self {
            attributes: payload.attributes,
            content: payload.content,
            matrix: MatrixSource::Lazy {
                cell: OnceLock::new(),
                encode,
            },
            sensitivity: Sensitivity::Public,
            width: payload.width,
            view_box: payload.view_box,
            xml_declaration: payload.xml_declaration,
        })
    }
}

pub use response::filename_fallback;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder::{EncodeOptions, Encoder};

    #[test]
    fn the_cache_payload_round_trips_in_attribute_order() {
        let matrix = Encoder.encode(b"HELLO", &EncodeOptions::default()).unwrap();
        let svg = render(
            &matrix,
            &SvgOptions::default(),
            Some("Pay \"now\""),
            Some("d"),
            Sensitivity::Public,
        )
        .unwrap()
        .with_attributes([("class", "a"), ("aria-label", "b")])
        .unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let encode: Reencode = Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Encoder.encode(b"HELLO", &EncodeOptions::default()).map(Arc::new)
        });
        let restored = Svg::from_cache_payload(&svg.to_cache_payload(), Arc::clone(&encode)).unwrap();
        assert_eq!(restored.to_markup(), svg.to_markup());
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "restoring never encodes"
        );
        assert_eq!(restored.matrix().unwrap().rows(), matrix.rows());
        assert_eq!(restored.matrix().unwrap().rows(), matrix.rows());
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "encoded once, on demand"
        );
        assert!(Svg::from_cache_payload("{", encode).is_none());
    }
}
