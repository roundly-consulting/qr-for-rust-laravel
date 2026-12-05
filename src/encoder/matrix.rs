//! A finished symbol and the report of how it was built.

use crate::enums::{ErrorCorrection, Mode};
use crate::error::{InvalidOption, QrError};

/// One segment of a finished symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentInfo {
    /// The mode.
    pub mode: Mode,
    /// The character count.
    pub character_count: usize,
    /// Mode indicator + count + data bits.
    pub bit_length: usize,
}

/// How a symbol was built. `eci_designator` is the first ECI designator (`None` without one);
/// `mask_penalties` holds the eight ISO penalty scores when the mask was chosen automatically,
/// and is empty for a forced mask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodingInfo {
    /// The version (1–40).
    pub version: u8,
    /// The level the symbol carries (after any boost).
    pub error_correction: ErrorCorrection,
    /// The data mask (0–7).
    pub mask: u8,
    /// The segments.
    pub segments: Vec<SegmentInfo>,
    /// The bits the segments use.
    pub data_bits: usize,
    /// The data bits the version and level hold.
    pub capacity_bits: usize,
    /// The first ECI designator.
    pub eci_designator: Option<u32>,
    /// The eight mask penalties, or empty for a forced mask.
    pub mask_penalties: Vec<i64>,
    /// Whether the level was raised above the one asked for.
    pub error_correction_boosted: bool,
}

/// An immutable QR symbol: `size` × `size` modules, (0, 0) top-left, without the quiet zone. Its
/// `Debug` prints the size and version only: the modules are a scannable copy of the payload.
#[derive(Clone)]
pub struct QrMatrix {
    size: usize,
    modules: Vec<bool>,
    info: EncodingInfo,
}

impl std::fmt::Debug for QrMatrix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("QrMatrix")
            .field("size", &self.size)
            .field("version", &self.info.version)
            .field("error_correction", &self.info.error_correction)
            .finish_non_exhaustive()
    }
}

impl PartialEq for QrMatrix {
    /// Two matrices are equal when their modules are.
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && self.modules == other.modules
    }
}

impl QrMatrix {
    pub(crate) fn new(size: usize, modules: Vec<bool>, info: EncodingInfo) -> Self {
        Self { size, modules, info }
    }

    /// The side, in modules.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The version.
    pub fn version(&self) -> u8 {
        self.info.version
    }

    /// The error-correction level.
    pub fn error_correction(&self) -> ErrorCorrection {
        self.info.error_correction
    }

    /// The mask.
    pub fn mask(&self) -> u8 {
        self.info.mask
    }

    /// Whether module (x, y) is dark; an error outside the symbol.
    pub fn is_dark(&self, x: i64, y: i64) -> Result<bool, QrError> {
        let out = || InvalidOption::OutOfBounds { x, y, size: self.size };
        let column = usize::try_from(x).ok().filter(|&x| x < self.size).ok_or_else(out)?;
        let row = usize::try_from(y).ok().filter(|&y| y < self.size).ok_or_else(out)?;
        Ok(self.modules[row * self.size + column])
    }

    /// Row `y` as `'0'`/`'1'` characters.
    pub fn row(&self, y: i64) -> Result<String, QrError> {
        let row = usize::try_from(y)
            .ok()
            .filter(|&y| y < self.size)
            .ok_or(InvalidOption::OutOfBounds {
                x: 0,
                y,
                size: self.size,
            })?;
        Ok(Self::line(&self.modules[row * self.size..(row + 1) * self.size]))
    }

    /// Every row as `'0'`/`'1'` characters.
    pub fn rows(&self) -> Vec<String> {
        self.modules.chunks(self.size.max(1)).map(Self::line).collect()
    }

    fn line(modules: &[bool]) -> String {
        modules.iter().map(|&dark| if dark { '1' } else { '0' }).collect()
    }

    pub(crate) fn modules(&self) -> &[bool] {
        &self.modules
    }

    /// The number of dark modules.
    pub fn dark_module_count(&self) -> usize {
        self.modules.iter().filter(|&&dark| dark).count()
    }

    /// How the symbol was built.
    pub fn info(&self) -> &EncodingInfo {
        &self.info
    }

    /// A plain-text rendering for debugging and tests (not an image format).
    pub fn to_text(&self, dark: &str, light: &str, quiet_zone: usize) -> String {
        let width = self.size + 2 * quiet_zone;
        let blank = light.repeat(width);
        let mut lines: Vec<String> = vec![blank.clone(); quiet_zone];
        for row in self.modules.chunks(self.size.max(1)) {
            let mut line = light.repeat(quiet_zone);
            for &module in row {
                line.push_str(if module { dark } else { light });
            }
            line.push_str(&light.repeat(quiet_zone));
            lines.push(line);
        }
        lines.extend(std::iter::repeat_n(blank, quiet_zone));
        lines.join("\n") + "\n"
    }
}
