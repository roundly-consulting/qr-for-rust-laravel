//! The mbstring conversions the encoder and the EPC payload depend on, as tables generated from
//! the PHP twin (`resources/charsets.json` is the contract golden `charsets.json`, byte for
//! byte): Shift JIS kanji-mode values and the ISO-8859 single-byte charsets.
//!
//! `encoding_rs` implements the WHATWG mappings, which differ from mbstring's (NEC row 13 and
//! the IBM extensions are kanji-mode in CP932 but not in mbstring's `SJIS`), so the tables come
//! from PHP itself.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::enums::EpcCharset;

static SOURCE: &str = include_str!("../resources/charsets.json");

#[derive(Deserialize)]
struct Source {
    kanji: Vec<String>,
    iso8859: HashMap<String, Vec<Option<String>>>,
}

struct Tables {
    kanji_values: HashMap<char, u16>,
    kanji_characters: HashMap<u16, char>,
    decode: HashMap<EpcCharset, [Option<char>; 256]>,
    encode: HashMap<EpcCharset, HashMap<char, u8>>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let source: Source = serde_json::from_str(SOURCE).unwrap_or(Source {
        kanji: Vec::new(),
        iso8859: HashMap::new(),
    });
    let mut kanji_values = HashMap::new();
    let mut kanji_characters = HashMap::new();
    for line in &source.kanji {
        let mut parts = line.splitn(2, ' ');
        if let (Some(value), Some(character)) = (parts.next(), parts.next())
            && let (Ok(value), Some(character)) = (u16::from_str_radix(value, 16), character.chars().next())
        {
            kanji_values.insert(character, value);
            kanji_characters.insert(value, character);
        }
    }
    let mut decode = HashMap::new();
    let mut encode = HashMap::new();
    for charset in EpcCharset::ALL
        .iter()
        .copied()
        .filter(|charset| *charset != EpcCharset::Utf8)
    {
        let mut table = [None; 256];
        let mut reverse = HashMap::new();
        for (byte, character) in source.iso8859.get(charset.as_str()).into_iter().flatten().enumerate() {
            let character = character.as_deref().and_then(|text| text.chars().next());
            if let (Some(slot), Some(character), Ok(byte)) = (table.get_mut(byte), character, u8::try_from(byte)) {
                *slot = Some(character);
                reverse.insert(character, byte);
            }
        }
        decode.insert(charset, table);
        encode.insert(charset, reverse);
    }
    Tables {
        kanji_values,
        kanji_characters,
        decode,
        encode,
    }
});

/// The 13-bit kanji-mode value of a character (ISO/IEC 18004 §7.4.6), or `None` when it has no
/// double-byte Shift JIS form in the kanji ranges.
pub(crate) fn kanji_value(character: char) -> Option<u16> {
    TABLES.kanji_values.get(&character).copied()
}

/// The character behind a 13-bit kanji value; `?` (mbstring's substitute) for an unknown one.
pub(crate) fn kanji_character(value: u16) -> char {
    TABLES.kanji_characters.get(&value).copied().unwrap_or('?')
}

/// Encodes `text` in a single-byte charset; `Err(position)` names the first character (in
/// characters) the charset can't represent.
pub(crate) fn encode(text: &str, charset: EpcCharset) -> Result<Vec<u8>, usize> {
    let Some(table) = TABLES.encode.get(&charset) else {
        return Ok(text.as_bytes().to_vec());
    };
    text.chars()
        .enumerate()
        .map(|(position, character)| table.get(&character).copied().ok_or(position))
        .collect()
}

/// Decodes single-byte `bytes`, a byte without a character becoming `?` (mbstring's
/// substitute).
pub(crate) fn decode_lossy(bytes: &[u8], charset: EpcCharset) -> String {
    let Some(table) = TABLES.decode.get(&charset) else {
        return String::from_utf8_lossy(bytes).into_owned();
    };
    bytes
        .iter()
        .map(|&byte| table[usize::from(byte)].unwrap_or('?'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_load() {
        assert_eq!(kanji_value('点'), Some(0x0D9F));
        assert_eq!(kanji_character(0x0D9F), '点');
        assert_eq!(kanji_value('a'), None);
        assert_eq!(kanji_character(0x1FFF), '?');
        assert_eq!(encode("Žluť", EpcCharset::Iso88592), Ok(vec![0xAE, b'l', b'u', 0xBB]));
        assert_eq!(encode("a€", EpcCharset::Iso88591), Err(1));
        assert_eq!(decode_lossy(&[0xAE], EpcCharset::Iso88592), "Ž");
        assert_eq!(encode("€", EpcCharset::Utf8), Ok("€".as_bytes().to_vec()));
    }
}
