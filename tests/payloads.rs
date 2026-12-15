//! Every payload's bytes, sensitivity, requirements, description and encoding match the PHP twin.

mod common;

use common::{Mismatches, attempt, error_json, golden, list, outcome, to_hex};
use crypto_for_rust_laravel::otp::OtpAlgorithm;
use qr_for_rust_laravel::payloads::{Email, Geo, Otpauth, Phone, Sms, Text, Url, VCard, Wifi};
use qr_for_rust_laravel::payments::{BankAccount, Beneficiary, EpcPayment, PayBySquare, Payment};
use qr_for_rust_laravel::{
    EciMode, EncodingInfo, ErrorCorrection, ModuleStyle, Payload, PendingQr, QrError, Segmentation, Sensitivity,
    SmsFormat, WifiSecurity, qr,
};
use serde_json::{Value, json};

const SECRET: &str = "JBSWY3DPEHPK3PXP";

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

/// `describePayload()` of the PHP fixture.
fn describe<P: Payload + 'static>(payload: Result<P, QrError>) -> Value {
    let payload = match payload {
        Ok(payload) => payload,
        Err(error) => return json!({ "error": error_json(&error) }),
    };
    let bytes = match payload.to_qr_bytes() {
        Ok(bytes) => bytes,
        Err(error) => return json!({ "error": error_json(&error) }),
    };
    let mut described = json!({
        "qr": to_hex(&bytes),
        "sensitivity": payload.sensitivity().as_str(),
        "requirements": serde_json::to_value(payload.requirements()).unwrap(),
        "description": payload.description(),
    });
    let info = attempt(qr().make(payload).info(), |info| info_json(&info));
    described
        .as_object_mut()
        .unwrap()
        .extend(info.as_object().unwrap().clone());
    described
}

fn vcard_full() -> Result<VCard, QrError> {
    VCard::builder("Jana Nováková, PhD.")
        .organization("Roundly; s.r.o.")
        .title("CTO\\Founder")
        .phones(["+421 900 123 456", "02/123 45"])
        .emails(["jana@example.com", "j@example.sk"])
        .url("https://example.com/a b\x7F\tc")
        .address("Hlavná 1\r\nKošice")
        .note("Line\rnote, with; stuff")
        .family_name(" Nováková ")
        .given_name("Jana")
        .honorific_prefixes("Ing.")
        .honorific_suffixes("PhD.")
        .build()
}

#[allow(clippy::too_many_lines)] // one arm per PHP case
fn payload(name: &str) -> Option<Value> {
    let otp = |uri: String| describe(Otpauth::from_uri(uri));
    Some(match name {
        "text plain" => describe(Ok(Text::new("Hello world"))),
        "text empty" => describe(Ok(Text::new(""))),
        "text otpauth" => describe(Ok(Text::new(format!("otpauth://totp/A:b?secret={SECRET}")))),
        "text otpauth bom" => describe(Ok(Text::new("\u{FEFF}\u{00A0} \tOTPAUTH-MIGRATION://offline?data=x"))),
        "text wifi" => describe(Ok(Text::new("\u{2003}WiFi:T:WPA;S:x;P:12345678;;"))),
        "text wifi nul" => describe(Ok(Text::new("\0\u{200B}wifi:x"))),
        "text not secret" => describe(Ok(Text::new("see otpauth://x"))),
        "text binary" => describe(Ok(Text::new(b"\xff\xfeotpauth:".to_vec()))),
        "text mongolian space" => describe(Ok(Text::new("\u{180E}wifi:x"))),
        "text next line" => describe(Ok(Text::new("\u{0085}wifi:x"))),
        "text zero width joiner" => describe(Ok(Text::new("\u{200D}wifi:x"))),
        "url https" => describe(Url::new("https://example.com/path?q=1#f")),
        "url user port" => describe(Url::new("http://user:pa@ss@Example.COM:8080/x")),
        "url ipv6" => describe(Url::new("https://[2001:db8::1]:443/")),
        "url idn" => describe(Url::new("https://köln.de/straße")),
        "url mailto allowed" => describe(Url::with_schemes("mailto:a@b.co", &["mailto"])),
        "url otpauth allowed" => describe(Url::with_schemes(
            format!("otpauth://totp/A:b?secret={SECRET}"),
            &["otpauth"],
        )),
        "url wifi allowed" => describe(Url::with_schemes("WIFI:T:WPA;S:x;P:y;;", &["wifi"])),
        "url javascript" => describe(Url::new("javascript:alert(1)")),
        "url javascript allowed" => describe(Url::with_schemes("JavaScript:alert(1)", &["JAVASCRIPT"])),
        "url empty" => describe(Url::new("")),
        "url too long" => describe(Url::new(format!("https://example.com/{}", "a".repeat(4077)))),
        "url max length" => describe(Url::new(format!("https://example.com/{}", "a".repeat(4076)))),
        "url space" => describe(Url::new("https://example.com/a b")),
        "url backslash" => describe(Url::new("https://evil.example\\@bank.example/")),
        "url backslash custom" => describe(Url::with_schemes("foo://a\\b@c/", &["foo"])),
        "url no host" => describe(Url::new("https:///path")),
        "url relative" => describe(Url::new("//example.com/x")),
        "url no scheme" => describe(Url::new("example.com")),
        "url bad port" => describe(Url::new("https://example.com:99999/")),
        "url port letters" => describe(Url::new("https://example.com:8a/")),
        "url only scheme" => describe(Url::new("https:")),
        "url ftp" => describe(Url::with_schemes("ftp://files.example.com/a", &["ftp"])),
        "url custom no host" => describe(Url::with_schemes("tel:+421900", &["tel"])),
        "email plain" => describe(Email::new("jana@example.com")),
        "email subject body" => describe(
            Email::new("jana@example.com").map(|email| email.subject("Hello & welcome").body("Line 1\nŽluťoučký")),
        ),
        "email empty subject" => describe(Email::new("jana@example.com").map(|email| email.subject(""))),
        "email special local" => describe(Email::new("x?bcc=evil&y=1@example.com")),
        "email quoted comma" => describe(Email::new("\"x,a@evil.com,\"@example.com")),
        "email unicode" => describe(Email::new("jána@example.sk")),
        "email invalid" => describe(Email::new("not-an-email")),
        "email empty" => describe(Email::new("")),
        "phone" => describe(Phone::new("+421 900 (123) 456-78.9/0")),
        "phone nbsp" => describe(Phone::new("+421\u{00A0}900\u{2009}123")),
        "phone short" => describe(Phone::new("12")),
        "phone letters" => describe(Phone::new("+421 abc")),
        "phone empty" => describe(Phone::new(" - ")),
        "sms smsto" => describe(Sms::new("+421900123456").map(|sms| sms.message("Hi: there"))),
        "sms uri" => describe(Sms::new("+421900123456").map(|sms| sms.message("Ahoj & čau?").format(SmsFormat::Uri))),
        "sms no message" => describe(Sms::new("0900 123 456").map(|sms| sms.message(""))),
        "sms uri no message" => describe(Sms::new("0900 123 456").map(|sms| sms.format(SmsFormat::Uri))),
        "wifi wpa" => describe(Wifi::new("Home", Some("secret-pass"), WifiSecurity::Wpa)),
        "wifi escaped" => describe(
            Wifi::new("My;Net,\"x\":\\", Some("pa;ss:w\"o,rd\\"), WifiSecurity::Wpa).map(|wifi| wifi.hidden(true)),
        ),
        "wifi hex looking" => describe(Wifi::new("CAFE", Some("deadbeef12"), WifiSecurity::Wpa)),
        "wifi wep" => describe(Wifi::new("Old", Some("abc"), WifiSecurity::Wep)),
        "wifi sae" => describe(Wifi::new("New", Some("x"), WifiSecurity::Sae)),
        "wifi open" => describe(Wifi::new("Cafe", None, WifiSecurity::None).map(|wifi| wifi.hidden(true))),
        "wifi open with password" => describe(Wifi::new("Cafe", Some("x"), WifiSecurity::None)),
        "wifi no password" => describe(Wifi::new("Home", None, WifiSecurity::Wpa)),
        "wifi short" => describe(Wifi::new("Home", Some("1234567"), WifiSecurity::Wpa)),
        "wifi long" => describe(Wifi::new("Home", Some(&"p".repeat(64)), WifiSecurity::Wpa)),
        "wifi multibyte" => describe(Wifi::new("Home", Some("žžžž"), WifiSecurity::Wpa)),
        "wifi ssid long" => describe(Wifi::new("s".repeat(33), Some("secret-pass"), WifiSecurity::Wpa)),
        "wifi ssid empty" => describe(Wifi::new("", Some("secret-pass"), WifiSecurity::Wpa)),
        "wifi hex wpa" => describe(Wifi::with_hex_key("Home", &"aB".repeat(32), WifiSecurity::Wpa)),
        "wifi hex wep" => {
            describe(Wifi::with_hex_key("Old", "0123456789", WifiSecurity::Wep).map(|wifi| wifi.hidden(true)))
        }
        "wifi hex bad length" => describe(Wifi::with_hex_key("Home", &"a".repeat(63), WifiSecurity::Wpa)),
        "wifi hex not hex" => describe(Wifi::with_hex_key("Old", "012345678g", WifiSecurity::Wep)),
        "wifi hex sae" => describe(Wifi::with_hex_key("New", &"a".repeat(64), WifiSecurity::Sae)),
        "vcard minimal" => describe(VCard::builder("Jana Nováková").build()),
        "vcard full" => describe(vcard_full()),
        "vcard blank name" => describe(VCard::builder("  ").build()),
        "vcard long name" => describe(VCard::builder("ž".repeat(256)).build()),
        "vcard long part" => describe(VCard::builder("x").given_name("a".repeat(256)).build()),
        "vcard bad email" => describe(VCard::builder("x").emails(["nope"]).build()),
        "vcard bad phone" => describe(VCard::builder("x").phones(["12"]).build()),
        "geo" => describe(Geo::new(48.148_596_5, 17.107_747_8)),
        "geo rounding" => describe(Geo::new(-0.000_000_04, 179.999_999_95)),
        "geo integers" => describe(Geo::new(90.0, -180.0)),
        "geo negative zero" => describe(Geo::new(-0.0, 0.123_456_789)),
        "geo out of range" => describe(Geo::new(90.000_000_1, 0.0)),
        "geo nan" => describe(Geo::new(0.0, f64::NAN)),
        "geo infinite" => describe(Geo::new(f64::INFINITY, 0.0)),
        "otpauth uri" => otp(format!(
            "otpauth://totp/Acme:jane@example.com?secret={SECRET}&issuer=Acme"
        )),
        "otpauth uri encoded colon" => otp(format!("otpauth://totp/Acme%3A%20Admin:user?secret={SECRET}")),
        "otpauth uri percent colon" => otp(format!("otpauth://TOTP/Acme%3auser?secret={SECRET}")),
        "otpauth uri no issuer" => otp(format!("otpauth://totp/user?secret={SECRET}&ISSUER=Query")),
        "otpauth uri hotp" => otp(format!("otpauth://hotp/x:y?secret={SECRET}&counter=0")),
        "otpauth uri hotp no counter" => otp(format!("otpauth://hotp/x:y?secret={SECRET}")),
        "otpauth uri bad type" => otp(format!("otpauth://motp/x:y?secret={SECRET}")),
        "otpauth uri no secret" => otp("otpauth://totp/x:y?issuer=x".to_owned()),
        "otpauth uri bad secret" => otp("otpauth://totp/x:y?secret=11111".to_owned()),
        "otpauth uri no account" => otp(format!("otpauth://totp/x:?secret={SECRET}")),
        "otpauth uri bad algorithm" => otp(format!("otpauth://totp/x:y?secret={SECRET}&algorithm=MD5")),
        "otpauth uri sha512" => otp(format!(
            "otpauth://totp/x:y?secret={SECRET}&algorithm=SHA512&digits=8&period=60"
        )),
        "otpauth uri digits" => otp(format!("otpauth://totp/x:y?secret={SECRET}&digits=11")),
        "otpauth uri period zero" => otp(format!("otpauth://totp/x:y?secret={SECRET}&period=0")),
        "otpauth uri period huge" => otp(format!("otpauth://totp/x:y?secret={SECRET}&period=1234567890123456789")),
        "otpauth uri not otpauth" => otp("https://example.com".to_owned()),
        "otpauth uri too long" => otp(format!("otpauth://totp/x:y?secret={SECRET}&x={}", "a".repeat(1000))),
        "otpauth uri newline" => otp(format!("otpauth://totp/x:y?secret={SECRET}\n")),
        "otpauth totp" => describe(Otpauth::totp(
            SECRET,
            "jane@example.com",
            "Acme & Co",
            OtpAlgorithm::Sha1,
            6,
            30,
        )),
        "otpauth totp sha256" => describe(Otpauth::totp(
            &SECRET.to_lowercase(),
            "jane",
            "Ácme",
            OtpAlgorithm::Sha256,
            8,
            60,
        )),
        "otpauth totp bad digits" => describe(Otpauth::totp(SECRET, "jane", "Acme", OtpAlgorithm::Sha1, 5, 30)),
        "otpauth totp no issuer" => describe(Otpauth::totp(SECRET, "jane", "", OtpAlgorithm::Sha1, 6, 30)),
        "otpauth totp no account" => describe(Otpauth::totp(SECRET, "", "Acme", OtpAlgorithm::Sha1, 6, 30)),
        "otpauth totp period" => describe(Otpauth::totp(SECRET, "jane", "Acme", OtpAlgorithm::Sha1, 6, 0)),
        "otpauth hotp" => describe(Otpauth::hotp(
            SECRET,
            "jane doe",
            "Acme:Corp",
            42,
            OtpAlgorithm::Sha512,
            7,
        )),
        // A negative counter can't be expressed: the Rust counter is a `u64`.
        "otpauth hotp negative" => return None,
        other => panic!("unknown case {other}"),
    })
}

#[test]
fn every_payload_matches_php() {
    let fixture = golden("payloads");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    let mut compared = 0;
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let Some(actual) = payload(name) else { continue };
        let mut expected = case.clone();
        expected.as_object_mut().unwrap().remove("name");
        mismatches.check(name, &expected, &actual);
        compared += 1;
    }
    assert_eq!(compared, cases.len() - 1);
    mismatches.finish(compared);
}

fn epc_payment() -> EpcPayment {
    EpcPayment::builder("Franz Mustermänn", "DE71110220330123456789")
        .bic("BHBLDEHHXXX")
        .amount(money_for_rust_laravel::Money::of_minor(1230, "EUR").unwrap())
        .purpose("GDDS")
        .text("Rechnung 2026/42")
        .build()
        .unwrap()
}

fn by_square_document() -> PayBySquare {
    let payment = Payment::order(
        Some(money_for_rust_laravel::Money::of_minor(12550, "EUR").unwrap()),
        vec![BankAccount::new("SK9611000000002918599669", Some("TATRSKBX")).unwrap()],
    )
    .beneficiary(Beneficiary::new("Jana Nováková", None, None).unwrap())
    .build()
    .unwrap();
    PayBySquare::new(vec![payment], None).unwrap()
}

fn pending(name: &str) -> Result<Value, QrError> {
    let info =
        |pending: Result<PendingQr, QrError>| pending.and_then(|pending| pending.info()).map(|info| info_json(&info));
    let otpauth = || qr().otpauth(format!("otpauth://totp/A:b?secret={SECRET}"));
    match name {
        "epc locked level" => info(qr().epc(epc_payment()).error_correction_named("H")),
        "epc same level" => info(Ok(qr().epc(epc_payment()).error_correction(ErrorCorrection::Medium))),
        "epc max version" => info(qr().epc(epc_payment()).versions(1, 40)),
        "epc boost" => info(Ok(qr().epc(epc_payment()).boost_error_correction(true))),
        "bysquare eci" => info(Ok(qr().pay_by_square(by_square_document()).eci(EciMode::Always))),
        "bysquare level" => info(qr().pay_by_square(by_square_document()).error_correction_named("q")),
        "otpauth sensitivity" => info(otpauth().map(|pending| pending.sensitivity(Sensitivity::Public))),
        "text options" => info(
            qr().text("PRECEDENCE")
                .error_correction_named("low")
                .and_then(|pending| pending.version(5))
                .and_then(|pending| pending.mask(Some(4)))
                .map(|pending| {
                    pending
                        .boost_error_correction(false)
                        .kanji(true)
                        .eci(EciMode::Always)
                        .segmentation(Segmentation::Single)
                }),
        ),
        "text versions" => info(qr().text("x").versions(3, 2)),
        "text mask" => info(qr().text("x").mask(Some(8))),
        "text size" => info(qr().text("x").size(Some(8193))),
        "text margin" => info(qr().text("x").margin(65)),
        "text radius" => info(qr().text("x").module_style(ModuleStyle::Rounded, Some(0.51))),
        "text radius zero" => info(qr().text("x").module_style(ModuleStyle::Dots, Some(0.0))),
        "text colour" => info(qr().text("x").foreground("url(#x)")),
        "text level" => info(qr().text("x").error_correction_named("X")),
        "vcard segmentation" => info(Ok(qr().vcard(VCard::builder("A").build()?))),
        "url fits" => Ok(json!({
            "fits": qr().fits("https://example.com", Some(ErrorCorrection::High), Some(1), None)?,
            "fits2": qr().fits("9".repeat(41), Some(ErrorCorrection::Low), Some(1), None)?,
            "fits3": qr().fits("9".repeat(42), Some(ErrorCorrection::Low), Some(1), Some(Segmentation::Byte))?,
        })),
        other => panic!("unknown case {other}"),
    }
}

#[test]
fn pending_options_and_locks_match_php() {
    let fixture = golden("payloads");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "pending");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        mismatches.check(name, &outcome(case), &attempt(pending(name), |value| value));
    }
    mismatches.finish(cases.len());
}

#[test]
fn debug_never_prints_a_scannable_copy_of_the_symbol() {
    let otp = Otpauth::totp(SECRET, "jane@example.com", "Acme", OtpAlgorithm::Sha1, 6, 30).unwrap();
    let pending = qr().make(otp);
    let svg = pending.render().unwrap();
    let matrix = pending.matrix().unwrap();
    assert_eq!(svg.sensitivity(), Sensitivity::Secret);

    let svg_debug = format!("{svg:?}");
    assert!(!svg_debug.contains("<path"), "{svg_debug}");
    assert!(!svg_debug.contains("modules"), "{svg_debug}");
    assert!(svg_debug.contains("Secret"), "{svg_debug}");

    let matrix_debug = format!("{matrix:?}");
    assert!(!matrix_debug.contains("true"), "{matrix_debug}");
    assert!(!matrix_debug.contains("modules"), "{matrix_debug}");
    assert!(
        matrix_debug.contains(&format!("size: {}", matrix.size())),
        "{matrix_debug}"
    );
}

#[test]
fn fits_refuses_a_version_window_the_payload_closes_like_matrix() {
    // EPC caps the version at 13, so a 14–20 window is empty: PHP's fits() throws here too.
    let pending = qr().epc(epc_payment()).versions(14, 20).unwrap();
    let expected = QrError::from(qr_for_rust_laravel::InvalidOption::VersionRange { min: 14, max: 13 });
    assert_eq!(pending.matrix().unwrap_err().to_string(), expected.to_string());
    assert_eq!(pending.fits().unwrap_err().to_string(), expected.to_string());
}
