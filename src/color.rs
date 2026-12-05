//! An allow-listed SVG paint value.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;

use crate::error::{InvalidOption, QrError};
use crate::php;

/// The CSS Color Module Level 4 named colours.
pub const NAMED_COLORS: [&str; 148] = [
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

const CHANNEL: &str = r"\s*(?:\d{1,3}(?:\.\d+)?%?)\s*";
const ALPHA: &str = r"\s*(?:\d*\.?\d+%?)\s*";

static HEX: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$").ok());
static RGB: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!(r"(?-u)^rgb\({CHANNEL},{CHANNEL},{CHANNEL}\)$")).ok());
static RGBA: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!(r"(?-u)^rgba\({CHANNEL},{CHANNEL},{CHANNEL},{ALPHA}\)$")).ok());

fn matches(regex: &LazyLock<Option<Regex>>, value: &str) -> bool {
    regex.as_ref().is_some_and(|regex| regex.is_match(value))
}

/// An allow-listed SVG paint value: a hex colour, a numeric `rgb()`/`rgba()`, one of the 148
/// CSS named colours, `transparent`/`none` or `currentColor`. Nothing else (no `url()`, `var()`
/// or attribute-breaking value) can reach the markup.
///
/// ```
/// use qr_for_rust_laravel::Color;
///
/// assert_eq!(Color::parse(" RGB( 1, 2 , 3 ) ", "foreground")?.to_svg(), "rgb(1,2,3)");
/// assert_eq!(Color::parse("Transparent", "background")?.to_svg(), "none");
/// assert!(Color::parse("url(#x)", "foreground").is_err());
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Color(String);

impl Color {
    /// Parses a colour; the error names `option`, never the value.
    pub fn parse(value: &str, option: &str) -> Result<Self, QrError> {
        Self::normalize(value)
            .map(Self)
            .ok_or_else(|| InvalidOption::Color(option.to_owned()).into())
    }

    /// Whether `value` is an allowed colour.
    pub fn is_valid(value: &str) -> bool {
        Self::normalize(value).is_some()
    }

    /// The normalised paint value (`none` for a transparent colour).
    pub fn to_svg(&self) -> &str {
        &self.0
    }

    /// Whether it paints nothing.
    pub fn is_transparent(&self) -> bool {
        self.0 == "none"
    }

    pub(crate) fn black() -> Self {
        Self("#000000".to_owned())
    }

    pub(crate) fn white() -> Self {
        Self("#ffffff".to_owned())
    }

    fn normalize(value: &str) -> Option<String> {
        let lower = php::trim(value).to_ascii_lowercase();
        if lower == "transparent" || lower == "none" {
            return Some("none".to_owned());
        }
        if lower == "currentcolor" {
            return Some("currentColor".to_owned());
        }
        if matches(&HEX, &lower) || NAMED_COLORS.contains(&lower.as_str()) {
            return Some(lower);
        }
        if matches(&RGB, &lower) || matches(&RGBA, &lower) {
            return Some(
                lower
                    .chars()
                    .filter(|character| !matches!(character, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
                    .collect(),
            );
        }
        None
    }
}

impl fmt::Display for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
