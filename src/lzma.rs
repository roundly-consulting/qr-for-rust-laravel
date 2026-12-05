//! Raw LZMA1 (lc=3, lp=0, pb=2, 128 KiB dictionary) as PAY by square uses it: the PHP twin's
//! deterministic encoder (greedy with a one-step lazy check, end-of-payload marker always
//! written), so both produce the same bytes, and a strict decoder for streams of known length.

use crate::error::{BySquareDecode, QrError};

const POS_BITS_MAX: usize = 4;
const PROB_INIT: u32 = 1024;
const MATCH_MIN_LEN: usize = 2;
const MATCH_MAX_LEN: usize = 273;
const END_POS_MODEL_INDEX: u32 = 14;
const NUM_LEN_TO_POS_STATES: usize = 4;
const ALIGN_BITS: u32 = 4;
const END_MARKER_DISTANCE: u64 = 0xFFFF_FFFF;

const IS_MATCH: usize = 0;
const IS_REP: usize = 192;
const IS_REP_G0: usize = 204;
const IS_REP_G1: usize = 216;
const IS_REP_G2: usize = 228;
const IS_REP0_LONG: usize = 240;
const POS_SLOT: usize = 432;
const POS_SPECIAL: usize = 688;
const ALIGN: usize = 803;
const LEN: usize = 819;
const REP_LEN: usize = 1333;
const LITERAL: usize = 1847;
const LEN_CHOICE: usize = 0;
const LEN_CHOICE2: usize = 1;
const LEN_LOW: usize = 2;
const LEN_MID: usize = 130;
const LEN_HIGH: usize = 258;

const LC: usize = 3;
const LP: usize = 0;
const PB: usize = 2;
const DICTIONARY_SIZE: u64 = 1 << 17;

/// The match finder's chain depth.
const CHAIN_DEPTH: usize = 32;

const TOP: u64 = 1 << 24;

fn probabilities() -> Vec<u32> {
    vec![PROB_INIT; LITERAL + (0x300 << (LC + LP))]
}

const fn after_literal(state: usize) -> usize {
    if state < 4 {
        0
    } else if state < 10 {
        state - 3
    } else {
        state - 6
    }
}

const fn after_match(state: usize) -> usize {
    if state < 7 { 7 } else { 10 }
}

const fn after_rep(state: usize) -> usize {
    if state < 7 { 8 } else { 11 }
}

const fn after_short_rep(state: usize) -> usize {
    if state < 7 { 9 } else { 11 }
}

/// The distance slot: the distance itself below 4, otherwise twice the index of its highest
/// set bit plus the bit below it.
fn position_slot(distance: u64) -> u32 {
    if distance < 4 {
        return u32::try_from(distance).unwrap_or(0);
    }
    let bits = distance.ilog2();
    2 * bits + u32::try_from((distance >> (bits - 1)) & 1).unwrap_or(0)
}

fn literal_offset(position: usize, previous: u8) -> usize {
    let state = ((position & ((1 << LP) - 1)) << LC) + (usize::from(previous) >> (8 - LC));
    LITERAL + 0x300 * state
}

/// The corrupt-stream error.
fn corrupt(problem: &'static str) -> QrError {
    BySquareDecode::Lzma(problem).into()
}

struct RangeEncoder {
    low: u64,
    range: u64,
    cache: u8,
    cache_size: u64,
    output: Vec<u8>,
}

impl RangeEncoder {
    fn new() -> Self {
        Self {
            low: 0,
            range: 0xFFFF_FFFF,
            cache: 0,
            cache_size: 1,
            output: Vec::new(),
        }
    }

    fn bit(&mut self, probabilities: &mut [u32], index: usize, bit: u32) {
        let probability = probabilities[index];
        let bound = (self.range >> 11) * u64::from(probability);
        if bit == 0 {
            self.range = bound;
            probabilities[index] = probability + ((2048 - probability) >> 5);
        } else {
            self.low += bound;
            self.range -= bound;
            probabilities[index] = probability - (probability >> 5);
        }
        while self.range < TOP {
            self.range = (self.range << 8) & 0xFFFF_FFFF;
            self.shift_low();
        }
    }

    fn bit_tree(&mut self, probabilities: &mut [u32], offset: usize, bits: u32, symbol: u64) {
        let mut m = 1usize;
        for i in (0..bits).rev() {
            let bit = u32::try_from((symbol >> i) & 1).unwrap_or(0);
            self.bit(probabilities, offset + m, bit);
            m = (m << 1) | bit as usize;
        }
    }

    fn reverse_bit_tree(&mut self, probabilities: &mut [u32], offset: usize, bits: u32, mut symbol: u64) {
        let mut m = 1usize;
        for _ in 0..bits {
            let bit = u32::try_from(symbol & 1).unwrap_or(0);
            symbol >>= 1;
            self.bit(probabilities, offset + m, bit);
            m = (m << 1) | bit as usize;
        }
    }

    fn direct_bits(&mut self, value: u64, bits: u32) {
        for i in (0..bits).rev() {
            self.range >>= 1;
            if (value >> i) & 1 == 1 {
                self.low += self.range;
            }
            while self.range < TOP {
                self.range = (self.range << 8) & 0xFFFF_FFFF;
                self.shift_low();
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift_low();
        }
        self.output
    }

    #[allow(clippy::cast_possible_truncation)] // the masked values fit a byte
    fn shift_low(&mut self) {
        if (self.low & 0xFFFF_FFFF) < 0xFF00_0000 || self.low > 0xFFFF_FFFF {
            let carry = u8::from(self.low > 0xFFFF_FFFF);
            let mut byte = self.cache;
            loop {
                self.output.push(byte.wrapping_add(carry));
                byte = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 {
                    break;
                }
            }
            self.cache = ((self.low >> 24) & 0xFF) as u8;
        }
        self.cache_size += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }
}

/// A hash-chain match finder over the whole input: a 3-byte hash heads a chain of earlier
/// positions, walked to a fixed depth.
struct MatchFinder<'a> {
    data: &'a [u8],
    head: std::collections::HashMap<u32, usize>,
    previous: Vec<Option<usize>>,
    inserted: usize,
}

impl<'a> MatchFinder<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            head: std::collections::HashMap::new(),
            previous: vec![None; data.len()],
            inserted: 0,
        }
    }

    /// The longest match at `position` (length, 0-based distance), the nearest on ties.
    fn longest(&mut self, position: usize) -> (usize, u64) {
        self.insert_up_to(position);
        let limit = MATCH_MAX_LEN.min(self.data.len() - position);
        if limit < MATCH_MIN_LEN {
            return (0, 0);
        }
        let (mut best_length, mut best_distance) = (0, 0u64);
        // Two-byte matches only pay off when close; look back a short window for them.
        for candidate in (position.saturating_sub(128)..position).rev() {
            if self.data[candidate] == self.data[position] && self.data[candidate + 1] == self.data[position + 1] {
                best_length = 2;
                best_distance = (position - candidate - 1) as u64;
                break;
            }
        }
        if limit >= 3 {
            let mut candidate = self.head.get(&self.hash(position)).copied();
            let mut depth = 0;
            while let Some(source) = candidate {
                if depth >= CHAIN_DEPTH {
                    break;
                }
                let distance = (position - source - 1) as u64;
                if distance >= DICTIONARY_SIZE {
                    break;
                }
                let length = self.match_length(source, position, limit);
                if length > best_length {
                    best_length = length;
                    best_distance = distance;
                    if length == limit {
                        break;
                    }
                }
                candidate = self.previous[source];
                depth += 1;
            }
        }
        (best_length, best_distance)
    }

    /// How many bytes at `position` repeat the bytes `distance + 1` back.
    fn length_at(&self, position: usize, distance: u64) -> usize {
        let Some(source) = usize::try_from(distance)
            .ok()
            .and_then(|distance| position.checked_sub(distance + 1))
        else {
            return 0;
        };
        self.match_length(source, position, MATCH_MAX_LEN.min(self.data.len() - position))
    }

    fn match_length(&self, source: usize, position: usize, limit: usize) -> usize {
        let mut length = 0;
        while length < limit && self.data[source + length] == self.data[position + length] {
            length += 1;
        }
        length
    }

    fn insert_up_to(&mut self, position: usize) {
        while self.inserted < position {
            if self.inserted + 3 <= self.data.len() {
                let hash = self.hash(self.inserted);
                self.previous[self.inserted] = self.head.get(&hash).copied();
                self.head.insert(hash, self.inserted);
            }
            self.inserted += 1;
        }
    }

    fn hash(&self, position: usize) -> u32 {
        (u32::from(self.data[position]) << 16)
            | (u32::from(self.data[position + 1]) << 8)
            | u32::from(self.data[position + 2])
    }
}

struct Encoder<'a> {
    data: &'a [u8],
    p: Vec<u32>,
    range: RangeEncoder,
    state: usize,
    reps: [u64; 4],
}

/// Encodes `data` as a raw LZMA1 stream with the end-of-payload marker.
pub(crate) fn encode(data: &[u8]) -> Vec<u8> {
    let mut encoder = Encoder {
        data,
        p: probabilities(),
        range: RangeEncoder::new(),
        state: 0,
        reps: [0; 4],
    };
    let mut finder = MatchFinder::new(data);
    let mut position = 0;
    while position < data.len() {
        position += encoder.step(&mut finder, position);
    }
    encoder.encode_match(position, END_MARKER_DISTANCE, MATCH_MIN_LEN);
    encoder.range.finish()
}

#[allow(clippy::cast_possible_truncation)] // distances are below the input length here
impl Encoder<'_> {
    fn step(&mut self, finder: &mut MatchFinder<'_>, position: usize) -> usize {
        if position == 0 {
            self.encode_literal(position);
            return 1;
        }
        let (rep_length, rep_index) = self.longest_rep(finder, position);
        let (match_length, match_distance) = finder.longest(position);
        if rep_length >= MATCH_MIN_LEN && rep_length + 1 >= match_length {
            self.encode_rep(position, rep_index, rep_length);
            return rep_length;
        }
        let mut worth_matching = match_length >= 3 || (match_length == 2 && match_distance < 128);
        if worth_matching && position + 1 < self.data.len() {
            let (next_length, _) = finder.longest(position + 1);
            if next_length > match_length {
                worth_matching = false;
            }
        }
        if worth_matching {
            self.encode_match(position, match_distance, match_length);
            return match_length;
        }
        if self.data[position] == self.data[position - self.reps[0] as usize - 1] {
            self.encode_short_rep(position);
            return 1;
        }
        self.encode_literal(position);
        1
    }

    fn longest_rep(&self, finder: &MatchFinder<'_>, position: usize) -> (usize, usize) {
        let mut best = (0, 0);
        for (index, &distance) in self.reps.iter().enumerate() {
            if distance < position as u64 {
                let length = finder.length_at(position, distance);
                if length > best.0 {
                    best = (length, index);
                }
            }
        }
        best
    }

    fn is_match(&mut self, position: usize, bit: u32) -> usize {
        let pos_state = position & ((1 << PB) - 1);
        self.range
            .bit(&mut self.p, IS_MATCH + (self.state << POS_BITS_MAX) + pos_state, bit);
        pos_state
    }

    fn encode_literal(&mut self, position: usize) {
        self.is_match(position, 0);
        let previous = if position > 0 { self.data[position - 1] } else { 0 };
        let offset = literal_offset(position, previous);
        let byte = u32::from(self.data[position]);
        let mut symbol = 1usize;
        if self.state >= 7 {
            let match_byte = u32::from(self.data[position - self.reps[0] as usize - 1]);
            let mut matched = true;
            for i in (0..8).rev() {
                let bit = (byte >> i) & 1;
                if matched {
                    let match_bit = (match_byte >> i) & 1;
                    self.range
                        .bit(&mut self.p, offset + ((1 + match_bit as usize) << 8) + symbol, bit);
                    matched = match_bit == bit;
                } else {
                    self.range.bit(&mut self.p, offset + symbol, bit);
                }
                symbol = (symbol << 1) | bit as usize;
            }
        } else {
            for i in (0..8).rev() {
                let bit = (byte >> i) & 1;
                self.range.bit(&mut self.p, offset + symbol, bit);
                symbol = (symbol << 1) | bit as usize;
            }
        }
        self.state = after_literal(self.state);
    }

    fn encode_match(&mut self, position: usize, distance: u64, length: usize) {
        let pos_state = self.is_match(position, 1);
        self.range.bit(&mut self.p, IS_REP + self.state, 0);
        self.encode_length(LEN, length - MATCH_MIN_LEN, pos_state);
        self.encode_distance(distance, length - MATCH_MIN_LEN);
        self.reps = [distance, self.reps[0], self.reps[1], self.reps[2]];
        self.state = after_match(self.state);
    }

    fn encode_rep(&mut self, position: usize, index: usize, length: usize) {
        let pos_state = self.is_match(position, 1);
        self.range.bit(&mut self.p, IS_REP + self.state, 1);
        if index == 0 {
            self.range.bit(&mut self.p, IS_REP_G0 + self.state, 0);
            self.range
                .bit(&mut self.p, IS_REP0_LONG + (self.state << POS_BITS_MAX) + pos_state, 1);
        } else {
            self.range.bit(&mut self.p, IS_REP_G0 + self.state, 1);
            self.range
                .bit(&mut self.p, IS_REP_G1 + self.state, u32::from(index != 1));
            if index > 1 {
                self.range
                    .bit(&mut self.p, IS_REP_G2 + self.state, u32::from(index != 2));
            }
            let distance = self.reps[index];
            // Move the used distance to the front, shifting the ones before it back.
            for i in (1..=index).rev() {
                self.reps[i] = self.reps[i - 1];
            }
            self.reps[0] = distance;
        }
        self.encode_length(REP_LEN, length - MATCH_MIN_LEN, pos_state);
        self.state = after_rep(self.state);
    }

    fn encode_short_rep(&mut self, position: usize) {
        let pos_state = self.is_match(position, 1);
        self.range.bit(&mut self.p, IS_REP + self.state, 1);
        self.range.bit(&mut self.p, IS_REP_G0 + self.state, 0);
        self.range
            .bit(&mut self.p, IS_REP0_LONG + (self.state << POS_BITS_MAX) + pos_state, 0);
        self.state = after_short_rep(self.state);
    }

    fn encode_length(&mut self, base: usize, length: usize, pos_state: usize) {
        if length < 8 {
            self.range.bit(&mut self.p, base + LEN_CHOICE, 0);
            self.range
                .bit_tree(&mut self.p, base + LEN_LOW + (pos_state << 3), 3, length as u64);
            return;
        }
        self.range.bit(&mut self.p, base + LEN_CHOICE, 1);
        if length < 16 {
            self.range.bit(&mut self.p, base + LEN_CHOICE2, 0);
            self.range
                .bit_tree(&mut self.p, base + LEN_MID + (pos_state << 3), 3, (length - 8) as u64);
            return;
        }
        self.range.bit(&mut self.p, base + LEN_CHOICE2, 1);
        self.range
            .bit_tree(&mut self.p, base + LEN_HIGH, 8, (length - 16) as u64);
    }

    fn encode_distance(&mut self, distance: u64, length: usize) {
        let len_state = length.min(NUM_LEN_TO_POS_STATES - 1);
        let slot = position_slot(distance);
        self.range
            .bit_tree(&mut self.p, POS_SLOT + (len_state << 6), 6, u64::from(slot));
        if slot < 4 {
            return;
        }
        let footer_bits = (slot >> 1) - 1;
        let base = u64::from(2 | (slot & 1)) << footer_bits;
        let reduced = distance - base;
        if slot < END_POS_MODEL_INDEX {
            let offset = POS_SPECIAL + base as usize - slot as usize;
            self.range.reverse_bit_tree(&mut self.p, offset, footer_bits, reduced);
            return;
        }
        self.range.direct_bits(reduced >> ALIGN_BITS, footer_bits - ALIGN_BITS);
        self.range
            .reverse_bit_tree(&mut self.p, ALIGN, ALIGN_BITS, reduced & ((1 << ALIGN_BITS) - 1));
    }
}

struct RangeDecoder<'a> {
    input: &'a [u8],
    range: u64,
    code: u64,
    position: usize,
}

impl<'a> RangeDecoder<'a> {
    fn new(input: &'a [u8]) -> Result<Self, QrError> {
        if input.len() < 5 || input[0] != 0 {
            return Err(corrupt("the range coder header is invalid"));
        }
        let code = input[1..5]
            .iter()
            .fold(0u64, |code, &byte| (code << 8) | u64::from(byte));
        if code == 0xFFFF_FFFF {
            return Err(corrupt("the range coder header is invalid"));
        }
        Ok(Self {
            input,
            range: 0xFFFF_FFFF,
            code,
            position: 5,
        })
    }

    fn bit(&mut self, probabilities: &mut [u32], index: usize) -> Result<usize, QrError> {
        let probability = probabilities[index];
        let bound = (self.range >> 11) * u64::from(probability);
        let bit = if self.code < bound {
            self.range = bound;
            probabilities[index] = probability + ((2048 - probability) >> 5);
            0
        } else {
            self.code -= bound;
            self.range -= bound;
            probabilities[index] = probability - (probability >> 5);
            1
        };
        self.normalize()?;
        Ok(bit)
    }

    fn bit_tree(&mut self, probabilities: &mut [u32], offset: usize, bits: u32) -> Result<usize, QrError> {
        let mut m = 1usize;
        for _ in 0..bits {
            m = (m << 1) + self.bit(probabilities, offset + m)?;
        }
        Ok(m - (1 << bits))
    }

    fn reverse_bit_tree(&mut self, probabilities: &mut [u32], offset: usize, bits: u32) -> Result<u64, QrError> {
        let mut m = 1usize;
        let mut symbol = 0u64;
        for i in 0..bits {
            let bit = self.bit(probabilities, offset + m)?;
            m = (m << 1) + bit;
            symbol |= (bit as u64) << i;
        }
        Ok(symbol)
    }

    fn direct_bits(&mut self, bits: u32) -> Result<u64, QrError> {
        let mut result = 0u64;
        for _ in 0..bits {
            self.range >>= 1;
            let mut bit = 0;
            if self.code >= self.range {
                self.code -= self.range;
                bit = 1;
            }
            result = (result << 1) | bit;
            self.normalize()?;
        }
        Ok(result)
    }

    fn normalize(&mut self) -> Result<(), QrError> {
        if self.range >= TOP {
            return Ok(());
        }
        let Some(&byte) = self.input.get(self.position) else {
            return Err(corrupt("the input ends before the data"));
        };
        self.position += 1;
        self.range = (self.range << 8) & 0xFFFF_FFFF;
        self.code = ((self.code << 8) | u64::from(byte)) & 0xFFFF_FFFF;
        Ok(())
    }
}

/// Decodes a raw LZMA1 stream of exactly `length` uncompressed bytes. A marker before that
/// length, a distance beyond the output or the dictionary, output past the length and a
/// truncated input are refused.
#[allow(clippy::cast_possible_truncation)] // distances are checked against the output length
pub(crate) fn decode(stream: &[u8], length: usize) -> Result<Vec<u8>, QrError> {
    let mut decoder = RangeDecoder::new(stream)?;
    let mut p = probabilities();
    let mut output: Vec<u8> = Vec::with_capacity(length);
    let mut state = 0usize;
    let (mut rep0, mut rep1, mut rep2, mut rep3) = (0u64, 0u64, 0u64, 0u64);
    let pos_mask = (1 << PB) - 1;
    while output.len() < length {
        let produced = output.len();
        let pos_state = produced & pos_mask;
        if decoder.bit(&mut p, IS_MATCH + (state << POS_BITS_MAX) + pos_state)? == 0 {
            let previous = output.last().copied().unwrap_or(0);
            let offset = literal_offset(produced, previous);
            let mut symbol = 1usize;
            if state >= 7 {
                let mut match_byte = usize::from(back(&output, rep0)?);
                loop {
                    let match_bit = (match_byte >> 7) & 1;
                    match_byte <<= 1;
                    let bit = decoder.bit(&mut p, offset + ((1 + match_bit) << 8) + symbol)?;
                    symbol = (symbol << 1) | bit;
                    if match_bit != bit || symbol >= 0x100 {
                        break;
                    }
                }
            }
            while symbol < 0x100 {
                symbol = (symbol << 1) | decoder.bit(&mut p, offset + symbol)?;
            }
            output.push((symbol - 0x100) as u8);
            state = after_literal(state);
            continue;
        }
        let len = if decoder.bit(&mut p, IS_REP + state)? == 1 {
            if produced == 0 {
                return Err(corrupt("a repeated match precedes any output"));
            }
            if decoder.bit(&mut p, IS_REP_G0 + state)? == 0 {
                if decoder.bit(&mut p, IS_REP0_LONG + (state << POS_BITS_MAX) + pos_state)? == 0 {
                    state = after_short_rep(state);
                    output.push(back(&output, rep0)?);
                    continue;
                }
            } else {
                let distance;
                if decoder.bit(&mut p, IS_REP_G1 + state)? == 0 {
                    distance = rep1;
                } else {
                    if decoder.bit(&mut p, IS_REP_G2 + state)? == 0 {
                        distance = rep2;
                    } else {
                        distance = rep3;
                        rep3 = rep2;
                    }
                    rep2 = rep1;
                }
                rep1 = rep0;
                rep0 = distance;
            }
            let len = length_of(&mut decoder, &mut p, REP_LEN, pos_state)?;
            state = after_rep(state);
            len
        } else {
            (rep3, rep2, rep1) = (rep2, rep1, rep0);
            let len = length_of(&mut decoder, &mut p, LEN, pos_state)?;
            state = after_match(state);
            rep0 = distance_of(&mut decoder, &mut p, len)?;
            if rep0 == END_MARKER_DISTANCE {
                return Err(corrupt("the end marker arrives before the declared length"));
            }
            if rep0 >= produced as u64 || rep0 >= DICTIONARY_SIZE {
                return Err(corrupt("a match distance points before the start of the data"));
            }
            len
        };
        let len = len + MATCH_MIN_LEN;
        if produced + len > length {
            return Err(corrupt("a match runs past the declared length"));
        }
        // A rep distance was valid when it was decoded; the output only grew since.
        let Some(source) = usize::try_from(rep0)
            .ok()
            .and_then(|rep0| produced.checked_sub(rep0 + 1))
        else {
            return Err(corrupt("a match distance points before the start of the data"));
        };
        // Byte by byte: an overlapping match (distance < length) repeats what it copies.
        for i in 0..len {
            output.push(output[source + i]);
        }
    }
    Ok(output)
}

/// The output byte `distance + 1` back.
fn back(output: &[u8], distance: u64) -> Result<u8, QrError> {
    usize::try_from(distance)
        .ok()
        .and_then(|distance| output.len().checked_sub(distance + 1))
        .map(|index| output[index])
        .ok_or_else(|| corrupt("a match distance points before the start of the data"))
}

fn length_of(decoder: &mut RangeDecoder<'_>, p: &mut [u32], base: usize, pos_state: usize) -> Result<usize, QrError> {
    if decoder.bit(p, base + LEN_CHOICE)? == 0 {
        return decoder.bit_tree(p, base + LEN_LOW + (pos_state << 3), 3);
    }
    if decoder.bit(p, base + LEN_CHOICE2)? == 0 {
        return Ok(8 + decoder.bit_tree(p, base + LEN_MID + (pos_state << 3), 3)?);
    }
    Ok(16 + decoder.bit_tree(p, base + LEN_HIGH, 8)?)
}

#[allow(clippy::cast_possible_truncation)] // slots are below 64
fn distance_of(decoder: &mut RangeDecoder<'_>, p: &mut [u32], len: usize) -> Result<u64, QrError> {
    let len_state = len.min(NUM_LEN_TO_POS_STATES - 1);
    let slot = decoder.bit_tree(p, POS_SLOT + (len_state << 6), 6)? as u32;
    if slot < 4 {
        return Ok(u64::from(slot));
    }
    let direct_bits = (slot >> 1) - 1;
    let mut distance = u64::from(2 | (slot & 1)) << direct_bits;
    if slot < END_POS_MODEL_INDEX {
        let offset = POS_SPECIAL + distance as usize - slot as usize;
        return Ok(distance + decoder.reverse_bit_tree(p, offset, direct_bits)?);
    }
    distance += decoder.direct_bits(direct_bits - ALIGN_BITS)? << ALIGN_BITS;
    Ok(distance + decoder.reverse_bit_tree(p, ALIGN, ALIGN_BITS)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> serde_json::Value {
        let path = format!("{}/tests/goldens/contract/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn every_php_stream_is_reproduced_and_decodes_back() {
        let fixture = golden("lzma");
        let cases = fixture["cases"].as_array().unwrap();
        for case in cases {
            let input = hex(case["input"].as_str().unwrap());
            let encoded = hex(case["encoded"].as_str().unwrap());
            assert_eq!(encode(&input), encoded, "{}", case["name"]);
            assert_eq!(decode(&encoded, input.len()).unwrap(), input, "{}", case["name"]);
        }
        assert_eq!(cases.len(), 12);
    }

    #[test]
    fn round_trips() {
        let data = b"abcabcabcabcabcabc hello hello hello".repeat(20);
        assert_eq!(decode(&encode(&data), data.len()).unwrap(), data);
    }

    #[test]
    fn refuses_a_bad_header() {
        assert!(decode(&[1, 0, 0, 0, 0], 1).is_err());
        assert!(decode(&[0, 0xFF, 0xFF, 0xFF, 0xFF], 1).is_err());
        assert!(decode(&[0, 0], 1).is_err());
    }
}
