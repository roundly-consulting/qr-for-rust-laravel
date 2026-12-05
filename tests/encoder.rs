//! The encoder matches the PHP twin bit for bit: matrices, segments, charsets.

mod common;

use common::{Mismatches, attempt, golden, hex, list, outcome};
use qr_for_rust_laravel::testing::MatrixDecoder;
use qr_for_rust_laravel::{
    EciMode, EncodeOptions, Encoder, EncodingInfo, ErrorCorrection, QrError, Segment, Segmentation,
};
use serde_json::{Value, json};

fn info_json(info: &EncodingInfo) -> Value {
    json!({
        "version": info.version,
        "errorCorrection": info.error_correction.as_str(),
        "mask": info.mask,
        "segments": info.segments.iter().map(|segment| json!({
            "mode": segment.mode.key(),
            "characterCount": segment.character_count,
            "bitLength": segment.bit_length,
        })).collect::<Vec<_>>(),
        "dataBits": info.data_bits,
        "capacityBits": info.capacity_bits,
        "eciDesignator": info.eci_designator,
        "maskPenalties": info.mask_penalties,
        "errorCorrectionBoosted": info.error_correction_boosted,
    })
}

fn options(json: &Value) -> EncodeOptions {
    let version = |key: &str| u8::try_from(json[key].as_u64().unwrap_or(0)).unwrap_or(0);
    EncodeOptions {
        error_correction: ErrorCorrection::try_from_value(json["errorCorrection"].as_str().unwrap_or("")).unwrap(),
        min_version: version("minVersion"),
        max_version: version("maxVersion"),
        mask: json["mask"].as_u64().map(|mask| u8::try_from(mask).unwrap()),
        boost_error_correction: json["boost"].as_bool().unwrap(),
        eci: EciMode::try_from_value(json["eci"].as_str().unwrap_or("")).unwrap(),
        segmentation: Segmentation::try_from_value(json["segmentation"].as_str().unwrap_or("")).unwrap(),
        kanji: json["kanji"].as_bool().unwrap(),
    }
}

#[test]
fn every_matrix_matches_php() {
    let fixture = golden("matrices");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let data = hex(&case["data"]);
        let options = options(&case["options"]);
        mismatches.check(
            format!("{name} fits"),
            &case["fits"],
            &json!(Encoder.fits(&data, &options)),
        );
        let actual = match Encoder.encode(&data, &options) {
            Ok(matrix) => json!({ "info": info_json(matrix.info()), "rows": matrix.rows() }),
            Err(error) => json!({ "error": common::error_json(&error) }),
        };
        let expected = match case.get("error") {
            Some(error) => json!({ "error": error }),
            None => json!({ "info": case["info"], "rows": case["rows"] }),
        };
        mismatches.check(name, &expected, &actual);
    }
    mismatches.finish(cases.len());
}

#[test]
fn every_php_matrix_decodes_back_to_its_data() {
    let fixture = golden("matrices");
    let mut decoded = 0;
    for case in list(&fixture, "cases").iter().filter(|case| case.get("rows").is_some()) {
        let rows: Vec<&str> = list(case, "rows").iter().map(|row| row.as_str().unwrap()).collect();
        let result = MatrixDecoder::decode_rows(&rows).unwrap_or_else(|error| panic!("{}: {error}", case["name"]));
        // Kanji segments decode to UTF-8, which is what the encoder was given.
        assert_eq!(result.bytes, hex(&case["data"]), "{}", case["name"]);
        assert_eq!(
            result.version,
            u8::try_from(case["info"]["version"].as_u64().unwrap()).unwrap()
        );
        assert_eq!(
            result.mask,
            u8::try_from(case["info"]["mask"].as_u64().unwrap()).unwrap()
        );
        decoded += 1;
    }
    assert!(decoded > 100);
}

#[test]
fn every_segmentation_matches_php() {
    let fixture = golden("segments");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    for case in cases {
        let input = case["input"].as_str().unwrap();
        let version = u8::try_from(case["version"].as_u64().unwrap()).unwrap();
        let kanji = case["kanji"].as_bool().unwrap();
        let strategy = Segmentation::try_from_value(case["strategy"].as_str().unwrap()).unwrap();
        let actual = Segment::split(input.as_bytes(), strategy, version, kanji)
            .map(|segments| {
                segments
                    .iter()
                    .map(|segment| {
                        json!({
                            "mode": segment.mode().key(),
                            "characterCount": segment.character_count(),
                            "bits": segment.bits(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .map_or_else(|error| json!(error.to_string()), Value::from);
        mismatches.check(
            format!("{input:?} v{version} kanji {kanji} {strategy}"),
            &case["segments"],
            &actual,
        );
    }
    mismatches.finish(cases.len());
}

#[test]
fn direct_segments_match_php() {
    let fixture = golden("segments");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "direct");
    for case in cases {
        let input = case["input"].as_str().unwrap();
        let result: Result<Segment, QrError> = match case["mode"].as_str().unwrap() {
            "numeric" => Segment::numeric(input.as_bytes()),
            "alphanumeric" => Segment::alphanumeric(input.as_bytes()),
            "kanji" => Segment::kanji(input),
            _ => Segment::eci(input.parse().unwrap()),
        };
        let actual = attempt(result, |segment| json!(segment.bits()));
        mismatches.check(format!("{} {input}", case["mode"]), &outcome(case), &actual);
    }
    mismatches.finish(cases.len());
}

#[test]
fn the_bundled_charset_tables_are_the_php_ones() {
    let fixture = golden("charsets");
    let bundled: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/charsets.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(bundled, fixture);
}

#[test]
fn every_kanji_value_encodes_like_php() {
    let fixture = golden("charsets");
    let entries = list(&fixture, "kanji");
    for entry in entries {
        let entry = entry.as_str().unwrap();
        let (value, character) = entry.split_once(' ').unwrap();
        let segment = Segment::kanji(character).unwrap_or_else(|error| panic!("{entry}: {error}"));
        assert_eq!(
            segment.bits(),
            format!("{:013b}", u16::from_str_radix(value, 16).unwrap()),
            "{entry}"
        );
    }
    assert_eq!(entries.len(), 6879);
}

#[test]
fn a_forced_window_that_is_too_small_fails_like_php() {
    let options = EncodeOptions {
        min_version: 3,
        max_version: 2,
        ..EncodeOptions::default()
    };
    let error = Encoder.encode(b"x", &options).unwrap_err();
    assert_eq!(error.reason(), "version_range");
    assert!(!Encoder.fits(b"x", &options));
}

fn flip(rows: &mut [String], x: usize, y: usize) {
    let mut bytes = rows[y].clone().into_bytes();
    bytes[x] = if bytes[x] == b'1' { b'0' } else { b'1' };
    rows[y] = String::from_utf8(bytes).unwrap();
}

#[test]
fn the_decoder_verifies_instead_of_repairing() {
    let matrix = Encoder
        .encode(
            b"HELLO WORLD",
            &EncodeOptions {
                mask: Some(2),
                ..EncodeOptions::default()
            },
        )
        .unwrap();
    let decoded = MatrixDecoder::decode(&matrix).unwrap();
    assert_eq!(decoded.bytes, b"HELLO WORLD");
    assert_eq!(decoded.eci_designator, None);

    let reason = |rows: &[String]| MatrixDecoder::decode_rows(rows).unwrap_err().reason();
    assert_eq!(reason(&vec!["0".repeat(22); 22]), "decode_size");
    assert_eq!(reason(&vec!["0".repeat(20); 21]), "decode_size");
    assert_eq!(reason(&vec!["2".repeat(21); 21]), "decode_size");

    let mut damaged = matrix.rows();
    flip(&mut damaged, 20, 20);
    assert_eq!(reason(&damaged), "decode_error_correction");

    let mut no_format = matrix.rows();
    for (x, y) in (0..9).map(|i| (i, 8)).chain((0..9).map(|i| (8, i))) {
        flip(&mut no_format, x, y);
    }
    for i in 0..8 {
        flip(&mut no_format, 20 - i, 8);
        flip(&mut no_format, 8, 20 - i);
    }
    assert!(MatrixDecoder::decode_rows(&no_format).is_err());

    let large = Encoder
        .encode(
            &[b'9'; 300],
            &EncodeOptions {
                min_version: 7,
                ..EncodeOptions::default()
            },
        )
        .unwrap();
    let mut no_version = large.rows();
    let size = no_version.len();
    for i in 0..18 {
        flip(&mut no_version, size - 11 + i % 3, i / 3);
        flip(&mut no_version, i / 3, size - 11 + i % 3);
    }
    assert_eq!(reason(&no_version), "decode_version");
}

#[test]
fn the_decoder_reads_eci_and_kanji_segments() {
    let options = EncodeOptions {
        eci: EciMode::Always,
        kanji: true,
        ..EncodeOptions::default()
    };
    let matrix = Encoder.encode("Ďakujeme 漢字 123".as_bytes(), &options).unwrap();
    let decoded = MatrixDecoder::decode(&matrix).unwrap();
    assert_eq!(decoded.bytes, "Ďakujeme 漢字 123".as_bytes());
    assert_eq!(decoded.eci_designator, Some(26));
    assert_eq!(decoded.segments, matrix.info().segments);
}
