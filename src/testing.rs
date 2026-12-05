//! Reading a perfect module matrix back into its content, for tests (not for scanning images).

use crate::charsets;
use crate::encoder::segment::ALPHANUMERIC_CHARSET;
use crate::encoder::{QrMatrix, SegmentInfo, grid, tables};
use crate::enums::{ErrorCorrection, Mode};
use crate::error::{MatrixDecode, QrError};

/// How many public matrices the in-process memo holds.
pub fn memoised_matrices() -> usize {
    crate::memo::count()
}

/// Empties the in-process memo.
pub fn flush_memo() {
    crate::memo::flush();
}

/// The content read back from a matrix. `eci_designator` is the first ECI designator in the
/// symbol (`None` without one), as in [`EncodingInfo`](crate::EncodingInfo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedQr {
    /// The encoded bytes (kanji segments as UTF-8).
    pub bytes: Vec<u8>,
    /// The version.
    pub version: u8,
    /// The error-correction level.
    pub error_correction: ErrorCorrection,
    /// The mask.
    pub mask: u8,
    /// The segments.
    pub segments: Vec<SegmentInfo>,
    /// The first ECI designator.
    pub eci_designator: Option<u32>,
}

/// Reads a perfect module matrix back into its content. Format information must decode within
/// the BCH code's correction radius and every Reed-Solomon block must have a zero syndrome: this
/// decoder verifies, it does not repair.
///
/// ```
/// use qr_for_rust_laravel::testing::MatrixDecoder;
///
/// let matrix = qr_for_rust_laravel::qr().text("Hello").matrix()?;
/// assert_eq!(MatrixDecoder::decode(&matrix)?.bytes, b"Hello");
/// # Ok::<(), qr_for_rust_laravel::QrError>(())
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct MatrixDecoder;

impl MatrixDecoder {
    /// Decodes a matrix.
    ///
    /// # Errors
    ///
    /// [`QrError::MatrixDecode`] naming the failing stage.
    pub fn decode(matrix: &QrMatrix) -> Result<DecodedQr, QrError> {
        Self::decode_rows(&matrix.rows())
    }

    /// Decodes `'0'`/`'1'` rows.
    ///
    /// # Errors
    ///
    /// [`QrError::MatrixDecode`] naming the failing stage.
    pub fn decode_rows<S: AsRef<str>>(rows: &[S]) -> Result<DecodedQr, QrError> {
        let size = rows.len();
        if !(21..=177).contains(&size) || !(size - 17).is_multiple_of(4) {
            return Err(MatrixDecode::Size(size).into());
        }
        let mut modules = Vec::with_capacity(size * size);
        for row in rows {
            let row = row.as_ref().as_bytes();
            if row.len() != size || !row.iter().all(|byte| matches!(byte, b'0' | b'1')) {
                return Err(MatrixDecode::Size(size).into());
            }
            modules.extend(row.iter().map(|&byte| byte == b'1'));
        }
        let version = u8::try_from((size - 17) / 4).map_err(|_| MatrixDecode::Size(size))?;
        let (ecc, mask) = read_format(&modules, size)?;
        check_version(&modules, size, version)?;
        let mut unmasked = grid::template(version);
        unmasked.modules = modules;
        grid::apply_mask(&mut unmasked, mask);
        let blocks = tables::deinterleave(&grid::read(&unmasked.modules, size, version), version, ecc)
            .ok_or(MatrixDecode::ErrorCorrection(0))?;
        let mut data = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            let mut codewords = block.data.clone();
            codewords.extend_from_slice(&block.ecc);
            if !tables::rs_is_valid(&codewords, block.ecc.len()) {
                return Err(MatrixDecode::ErrorCorrection(index).into());
            }
            data.extend_from_slice(&block.data);
        }
        let (bytes, segments, eci_designator) = parse_segments(&data, version)?;
        Ok(DecodedQr {
            bytes,
            version,
            error_correction: ecc,
            mask,
            segments,
            eci_designator,
        })
    }
}

/// Both copies are read; the closest valid code word within the BCH radius (3) wins.
fn read_format(modules: &[bool], size: usize) -> Result<(ErrorCorrection, u8), QrError> {
    let mut best = None;
    let mut best_distance = 4;
    for copy in grid::format_coordinates(size) {
        let bits = copy.iter().enumerate().fold(0u32, |bits, (i, &(x, y))| {
            bits | (u32::from(modules[y * size + x]) << i)
        });
        for &ecc in ErrorCorrection::ALL {
            for mask in 0..8 {
                let distance = tables::hamming_distance(bits, tables::format_bits(ecc, mask));
                if distance < best_distance {
                    best = Some((ecc, mask));
                    best_distance = distance;
                }
            }
        }
    }
    best.ok_or_else(|| MatrixDecode::Format.into())
}

fn check_version(modules: &[bool], size: usize, version: u8) -> Result<(), QrError> {
    if version < 7 {
        return Ok(());
    }
    let expected = tables::version_bits(version);
    let (mut first, mut second) = (0u32, 0u32);
    for i in 0..18 {
        let a = size - 11 + i % 3;
        let b = i / 3;
        first |= u32::from(modules[b * size + a]) << i;
        second |= u32::from(modules[a * size + b]) << i;
    }
    if tables::hamming_distance(first, expected) > 3 && tables::hamming_distance(second, expected) > 3 {
        return Err(MatrixDecode::Version.into());
    }
    Ok(())
}

struct Bits {
    bits: Vec<bool>,
    position: usize,
}

impl Bits {
    fn read(&mut self, count: usize) -> Result<u32, QrError> {
        if self.position + count > self.bits.len() {
            return Err(MatrixDecode::Segment("the stream ends inside a segment").into());
        }
        let value = self.bits[self.position..self.position + count]
            .iter()
            .fold(0u32, |value, &bit| (value << 1) | u32::from(bit));
        self.position += count;
        Ok(value)
    }

    fn remaining(&self) -> usize {
        self.bits.len() - self.position
    }
}

fn mode(indicator: u32) -> Option<Mode> {
    match indicator {
        0b0001 => Some(Mode::Numeric),
        0b0010 => Some(Mode::Alphanumeric),
        0b0100 => Some(Mode::Byte),
        0b1000 => Some(Mode::Kanji),
        0b0111 => Some(Mode::Eci),
        _ => None,
    }
}

type Parsed = (Vec<u8>, Vec<SegmentInfo>, Option<u32>);

fn parse_segments(codewords: &[u8], version: u8) -> Result<Parsed, QrError> {
    let bits = codewords
        .iter()
        .flat_map(|&codeword| (0..8).rev().map(move |i| (codeword >> i) & 1 == 1))
        .collect();
    let mut stream = Bits { bits, position: 0 };
    let (mut bytes, mut segments, mut eci) = (Vec::new(), Vec::new(), None);
    while stream.remaining() >= 4 {
        let indicator = stream.read(4)?;
        if indicator == 0 {
            break;
        }
        let mode = mode(indicator).ok_or(MatrixDecode::Segment("unknown mode indicator"))?;
        let start = stream.position;
        if mode == Mode::Eci {
            // Every designator is read (its bits must be consumed), the first reported.
            let designator = read_eci(&mut stream)?;
            eci = eci.or(Some(designator));
            segments.push(SegmentInfo {
                mode,
                character_count: 0,
                bit_length: 4 + stream.position - start,
            });
            continue;
        }
        let count = stream.read(mode.char_count_bits(version))? as usize;
        match mode {
            Mode::Numeric => read_numeric(&mut stream, count, &mut bytes)?,
            Mode::Alphanumeric => read_alphanumeric(&mut stream, count, &mut bytes)?,
            Mode::Kanji => read_kanji(&mut stream, count, &mut bytes)?,
            _ => {
                for _ in 0..count {
                    bytes.push(u8::try_from(stream.read(8)?).unwrap_or(0));
                }
            }
        }
        segments.push(SegmentInfo {
            mode,
            character_count: count,
            bit_length: 4 + stream.position - start,
        });
    }
    Ok((bytes, segments, eci))
}

fn read_eci(stream: &mut Bits) -> Result<u32, QrError> {
    let first = stream.read(8)?;
    if first & 0x80 == 0 {
        Ok(first)
    } else if first & 0xC0 == 0x80 {
        Ok(((first & 0x3F) << 8) | stream.read(8)?)
    } else if first & 0xE0 == 0xC0 {
        Ok(((first & 0x1F) << 16) | stream.read(16)?)
    } else {
        Err(MatrixDecode::Segment("invalid ECI designator").into())
    }
}

fn read_numeric(stream: &mut Bits, count: usize, bytes: &mut Vec<u8>) -> Result<(), QrError> {
    let mut left = count;
    while left > 0 {
        let group = left.min(3);
        let value = stream.read(group * 3 + 1)?;
        if value >= 10u32.pow(u32::try_from(group).unwrap_or(3)) {
            return Err(MatrixDecode::Segment("numeric group out of range").into());
        }
        bytes.extend(format!("{value:0group$}").bytes());
        left -= group;
    }
    Ok(())
}

fn read_alphanumeric(stream: &mut Bits, count: usize, bytes: &mut Vec<u8>) -> Result<(), QrError> {
    let charset = ALPHANUMERIC_CHARSET.as_bytes();
    let mut left = count;
    while left > 0 {
        if left == 1 {
            let value = stream.read(6)? as usize;
            let character = charset
                .get(value)
                .ok_or(MatrixDecode::Segment("alphanumeric value out of range"))?;
            bytes.push(*character);
            break;
        }
        let value = stream.read(11)? as usize;
        if value >= 45 * 45 {
            return Err(MatrixDecode::Segment("alphanumeric value out of range").into());
        }
        bytes.push(charset[value / 45]);
        bytes.push(charset[value % 45]);
        left -= 2;
    }
    Ok(())
}

fn read_kanji(stream: &mut Bits, count: usize, bytes: &mut Vec<u8>) -> Result<(), QrError> {
    for _ in 0..count {
        let value = u16::try_from(stream.read(13)?).unwrap_or(0);
        let character = charsets::kanji_character(value);
        // Only a value that converts both ways is one the encoder could have written.
        if charsets::kanji_value(character) != Some(value) {
            return Err(MatrixDecode::Segment("kanji value out of range").into());
        }
        let mut buffer = [0; 4];
        bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
    }
    Ok(())
}
