//! Mode segments (ISO/IEC 18004:2015 §7.4) and the segmenter: the PHP twin's `Segment` and
//! `Segmenter`, decision for decision.

use crate::charsets;
use crate::enums::{Mode, Segmentation};
use crate::error::{InvalidOption, QrError};

/// The 45-character alphanumeric set in code order (ISO §7.4.4, Table 5).
pub const ALPHANUMERIC_CHARSET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// The ECI designator for UTF-8.
pub const ECI_UTF8: u32 = 26;

/// One mode segment: its mode, character count and encoded data bits (without the mode
/// indicator and count).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    mode: Mode,
    character_count: usize,
    bits: String,
    eci_designator: Option<u32>,
}

fn push_bits(bits: &mut String, value: u32, length: usize) {
    for shift in (0..length).rev() {
        bits.push(if shift < 32 && (value >> shift) & 1 == 1 {
            '1'
        } else {
            '0'
        });
    }
}

fn alphanumeric_index(byte: u8) -> Option<u32> {
    ALPHANUMERIC_CHARSET
        .bytes()
        .position(|candidate| candidate == byte)
        .and_then(|index| u32::try_from(index).ok())
}

impl Segment {
    /// Digits 0–9, three to 10 bits (ISO §7.4.3).
    pub fn numeric(digits: &[u8]) -> Result<Self, QrError> {
        if let Some(position) = digits.iter().position(|byte| !byte.is_ascii_digit()) {
            return Err(QrError::UnencodableCharacter {
                mode: Mode::Numeric,
                position,
            });
        }
        let mut bits = String::with_capacity(digits.len() * 4);
        for group in digits.chunks(3) {
            let value = group
                .iter()
                .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'));
            push_bits(&mut bits, value, group.len() * 3 + 1);
        }
        Ok(Self::new(Mode::Numeric, digits.len(), bits))
    }

    /// Characters of the 45-character set, two to 11 bits (ISO §7.4.4).
    pub fn alphanumeric(text: &[u8]) -> Result<Self, QrError> {
        let indexes: Vec<u32> = text.iter().map_while(|&byte| alphanumeric_index(byte)).collect();
        if indexes.len() != text.len() {
            return Err(QrError::UnencodableCharacter {
                mode: Mode::Alphanumeric,
                position: indexes.len(),
            });
        }
        let mut bits = String::with_capacity(text.len() * 6);
        for pair in indexes.chunks(2) {
            match pair {
                [first, second] => push_bits(&mut bits, first * 45 + second, 11),
                [first] => push_bits(&mut bits, *first, 6),
                _ => {}
            }
        }
        Ok(Self::new(Mode::Alphanumeric, text.len(), bits))
    }

    /// Arbitrary bytes, eight bits each (ISO §7.4.5).
    pub fn bytes(bytes: &[u8]) -> Self {
        let mut bits = String::with_capacity(bytes.len() * 8);
        for &byte in bytes {
            push_bits(&mut bits, u32::from(byte), 8);
        }
        Self::new(Mode::Byte, bytes.len(), bits)
    }

    /// Kanji characters, 13 bits each after Shift JIS compaction (ISO §7.4.6).
    pub fn kanji(text: &str) -> Result<Self, QrError> {
        let mut bits = String::new();
        let mut count = 0;
        for (position, character) in text.chars().enumerate() {
            let value = charsets::kanji_value(character).ok_or(QrError::UnencodableCharacter {
                mode: Mode::Kanji,
                position,
            })?;
            push_bits(&mut bits, u32::from(value), 13);
            count += 1;
        }
        Ok(Self::new(Mode::Kanji, count, bits))
    }

    /// An ECI designator (ISO §7.4.2.2): 0–127 in one byte, up to 16 383 in two, up to 999 999
    /// in three.
    pub fn eci(designator: i64) -> Result<Self, QrError> {
        let mut bits = String::new();
        match u32::try_from(designator) {
            Ok(value) if value < 1 << 7 => push_bits(&mut bits, value, 8),
            Ok(value) if value < 1 << 14 => {
                bits.push_str("10");
                push_bits(&mut bits, value, 14);
            }
            Ok(value) if value < 1_000_000 => {
                bits.push_str("110");
                push_bits(&mut bits, value, 21);
            }
            _ => return Err(InvalidOption::Eci(designator).into()),
        }
        let designator = u32::try_from(designator).ok();
        Ok(Self {
            mode: Mode::Eci,
            character_count: 0,
            bits,
            eci_designator: designator,
        })
    }

    fn new(mode: Mode, character_count: usize, bits: String) -> Self {
        Self {
            mode,
            character_count,
            bits,
            eci_designator: None,
        }
    }

    /// Whether every byte is a digit.
    pub fn is_numeric(text: &[u8]) -> bool {
        text.iter().all(u8::is_ascii_digit)
    }

    /// Whether every byte is in the alphanumeric set.
    pub fn is_alphanumeric(text: &[u8]) -> bool {
        text.iter().all(|&byte| alphanumeric_index(byte).is_some())
    }

    /// The mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The character count (bytes in byte mode, 0 for ECI).
    pub fn character_count(&self) -> usize {
        self.character_count
    }

    /// The data bits as `'0'`/`'1'` characters.
    pub fn bits(&self) -> &str {
        &self.bits
    }

    /// The ECI designator of an ECI segment.
    pub fn eci_designator(&self) -> Option<u32> {
        self.eci_designator
    }

    /// Mode indicator + count + data bits at `version`; `None` when the count overflows the
    /// count indicator.
    pub fn bit_length(&self, version: u8) -> Option<usize> {
        let count_bits = self.mode.char_count_bits(version);
        if self.mode != Mode::Eci && self.character_count >= 1 << count_bits {
            return None;
        }
        Some(4 + count_bits + self.bits.len())
    }

    /// The total bit length of `segments`; `None` when a count overflows.
    pub fn total_bits(segments: &[Self], version: u8) -> Option<usize> {
        segments.iter().map(|segment| segment.bit_length(version)).sum()
    }
}

const BYTE_COST: usize = 48;
const ALPHANUMERIC_COST: usize = 33;
const NUMERIC_COST: usize = 20;
const KANJI_COST: usize = 78;

impl Segment {
    /// Splits `data` into segments as the encoder does at `version` (the `Segmenter` of the PHP
    /// twin).
    ///
    /// # Errors
    ///
    /// [`QrError::UnencodableCharacter`] when a single forced mode can't carry the data.
    pub fn split(data: &[u8], strategy: Segmentation, version: u8, kanji: bool) -> Result<Vec<Self>, QrError> {
        segment(data, strategy, version, kanji)
    }
}

/// Splits `data` into segments with `strategy` for `version`'s count-field group.
pub fn segment(data: &[u8], strategy: Segmentation, version: u8, kanji: bool) -> Result<Vec<Segment>, QrError> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    Ok(match strategy {
        Segmentation::Byte => vec![Segment::bytes(data)],
        Segmentation::Single => vec![single(data, kanji)?],
        Segmentation::Optimal => optimal(data, version, kanji)?,
    })
}

/// One segment in the tightest mode covering the whole input.
pub fn single(data: &[u8], kanji: bool) -> Result<Segment, QrError> {
    if Segment::is_numeric(data) {
        return Segment::numeric(data);
    }
    if Segment::is_alphanumeric(data) {
        return Segment::alphanumeric(data);
    }
    if kanji
        && let Ok(text) = std::str::from_utf8(data)
        && text.chars().all(|character| charsets::kanji_value(character).is_some())
    {
        return Segment::kanji(text);
    }
    Ok(Segment::bytes(data))
}

/// The shortest segmentation (a shortest-path programme over characters × modes, in sixths of
/// a bit).
pub fn optimal(data: &[u8], version: u8, kanji: bool) -> Result<Vec<Segment>, QrError> {
    let Ok(text) = std::str::from_utf8(data) else {
        return Ok(vec![Segment::bytes(data)]);
    };
    let characters: Vec<&str> = text
        .char_indices()
        .map(|(start, character)| &text[start..start + character.len_utf8()])
        .collect();
    let modes = modes_for(&characters, version, kanji);
    let mut segments = Vec::new();
    let mut start = 0;
    for i in 1..=characters.len() {
        if i == characters.len() || modes.get(i) != modes.get(start) {
            let chunk: String = characters[start..i].concat();
            segments.push(match modes.get(start) {
                Some(Mode::Numeric) => Segment::numeric(chunk.as_bytes())?,
                Some(Mode::Alphanumeric) => Segment::alphanumeric(chunk.as_bytes())?,
                Some(Mode::Kanji) => Segment::kanji(&chunk)?,
                _ => Segment::bytes(chunk.as_bytes()),
            });
            start = i;
        }
    }
    Ok(segments)
}

fn available_modes(kanji: bool) -> &'static [Mode] {
    if kanji {
        &[Mode::Byte, Mode::Alphanumeric, Mode::Numeric, Mode::Kanji]
    } else {
        &[Mode::Byte, Mode::Alphanumeric, Mode::Numeric]
    }
}

fn character_cost(mode: Mode, character: &str) -> Option<usize> {
    match mode {
        Mode::Byte => Some(BYTE_COST * character.len()),
        Mode::Alphanumeric => Segment::is_alphanumeric(character.as_bytes()).then_some(ALPHANUMERIC_COST),
        Mode::Numeric => Segment::is_numeric(character.as_bytes()).then_some(NUMERIC_COST),
        Mode::Kanji => character
            .chars()
            .next()
            .and_then(charsets::kanji_value)
            .map(|_| KANJI_COST),
        Mode::Eci => None,
    }
}

fn modes_for(characters: &[&str], version: u8, kanji: bool) -> Vec<Mode> {
    let available = available_modes(kanji);
    let head: Vec<usize> = available
        .iter()
        .map(|mode| (4 + mode.char_count_bits(version)) * 6)
        .collect();
    let mut previous: Vec<Option<usize>> = head.iter().copied().map(Some).collect();
    let mut trail: Vec<Vec<Option<usize>>> = Vec::with_capacity(characters.len());
    for character in characters {
        let mut costs: Vec<Option<usize>> = vec![None; available.len()];
        let mut step: Vec<Option<usize>> = vec![None; available.len()];
        // PHP iterates `$costs` in insertion order: the stay-in-mode entries first, in mode
        // order, then switch targets that weren't set yet, appended as they appear.
        let mut order: Vec<usize> = Vec::with_capacity(available.len());
        for (index, mode) in available.iter().enumerate() {
            if let (Some(cost), Some(before)) = (character_cost(*mode, character), previous[index]) {
                costs[index] = Some(before + cost);
                step[index] = Some(index);
                order.push(index);
            }
        }
        // PHP's by-value `foreach` walks a snapshot of `$costs` taken when each inner loop
        // starts; the comparison and the trail read the live values.
        for (to, head_cost) in head.iter().enumerate() {
            let snapshot: Vec<(usize, Option<usize>)> = order.iter().map(|&from| (from, costs[from])).collect();
            for (from, from_cost) in snapshot {
                let Some(from_cost) = from_cost else { continue };
                let switched = from_cost.div_ceil(6) * 6 + head_cost;
                if costs[to].is_none_or(|current| switched < current) {
                    if costs[to].is_none() {
                        order.push(to);
                    }
                    costs[to] = Some(switched);
                    step[to] = step[from];
                }
            }
        }
        previous = costs;
        trail.push(step);
    }
    let mut current = cheapest(&previous);
    let mut result = vec![Mode::Byte; characters.len()];
    for i in (0..characters.len()).rev() {
        current = trail[i][current].unwrap_or(0);
        result[i] = available[current];
    }
    result
}

fn cheapest(costs: &[Option<usize>]) -> usize {
    let mut best = 0;
    let mut best_cost = usize::MAX;
    for (index, cost) in costs.iter().enumerate() {
        if let Some(cost) = cost
            && *cost < best_cost
        {
            best = index;
            best_cost = *cost;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_encode_like_the_standard() {
        let numeric = Segment::numeric(b"01234567").unwrap_or_else(|_| Segment::bytes(b""));
        assert_eq!(numeric.bits(), "000000110001010110011000011");
        let alphanumeric = Segment::alphanumeric(b"AC-42").unwrap_or_else(|_| Segment::bytes(b""));
        assert_eq!(alphanumeric.bits(), "0011100111011100111001000010");
        assert!(matches!(
            Segment::numeric(b"12a"),
            Err(QrError::UnencodableCharacter { position: 2, .. })
        ));
        assert!(Segment::eci(-1).is_err());
        assert!(Segment::eci(1_000_000).is_err());
    }
}
