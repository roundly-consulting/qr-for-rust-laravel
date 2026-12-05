//! The QR Code Model 2 encoder (ISO/IEC 18004:2015): segmentation, version selection,
//! error-correction boost, bit stream, Reed-Solomon codewords and interleaving, placement, mask
//! selection and format/version information. A port of the PHP twin's `Encoder`: the same input
//! gives the same symbol, module for module (pinned by the `matrices` contract golden).

pub(crate) mod grid;
mod matrix;
pub(crate) mod segment;
pub(crate) mod tables;

use std::collections::HashMap;

pub use matrix::{EncodingInfo, QrMatrix, SegmentInfo};
pub use segment::Segment;

use crate::enums::{EciMode, ErrorCorrection, Mode, Segmentation};
use crate::error::{InvalidOption, QrError};

/// The largest character count any symbol holds (version 40-L, numeric).
pub const MAX_INPUT_BYTES: usize = 7089;

/// Fully resolved encoder options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeOptions {
    /// The error-correction level (the minimum when boosting).
    pub error_correction: ErrorCorrection,
    /// The smallest version tried.
    pub min_version: u8,
    /// The largest version tried.
    pub max_version: u8,
    /// A forced mask (0–7); `None` picks the lowest penalty.
    pub mask: Option<u8>,
    /// Raise the level while the data still fits the chosen version.
    pub boost_error_correction: bool,
    /// When to emit an ECI 26 (UTF-8) designator.
    pub eci: EciMode,
    /// How the input is split into segments.
    pub segmentation: Segmentation,
    /// Whether kanji mode may be used.
    pub kanji: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            error_correction: ErrorCorrection::Medium,
            min_version: tables::MIN_VERSION,
            max_version: tables::MAX_VERSION,
            mask: None,
            boost_error_correction: true,
            eci: EciMode::Auto,
            segmentation: Segmentation::Optimal,
            kanji: false,
        }
    }
}

impl EncodeOptions {
    /// Checks the version window and the mask.
    pub fn validate(&self) -> Result<(), QrError> {
        if self.min_version < tables::MIN_VERSION
            || self.max_version > tables::MAX_VERSION
            || self.min_version > self.max_version
        {
            return Err(InvalidOption::VersionRange {
                min: i64::from(self.min_version),
                max: i64::from(self.max_version),
            }
            .into());
        }
        if let Some(mask) = self.mask
            && mask > 7
        {
            return Err(InvalidOption::Mask(i64::from(mask)).into());
        }
        Ok(())
    }
}

/// The encoder. Stateless; every method is pure.
///
/// ```
/// use qr_for_rust_laravel::{EncodeOptions, Encoder, ErrorCorrection};
///
/// let matrix = Encoder.encode(b"HELLO WORLD", &EncodeOptions::default())?;
/// assert_eq!(matrix.size(), 21);
/// assert_eq!(matrix.info().error_correction, ErrorCorrection::Quartile); // boosted from M
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct Encoder;

type Segmented = Result<Vec<Segment>, QrError>;

impl Encoder {
    /// Encodes `data` into a symbol.
    ///
    /// Fails for an input over [`MAX_INPUT_BYTES`], invalid options, or data that fits no
    /// version of the window.
    pub fn encode(&self, data: &[u8], options: &EncodeOptions) -> Result<QrMatrix, QrError> {
        options.validate()?;
        if data.len() > MAX_INPUT_BYTES {
            return Err(QrError::InputTooLong {
                bytes: data.len(),
                max_bytes: MAX_INPUT_BYTES,
            });
        }
        let mut groups = HashMap::new();
        build(
            &mut |version| segments_by_group(&mut groups, data, options, version),
            options,
        )
    }

    /// Whether [`Self::encode`] would find a version, without building the symbol.
    pub fn fits(&self, data: &[u8], options: &EncodeOptions) -> bool {
        if options.validate().is_err() || data.len() > MAX_INPUT_BYTES {
            return false;
        }
        let mut groups = HashMap::new();
        select_version(
            &mut |version| segments_by_group(&mut groups, data, options, version),
            options,
        )
        .is_ok()
    }

    /// Encodes explicit segments, bypassing segmentation and the ECI policy.
    pub fn encode_segments(&self, segments: &[Segment], options: &EncodeOptions) -> Result<QrMatrix, QrError> {
        options.validate()?;
        build(&mut |_| Ok(segments.to_vec()), options)
    }
}

fn group_of(version: u8) -> u8 {
    if version <= 9 {
        0
    } else if version <= 26 {
        1
    } else {
        2
    }
}

fn segments_by_group(
    groups: &mut HashMap<u8, Vec<Segment>>,
    data: &[u8],
    options: &EncodeOptions,
    version: u8,
) -> Segmented {
    let group = group_of(version);
    if let Some(segments) = groups.get(&group) {
        return Ok(segments.clone());
    }
    let segments = segments_with_eci(data, options, version)?;
    groups.insert(group, segments.clone());
    Ok(segments)
}

fn build(segments_for: &mut dyn FnMut(u8) -> Segmented, options: &EncodeOptions) -> Result<QrMatrix, QrError> {
    let (version, segments, used_bits) = select_version(segments_for, options)?;
    let eci = segments.iter().find_map(Segment::eci_designator);
    let mut ecc = options.error_correction;
    let mut boosted = false;
    while options.boost_error_correction
        && let Some(stronger) = ecc.stronger()
        && used_bits <= tables::data_bits(version, stronger)
    {
        ecc = stronger;
        boosted = true;
    }
    let codewords = tables::interleave(&data_codewords(&segments, version, ecc), version, ecc);
    let mut grid = grid::template(version);
    grid::place(&mut grid, version, &codewords);
    let (mask, penalties) = choose_mask(&grid, ecc, options.mask);
    grid::apply_mask(&mut grid, mask);
    grid::draw_format(&mut grid, tables::format_bits(ecc, mask));
    let info = EncodingInfo {
        version,
        error_correction: ecc,
        mask,
        segments: segments
            .iter()
            .map(|segment| SegmentInfo {
                mode: segment.mode(),
                character_count: segment.character_count(),
                bit_length: segment.bit_length(version).unwrap_or_default(),
            })
            .collect(),
        data_bits: used_bits,
        capacity_bits: tables::data_bits(version, ecc),
        eci_designator: eci,
        mask_penalties: penalties,
        error_correction_boosted: boosted,
    };
    Ok(QrMatrix::new(grid.size, grid.modules, info))
}

fn select_version(
    segments_for: &mut dyn FnMut(u8) -> Segmented,
    options: &EncodeOptions,
) -> Result<(u8, Vec<Segment>, usize), QrError> {
    let ecc = options.error_correction;
    for version in options.min_version..=options.max_version {
        let segments = segments_for(version)?;
        if let Some(bits) = Segment::total_bits(&segments, version)
            && bits <= tables::data_bits(version, ecc)
        {
            return Ok((version, segments, bits));
        }
    }
    let max = options.max_version;
    let segments = segments_for(max)?;
    // A count that overflows the largest version's count field is measured at the next wider
    // field that holds it, so the figure still includes every count indicator.
    let needed = Segment::total_bits(&segments, max).unwrap_or_else(|| {
        segments
            .iter()
            .map(|segment| {
                segment
                    .bit_length(max)
                    .or_else(|| segment.bit_length(10))
                    .or_else(|| segment.bit_length(27))
                    .unwrap_or_else(|| 4 + segment.mode().char_count_bits(27) + segment.bits().len())
            })
            .sum()
    });
    Err(QrError::DataTooLong {
        needed_bits: needed,
        capacity_bits: tables::data_bits(max, ecc),
        min_version: options.min_version,
        max_version: max,
        error_correction: ecc,
    })
}

/// Segments, terminator, zero bits to the byte boundary and alternating pad codewords
/// (ISO §7.4.9–7.4.10).
fn data_codewords(segments: &[Segment], version: u8, ecc: ErrorCorrection) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let append = |bits: &mut Vec<bool>, value: usize, length: usize| {
        for shift in (0..length).rev() {
            bits.push(shift < usize::BITS as usize && (value >> shift) & 1 == 1);
        }
    };
    for segment in segments {
        append(&mut bits, segment.mode().indicator() as usize, 4);
        append(
            &mut bits,
            segment.character_count(),
            segment.mode().char_count_bits(version),
        );
        bits.extend(segment.bits().bytes().map(|bit| bit == b'1'));
    }
    let capacity = tables::data_bits(version, ecc);
    let terminator = 4.min(capacity.saturating_sub(bits.len()));
    append(&mut bits, 0, terminator);
    let padding = (8 - bits.len() % 8) % 8;
    append(&mut bits, 0, padding);
    let mut pad = 0xEC;
    while bits.len() < capacity {
        append(&mut bits, pad, 8);
        pad ^= 0xEC ^ 0x11;
    }
    bits.chunks(8)
        .map(|byte| byte.iter().fold(0u8, |value, &bit| value << 1 | u8::from(bit)))
        .collect()
}

fn choose_mask(grid: &grid::ModuleGrid, ecc: ErrorCorrection, forced: Option<u8>) -> (u8, Vec<i64>) {
    if let Some(mask) = forced {
        return (mask, Vec::new());
    }
    let penalties: Vec<i64> = (0..8)
        .map(|mask| {
            let mut candidate = grid.clone();
            grid::apply_mask(&mut candidate, mask);
            grid::draw_format(&mut candidate, tables::format_bits(ecc, mask));
            grid::penalty(&candidate.modules, candidate.size)
        })
        .collect();
    let best = penalties.iter().copied().min().unwrap_or_default();
    let mask = penalties
        .iter()
        .position(|&penalty| penalty == best)
        .unwrap_or_default();
    (u8::try_from(mask).unwrap_or_default(), penalties)
}

/// The segments for one count-field group with the ECI policy applied. `Auto` emits ECI 26 only
/// when a byte segment carries non-ASCII UTF-8; with a designator, kanji is dropped and the
/// input segmented again.
fn segments_with_eci(data: &[u8], options: &EncodeOptions, version: u8) -> Segmented {
    let mut segments = segment::segment(data, options.segmentation, version, options.kanji)?;
    let eci = match options.eci {
        EciMode::Always => true,
        EciMode::Never => false,
        EciMode::Auto => std::str::from_utf8(data).is_ok() && carries_non_ascii_bytes(&segments),
    };
    if !eci {
        return Ok(segments);
    }
    if segments.iter().any(|segment| segment.mode() == Mode::Kanji) {
        segments = segment::segment(data, options.segmentation, version, false)?;
    }
    segments.insert(0, Segment::eci(i64::from(segment::ECI_UTF8))?);
    Ok(segments)
}

fn carries_non_ascii_bytes(segments: &[Segment]) -> bool {
    segments
        .iter()
        .filter(|segment| segment.mode() == Mode::Byte)
        .any(|segment| segment.bits().as_bytes().iter().step_by(8).any(|&bit| bit == b'1'))
}
