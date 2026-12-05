//! Banking values, colours, URLs and the error contract match the PHP twin.

mod common;

use common::{Mismatches, attempt, golden, list, outcome};
use package_toolkit_for_rust_laravel::translation;
use qr_for_rust_laravel::banking::{Bic, CreditorReference, Iban};
use qr_for_rust_laravel::payloads::Url;
use qr_for_rust_laravel::{
    BySquareDecode, Color, ErrorCorrection, InvalidOption, InvalidPayload, MatrixDecode, Mode, Problem, QrError,
};
use serde_json::json;

#[test]
fn ibans_bics_and_references_match_php() {
    let fixture = golden("banking");
    let mut mismatches = Mismatches::new();
    let mut count = 0;
    for case in list(&fixture, "ibans") {
        let input = case["input"].as_str().unwrap();
        let actual = attempt(Iban::parse(input), |iban| {
            json!({
                "electronic": iban.electronic(),
                "formatted": iban.formatted(),
                "country": iban.country(),
                "checkDigits": iban.check_digits(),
                "bban": iban.bban(),
                "eea": iban.is_eea(),
            })
        });
        mismatches.check(format!("iban {input:?}"), &outcome(case), &actual);
        assert_eq!(Iban::is_valid(input), case.get("ok").is_some(), "{input:?}");
        count += 1;
    }
    for case in list(&fixture, "bics") {
        let input = case["input"].as_str().unwrap();
        let actual = attempt(Bic::parse(input), |bic| {
            json!({
                "value": bic.value(),
                "institution": bic.institution(),
                "country": bic.country(),
                "location": bic.location(),
                "branch": bic.branch(),
                "test": bic.is_test_code(),
            })
        });
        mismatches.check(format!("bic {input:?}"), &outcome(case), &actual);
        count += 1;
    }
    for case in list(&fixture, "references") {
        let input = case["input"].as_str().unwrap();
        let actual = attempt(
            CreditorReference::parse(input),
            |reference| json!({ "electronic": reference.electronic(), "formatted": reference.formatted() }),
        );
        mismatches.check(format!("reference {input:?}"), &outcome(case), &actual);
        count += 1;
    }
    for case in list(&fixture, "generated") {
        let input = case["input"].as_str().unwrap();
        let actual = attempt(
            CreditorReference::generate(input),
            |reference| json!({ "electronic": reference.electronic() }),
        );
        mismatches.check(format!("generated {input:?}"), &outcome(case), &actual);
        count += 1;
    }
    mismatches.finish(count);
}

#[test]
fn colours_normalise_like_php() {
    let fixture = golden("colors");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    for case in cases {
        let input = case["input"].as_str().unwrap();
        let actual = Color::is_valid(input).then(|| Color::parse(input, "foreground").unwrap().to_svg().to_owned());
        mismatches.check(format!("{input:?}"), &case["normalized"], &json!(actual));
    }
    mismatches.finish(cases.len());
}

#[test]
fn urls_validate_like_php() {
    let fixture = golden("url-email");
    let schemes = [
        "http", "https", "ftp", "mailto", "file", "ws", "x", "a", "urn", "news", "x-y+z.w", "h_ttp", "tel",
    ];
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "urls");
    for case in cases {
        let url = case["url"].as_str().unwrap();
        let actual = attempt(
            Url::with_schemes(url, &schemes),
            |url| json!({ "scheme": url.scheme(), "host": url.host() }),
        );
        mismatches.check(format!("{url:?}"), &outcome(case), &actual);
    }
    mismatches.finish(cases.len());
}

fn payload(payload_type: &str, field: &str, problem: Problem) -> QrError {
    InvalidPayload::new(payload_type, field, problem).into()
}

fn error(name: &str) -> Option<QrError> {
    Some(match name {
        "versionRange" => InvalidOption::VersionRange { min: 0, max: 41 }.into(),
        "mask" => InvalidOption::Mask(9).into(),
        "size" => InvalidOption::Size(0).into(),
        "margin" => InvalidOption::Margin(-1).into(),
        "radius" => InvalidOption::Radius(0.123_456_78).into(),
        "radius zero" => InvalidOption::Radius(0.0).into(),
        "radius large" => InvalidOption::Radius(1.5).into(),
        "attribute" => InvalidOption::Attribute.into(),
        "errorCorrection" => InvalidOption::ErrorCorrection.into(),
        "lockedByPayload" => InvalidOption::LockedByPayload {
            option: "eci",
            payload_type: "PayBySquare",
        }
        .into(),
        "outOfBounds" => InvalidOption::OutOfBounds { x: -1, y: 30, size: 21 }.into(),
        "eci" => InvalidOption::Eci(1_000_000).into(),
        // Blade's `<x-qr as="…">` isn't ported.
        "renderAs" => return None,
        "color" => InvalidOption::Color("finderColor".to_owned()).into(),
        "required" => payload("Wifi", "ssid", Problem::Required),
        "tooLong" => payload("EPC", "name", Problem::TooLong(70)),
        "tooShort" => payload("Wifi", "password", Problem::TooShort(8)),
        "invalidFormat" => payload("Url", "url", Problem::InvalidFormat),
        "outOfRange" => payload("Geo", "latitude", Problem::OutOfRange),
        "unsupportedScheme" => payload("Url", "url", Problem::UnsupportedScheme),
        "mutuallyExclusive" => payload("EPC", "text", Problem::MutuallyExclusive("reference".to_owned())),
        "unsupportedInVersion" => payload(
            "PAY by square",
            "beneficiary",
            Problem::UnsupportedInVersion("1.0.0".to_owned()),
        ),
        "unrepresentable" => payload("EPC", "name", Problem::Unrepresentable("ISO-8859-1".to_owned())),
        "ibanFormat" => payload("IBAN", "iban", Problem::IbanFormat),
        "ibanCountry" => payload("IBAN", "iban", Problem::IbanCountry),
        "ibanLength" => payload("IBAN", "iban", Problem::IbanLength),
        "ibanChecksum" => payload("IBAN", "iban", Problem::IbanChecksum),
        "bicFormat" => payload("BIC", "bic", Problem::BicFormat),
        "bicCountry" => payload("BIC", "bic", Problem::BicCountry),
        "rfFormat" => payload("Creditor reference", "reference", Problem::CreditorReferenceFormat),
        "rfChecksum" => payload("Creditor reference", "reference", Problem::CreditorReferenceChecksum),
        "notEuro" => payload("EPC", "amount", Problem::CurrencyNotEur),
        "notIso" => payload("PAY by square", "currency", Problem::CurrencyNotIso),
        "mismatch" => payload("PAY by square", "directDebit.maxAmount", Problem::CurrencyMismatch),
        "payloadTooLong" => payload("EPC", "payload", Problem::PayloadTooLong { bytes: 400, limit: 331 }),
        "dataTooLong" => QrError::DataTooLong {
            needed_bits: 1000,
            capacity_bits: 800,
            min_version: 1,
            max_version: 5,
            error_correction: ErrorCorrection::Quartile,
        },
        "inputTooLong" => QrError::InputTooLong {
            bytes: 8000,
            max_bytes: 7089,
        },
        "unencodable" => QrError::UnencodableCharacter {
            mode: Mode::Alphanumeric,
            position: 3,
        },
        "config" => QrError::InvalidConfig {
            key: "qr.svg.size".to_owned(),
            expectation: "expected null or an integer between 1 and 8192".to_owned(),
        },
        "base32hex" => BySquareDecode::Base32Hex.into(),
        "header" => BySquareDecode::Header.into(),
        "length" => BySquareDecode::Length.into(),
        "crc" => BySquareDecode::Crc.into(),
        "fields" => BySquareDecode::Fields.into(),
        "value" => BySquareDecode::Value {
            field: "dueDate".to_owned(),
        }
        .into(),
        "lzma" => BySquareDecode::Lzma("the input ends before the data").into(),
        "decodeSize" => MatrixDecode::Size(22).into(),
        "decodeFormat" => MatrixDecode::Format.into(),
        "decodeVersion" => MatrixDecode::Version.into(),
        "decodeErrorCorrection" => MatrixDecode::ErrorCorrection(3).into(),
        "decodeSegment" => MatrixDecode::Segment("unknown mode indicator").into(),
        other => panic!("unknown error {other}"),
    })
}

#[test]
fn every_error_matches_php_in_both_languages() {
    let fixture = golden("errors");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    let mut compared = 0;
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let Some(error) = error(name) else { continue };
        let mut actual = common::error_json(&error);
        actual["name"] = name.into();
        // Registers the translations as any qr call would.
        assert_ne!(error.user_message(), "");
        let field = error.field().unwrap_or_default().to_owned();
        let key = format!("qr::qr.errors.{}", error.reason());
        actual["en"] = translation::trans_in("en", &key, &[("field", &field)]).into();
        actual["sk"] = translation::trans_in("sk", &key, &[("field", &field)]).into();
        mismatches.check(name, case, &actual);
        compared += 1;
    }
    assert_eq!(compared, cases.len() - 1);
    mismatches.finish(compared);
}

#[test]
fn http_statuses_follow_the_error_kind() {
    assert_eq!(laravel::Error::from(error("required").unwrap()).status().as_u16(), 422);
    assert_eq!(
        laravel::Error::from(error("decodeSize").unwrap()).status().as_u16(),
        422
    );
    assert_eq!(laravel::Error::from(error("config").unwrap()).status().as_u16(), 500);
}
