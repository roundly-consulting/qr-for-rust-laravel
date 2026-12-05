//! Capacity tables, BCH codes, GF(2^8) arithmetic, Reed-Solomon and block interleaving
//! (ISO/IEC 18004:2015 §7.5–§7.10). Ports of the PHP twin's `Capacity`, `Bch`, `GaloisField`,
//! `ReedSolomon` and `Interleaver`.

use std::sync::LazyLock;

use crate::enums::ErrorCorrection;

/// The smallest version.
pub const MIN_VERSION: u8 = 1;
/// The largest version.
pub const MAX_VERSION: u8 = 40;

const ECC_CODEWORDS_PER_BLOCK: [[u8; 41]; 4] = [
    [
        0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];

const NUM_BLOCKS: [[u8; 41]; 4] = [
    [
        0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18,
        19, 19, 20, 21, 22, 24, 25,
    ],
    [
        0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29,
        31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40,
        43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45,
        48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

fn column(version: u8) -> usize {
    usize::from(version.clamp(MIN_VERSION, MAX_VERSION))
}

/// The side of a symbol, in modules.
pub const fn size(version: u8) -> usize {
    version as usize * 4 + 17
}

/// Error-correction codewords per block.
pub fn ecc_codewords_per_block(version: u8, ecc: ErrorCorrection) -> usize {
    usize::from(ECC_CODEWORDS_PER_BLOCK[ecc.ordinal()][column(version)])
}

/// The number of error-correction blocks.
pub fn num_blocks(version: u8, ecc: ErrorCorrection) -> usize {
    usize::from(NUM_BLOCKS[ecc.ordinal()][column(version)])
}

/// Modules for data and error-correction codewords, remainder bits included.
pub fn raw_data_modules(version: u8) -> usize {
    let version = column(version);
    let mut modules = (16 * version + 128) * version + 64;
    if version >= 2 {
        let alignment = version / 7 + 2;
        modules -= (25 * alignment - 10) * alignment - 55;
        if version >= 7 {
            modules -= 36;
        }
    }
    modules
}

/// All codewords of a symbol.
pub fn total_codewords(version: u8) -> usize {
    raw_data_modules(version) / 8
}

/// Data codewords at a level.
pub fn data_codewords(version: u8, ecc: ErrorCorrection) -> usize {
    total_codewords(version) - ecc_codewords_per_block(version, ecc) * num_blocks(version, ecc)
}

/// Data bits at a level.
pub fn data_bits(version: u8, ecc: ErrorCorrection) -> usize {
    data_codewords(version, ecc) * 8
}

/// The format information generator x^10 + x^8 + x^5 + x^4 + x^2 + x + 1.
const FORMAT_GENERATOR: u32 = 0x537;
/// The mask that keeps the format information from being all zero.
const FORMAT_MASK: u32 = 0x5412;
/// The version information generator.
const VERSION_GENERATOR: u32 = 0x1F25;

/// The 15-bit masked format information.
pub fn format_bits(ecc: ErrorCorrection, mask: u8) -> u32 {
    let data = (ecc.format_bits() << 3) | u32::from(mask & 7);
    ((data << 10) | remainder(data, 10, FORMAT_GENERATOR)) ^ FORMAT_MASK
}

/// The 18-bit version information (versions 7–40).
pub fn version_bits(version: u8) -> u32 {
    let version = u32::from(version);
    (version << 12) | remainder(version, 12, VERSION_GENERATOR)
}

/// The number of differing bits.
pub fn hamming_distance(a: u32, b: u32) -> u32 {
    (a ^ b).count_ones()
}

fn remainder(data: u32, degree: u32, generator: u32) -> u32 {
    let mut remainder = u64::from(data) << degree;
    for bit in (degree..=31).rev() {
        if (remainder >> bit) & 1 == 1 {
            remainder ^= u64::from(generator) << (bit - degree);
        }
    }
    u32::try_from(remainder & 0xFFFF_FFFF).unwrap_or_default()
}

struct Field {
    exp: [u8; 512],
    log: [u8; 256],
}

static FIELD: LazyLock<Field> = LazyLock::new(|| {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut value: u16 = 1;
    for i in 0..255u16 {
        exp[usize::from(i)] = u8::try_from(value).unwrap_or_default();
        log[usize::from(value)] = u8::try_from(i).unwrap_or_default();
        value <<= 1;
        if value & 0x100 != 0 {
            value ^= 0x11D;
        }
    }
    for i in 255..512 {
        exp[i] = exp[i - 255];
    }
    Field { exp, log }
});

/// α^power in GF(2^8).
pub fn gf_exp(power: usize) -> u8 {
    FIELD.exp[power % 255]
}

/// a · b in GF(2^8).
pub fn gf_multiply(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    FIELD.exp[usize::from(FIELD.log[usize::from(a)]) + usize::from(FIELD.log[usize::from(b)])]
}

/// The generator polynomial of `degree`, highest degree first, leading 1 omitted.
pub fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    for i in 0..degree {
        let root = gf_exp(i);
        let mut next = vec![0u8; poly.len() + 1];
        for (j, &coefficient) in poly.iter().enumerate() {
            next[j] ^= coefficient;
            next[j + 1] ^= gf_multiply(coefficient, root);
        }
        poly = next;
    }
    poly.split_off(1)
}

/// The `degree` error-correction codewords of `data`.
pub fn rs_remainder(data: &[u8], degree: usize) -> Vec<u8> {
    let generator = rs_generator(degree);
    let mut remainder = vec![0u8; degree];
    for &codeword in data {
        let factor = codeword ^ remainder.first().copied().unwrap_or_default();
        remainder.rotate_left(1);
        if let Some(last) = remainder.last_mut() {
            *last = 0;
        }
        if factor == 0 {
            continue;
        }
        for (slot, &coefficient) in remainder.iter_mut().zip(&generator) {
            *slot ^= gf_multiply(coefficient, factor);
        }
    }
    remainder
}

/// Whether every syndrome of `block` (data then ECC) is zero.
pub fn rs_is_valid(block: &[u8], degree: usize) -> bool {
    (0..degree).all(|i| {
        let root = gf_exp(i);
        block
            .iter()
            .fold(0u8, |sum, &codeword| gf_multiply(sum, root) ^ codeword)
            == 0
    })
}

/// One error-correction block.
#[derive(Debug, Clone)]
pub struct CodewordBlock {
    /// The data codewords.
    pub data: Vec<u8>,
    /// Their Reed-Solomon codewords.
    pub ecc: Vec<u8>,
}

fn short_blocks(version: u8, ecc: ErrorCorrection) -> usize {
    let blocks = num_blocks(version, ecc);
    blocks - total_codewords(version) % blocks
}

fn short_block_data_length(version: u8, ecc: ErrorCorrection) -> usize {
    total_codewords(version) / num_blocks(version, ecc) - ecc_codewords_per_block(version, ecc)
}

/// Splits data codewords into blocks with their ECC: short blocks first.
pub fn split(data: &[u8], version: u8, ecc: ErrorCorrection) -> Vec<CodewordBlock> {
    let ecc_length = ecc_codewords_per_block(version, ecc);
    let short = short_blocks(version, ecc);
    let short_data = short_block_data_length(version, ecc);
    let mut offset = 0;
    (0..num_blocks(version, ecc))
        .map(|block| {
            let length = short_data + usize::from(block >= short);
            let end = (offset + length).min(data.len());
            let block_data = data.get(offset.min(end)..end).unwrap_or_default().to_vec();
            offset += length;
            let ecc_words = rs_remainder(&block_data, ecc_length);
            CodewordBlock {
                data: block_data,
                ecc: ecc_words,
            }
        })
        .collect()
}

/// The final codeword sequence: data codewords interleaved, then ECC codewords interleaved.
pub fn interleave(data: &[u8], version: u8, ecc: ErrorCorrection) -> Vec<u8> {
    let blocks = split(data, version, ecc);
    let longest = blocks.last().map_or(0, |block| block.data.len());
    let mut result = Vec::with_capacity(total_codewords(version));
    for i in 0..longest {
        result.extend(blocks.iter().filter_map(|block| block.data.get(i)));
    }
    for i in 0..ecc_codewords_per_block(version, ecc) {
        result.extend(blocks.iter().filter_map(|block| block.ecc.get(i)));
    }
    result
}

/// The blocks of an interleaved sequence, in block order; `None` when it is too short.
pub fn deinterleave(codewords: &[u8], version: u8, ecc: ErrorCorrection) -> Option<Vec<CodewordBlock>> {
    let blocks = num_blocks(version, ecc);
    let ecc_length = ecc_codewords_per_block(version, ecc);
    let short = short_blocks(version, ecc);
    let short_data = short_block_data_length(version, ecc);
    let mut data = vec![Vec::new(); blocks];
    let mut ecc_words = vec![Vec::new(); blocks];
    let mut words = codewords.iter().copied();
    for i in 0..=short_data {
        for (b, block) in data.iter_mut().enumerate() {
            if i < short_data || b >= short {
                block.push(words.next()?);
            }
        }
    }
    for _ in 0..ecc_length {
        for block in &mut ecc_words {
            block.push(words.next()?);
        }
    }
    Some(
        data.into_iter()
            .zip(ecc_words)
            .map(|(data, ecc)| CodewordBlock { data, ecc })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_matches_the_standard() {
        assert_eq!(size(1), 21);
        assert_eq!(size(40), 177);
        assert_eq!(data_codewords(1, ErrorCorrection::Low), 19);
        assert_eq!(data_codewords(40, ErrorCorrection::High), 1276);
        assert_eq!(total_codewords(40), 3706);
    }

    #[test]
    fn bch_codes_match_the_standard() {
        assert_eq!(format_bits(ErrorCorrection::Medium, 5), 0x40CE);
        assert_eq!(version_bits(7), 0x07C94);
        assert_eq!(hamming_distance(0b1011, 0b0001), 2);
    }

    #[test]
    fn reed_solomon_round_trips() {
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        let ecc = rs_remainder(&data, 10);
        assert_eq!(ecc, [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
        let mut block = data.to_vec();
        block.extend(&ecc);
        assert!(rs_is_valid(&block, 10));
        block[0] ^= 1;
        assert!(!rs_is_valid(&block, 10));
    }

    #[test]
    fn interleaving_round_trips() {
        let data: Vec<u8> = (0..=255u8)
            .cycle()
            .take(data_codewords(5, ErrorCorrection::Quartile))
            .collect();
        let sequence = interleave(&data, 5, ErrorCorrection::Quartile);
        let blocks = deinterleave(&sequence, 5, ErrorCorrection::Quartile).unwrap_or_default();
        let joined: Vec<u8> = blocks.iter().flat_map(|block| block.data.clone()).collect();
        assert_eq!(joined, data);
        assert!(deinterleave(&sequence[..10], 5, ErrorCorrection::Quartile).is_none());
    }
}
