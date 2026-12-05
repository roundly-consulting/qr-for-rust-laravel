//! Input structs.

use crate::enums::{EciMode, ErrorCorrection, FinderStyle, ModuleStyle, Sensitivity};

/// Bulk overrides for one QR code (the PHP twin's `QrOptions`). An unset field means "not
/// set": the payload's requirements and then the configuration decide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QrOptions {
    /// Width and height in pixels.
    pub size: Option<u32>,
    /// The quiet zone, in modules.
    pub margin: Option<u32>,
    /// The error-correction level.
    pub error_correction: Option<ErrorCorrection>,
    /// The smallest version.
    pub min_version: Option<u8>,
    /// The largest version.
    pub max_version: Option<u8>,
    /// A forced mask.
    pub mask: Option<u8>,
    /// The dark modules' colour.
    pub foreground: Option<String>,
    /// The background colour.
    pub background: Option<String>,
    /// How dark modules are drawn.
    pub module_style: Option<ModuleStyle>,
    /// How the finders are drawn.
    pub finder_style: Option<FinderStyle>,
    /// The accessible title.
    pub title: Option<String>,
    /// The accessible description.
    pub description: Option<String>,
    /// The ECI mode.
    pub eci: Option<EciMode>,
    /// The sensitivity.
    pub sensitivity: Option<Sensitivity>,
}
