//! EPC and PAY by square payloads match the PHP twin byte for byte, in every setting.

mod common;

use common::{Mismatches, attempt, golden, hex, list, outcome, to_hex};
use laravel::time::civil::Date;
use money_for_rust_laravel::Money;
use qr_for_rust_laravel::banking::CreditorReference;
use qr_for_rust_laravel::payments::{
    BankAccount, Beneficiary, DirectDebitDetails, EpcPayment, EpcPaymentBuilder, PayBySquare, Payment,
    StandingOrderDetails,
};
use qr_for_rust_laravel::{
    BySquareVersion, DirectDebitScheme, DirectDebitType, EpcCharset, EpcVersion, Month, Payload, Periodicity, QrError,
};
use serde_json::json;

const IBAN: &str = "SK9611000000002918599669";

fn eur(minor: i64) -> Money {
    Money::of_minor(minor, "EUR").unwrap()
}

fn jana() -> EpcPaymentBuilder {
    EpcPayment::builder("Jana", IBAN)
}

#[allow(clippy::too_many_lines)] // one arm per PHP case
fn epc(name: &str) -> EpcPaymentBuilder {
    match name {
        "reference text" => EpcPayment::builder("Franz Mustermänn", "DE71110220330123456789")
            .bic("BHBLDEHHXXX")
            .amount(eur(1230))
            .purpose("GDDS")
            .text("Rechnung 2026/42"),
        "rf reference" => EpcPayment::builder("Jana Nováková", IBAN)
            .amount(eur(99))
            .reference("rf18 5390 0754 7034"),
        "structured reference" => jana().reference("  INV-2026/42 "),
        "creditor reference object" => {
            jana().reference(CreditorReference::generate("539007547034").unwrap().electronic())
        }
        "information only" => EpcPayment::builder("Jana", "SK96 1100 0000 0029 1859 9669").information("Thanks!"),
        "no amount" => jana().bic("TATRSKBX"),
        "max amount" => jana().amount(Money::of_minor("99999999999", "EUR").unwrap()),
        "too large amount" => jana().amount(Money::of_minor("100000000000", "EUR").unwrap()),
        "zero amount" => jana().amount(eur(0)),
        "czk amount" => jana().amount(Money::of_minor(100, "CZK").unwrap()),
        "whole amount" => jana().amount(eur(5000)),
        "normalised text" => EpcPayment::builder("  Jane\r\n\tDoe  ", IBAN).text("Pay\nnow\u{0301}e"),
        "decomposed" => EpcPayment::builder("Na\u{0301}zov", IBAN),
        "long name" => EpcPayment::builder("ž".repeat(71), IBAN),
        "max name" => EpcPayment::builder("ž".repeat(70), IBAN)
            .text("ť".repeat(140))
            .information("ľ".repeat(70)),
        "long text" => jana().text("a".repeat(141)),
        "long information" => jana().information("a".repeat(71)),
        "long reference" => jana().reference("1".repeat(36)),
        "bad rf" => jana().reference("RF00 1234"),
        "reference and text" => jana().reference("X1").text("y"),
        "empty name" => EpcPayment::builder(" \t ", IBAN),
        "bad purpose" => jana().purpose("gdds"),
        "long purpose" => jana().purpose("ABCDE"),
        "bad iban" => EpcPayment::builder("Jana", "SK9611000000002918599668"),
        "bad bic" => jana().bic("TATRXXBX"),
        "blank bic" => jana().bic("  "),
        "non eea" => EpcPayment::builder("Jana", "CH9300762011623852957"),
        "non eea bic" => EpcPayment::builder("Jana", "CH9300762011623852957").bic("UBSWCHZH80A"),
        "greek" => EpcPayment::builder("Ελένη Παπαδοπούλου", "GR1601101250000000012300695"),
        "cyrillic" => EpcPayment::builder("Иван Петров", "BG80BNBG96611020345678"),
        "payload too long" => EpcPayment::builder("ž".repeat(70), IBAN)
            .bic("TATRSKBX")
            .amount(eur(1))
            .purpose("GDDS")
            .text("ť".repeat(140))
            .information("ľ".repeat(70)),
        other => panic!("unknown case {other}"),
    }
}

fn epc_setting(builder: EpcPaymentBuilder, setting: &str) -> EpcPaymentBuilder {
    match setting {
        "default" => builder,
        "001" => builder.version(EpcVersion::V001),
        "iso-8859-1" => builder.version(EpcVersion::V002).charset(EpcCharset::Iso88591),
        "iso-8859-2" => builder.charset(EpcCharset::Iso88592),
        "iso-8859-5" => builder.charset(EpcCharset::Iso88595).strict_charset(false),
        "iso-8859-7" => builder.charset(EpcCharset::Iso88597),
        "iso-8859-15" => builder.charset(EpcCharset::Iso885915),
        "strict" => builder.strict_charset(true),
        other => panic!("unknown setting {other}"),
    }
}

#[test]
fn every_epc_payload_matches_php() {
    let fixture = golden("epc");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    for case in cases {
        let (name, setting) = (case["name"].as_str().unwrap(), case["setting"].as_str().unwrap());
        let payment = epc_setting(epc(name), setting).build();
        let actual = attempt(
            payment.and_then(|payment| payment.to_qr_bytes()),
            |bytes| json!({ "payload": to_hex(&bytes) }),
        );
        mismatches.check(format!("{name} / {setting}"), &outcome(case), &actual);
    }
    mismatches.finish(cases.len());
}

#[test]
fn every_epc_string_parses_like_php() {
    let fixture = golden("epc");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "parsed");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let parsed = EpcPayment::parse(&hex(&case["input"])).and_then(|payment| {
            let round_trip = payment.to_qr_bytes()?;
            Ok(json!({
                "name": payment.name(),
                "iban": payment.iban().electronic(),
                "bic": payment.bic().map(qr_for_rust_laravel::banking::Bic::value),
                "amount": payment.amount().map(Money::minor),
                "purpose": payment.purpose(),
                "reference": payment.reference(),
                "creditorReference": payment.creditor_reference().map(CreditorReference::electronic),
                "text": payment.text(),
                "information": payment.information(),
                "version": payment.version().map(EpcVersion::as_str),
                "charset": payment.charset().map(EpcCharset::as_str),
                "roundTrip": to_hex(&round_trip),
            }))
        });
        mismatches.check(name, &outcome(case), &attempt(parsed, |value| value));
    }
    mismatches.finish(cases.len());
}

fn account(iban: &str, bic: Option<&str>) -> BankAccount {
    BankAccount::new(iban, bic).unwrap()
}

fn beneficiary(name: &str) -> Beneficiary {
    Beneficiary::new(name, None, None).unwrap()
}

fn date(year: i16, month: i8, day: i8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn document(payments: Result<Vec<Payment>, QrError>, invoice_id: Option<&str>) -> Result<PayBySquare, QrError> {
    PayBySquare::new(payments?, invoice_id)
}

fn order(amount: Option<Money>, beneficiary_name: Option<&str>) -> qr_for_rust_laravel::payments::PaymentBuilder {
    let builder = Payment::order(amount, vec![account(IBAN, None)]);
    match beneficiary_name {
        Some(name) => builder.beneficiary(beneficiary(name)),
        None => builder,
    }
}

#[allow(clippy::too_many_lines)] // one arm per PHP case
fn by_square(name: &str) -> Result<PayBySquare, QrError> {
    let one = |builder: qr_for_rust_laravel::payments::PaymentBuilder| builder.build().map(|payment| vec![payment]);
    match name {
        "order" => document(
            one(Payment::order(Some(eur(12550)), vec![account(IBAN, Some("TATRSKBX"))])
                .beneficiary(Beneficiary::new("Jana Nováková", Some("Hlavná 1"), Some("Košice"))?)
                .due_date(date(2026, 10, 15))
                .variable_symbol("20260042")
                .constant_symbol("0308")
                .specific_symbol("1")
                .originators_reference("REF/1")
                .note("Faktúra 2026-0042 – ďakujeme ß 李明")),
            Some("qr-0001"),
        ),
        "no amount" => document(one(order(None, Some("Útulok Labka")).currency(" czk ")), None),
        "standing order" => document(
            one(Payment::standing_order(
                StandingOrderDetails::new(
                    Periodicity::Monthly,
                    Some(15),
                    vec![Month::January, Month::July, Month::December],
                    Some(date(2027, 12, 31)),
                )?,
                Some(eur(3000)),
                vec![
                    account(IBAN, None),
                    account("CZ6508000000192000145399", Some("GIBACZPX")),
                ],
            )
            .beneficiary(Beneficiary::new("Mesto Košice", None, Some("Košice"))?)),
            Some("qr-0002"),
        ),
        "weekly standing order" => document(
            one(Payment::standing_order(
                StandingOrderDetails::new(Periodicity::Weekly, Some(7), Vec::new(), None)?,
                Some(eur(1)),
                vec![account(IBAN, None)],
            )
            .beneficiary(beneficiary("B"))),
            None,
        ),
        "daily standing order" => document(
            one(Payment::standing_order(
                StandingOrderDetails::new(Periodicity::Daily, None, Vec::new(), None)?,
                Some(eur(1)),
                vec![account(IBAN, None)],
            )
            .beneficiary(beneficiary("B"))),
            None,
        ),
        "direct debit" => document(
            one(Payment::direct_debit(
                DirectDebitDetails::new()
                    .scheme(DirectDebitScheme::Sepa)
                    .kind(DirectDebitType::Recurrent)
                    .variable_symbol("1")
                    .specific_symbol("2")
                    .originators_reference("orig")
                    .mandate_id("MANDATE-2026-7")
                    .creditor_id("SK12ZZZ70000000001")
                    .contract_id("C-1")
                    .max_amount(eur(5000))
                    .valid_till(date(2028, 12, 31)),
                Some(eur(1999)),
                vec![account(IBAN, Some("TATRSKBX"))],
            )
            .beneficiary(beneficiary("Poisťovňa, a.s."))),
            None,
        ),
        "direct debit bare" => document(
            one(
                Payment::direct_debit(DirectDebitDetails::new(), None, vec![account(IBAN, None)])
                    .beneficiary(beneficiary("B"))
                    .currency("EUR"),
            ),
            None,
        ),
        "two payments" => document(
            (|| {
                Ok(vec![
                    order(Some(eur(100)), Some("First")).build()?,
                    Payment::order(
                        Some(Money::of_minor(250, "CZK").unwrap()),
                        vec![account("CZ6508000000192000145399", None)],
                    )
                    .beneficiary(beneficiary("Druhý"))
                    .build()?,
                ])
            })(),
            Some("INV-2"),
        ),
        "jpy" => document(
            one(order(Some(Money::of_minor(1500, "JPY").unwrap()), Some("Yen"))),
            None,
        ),
        "beneficiary blank after deburr" => document(one(order(Some(eur(1)), Some("李明"))), None),
        "note grows past 140" => document(one(order(Some(eur(1)), Some("B")).note("ß".repeat(71))), None),
        "no beneficiary" => document(one(order(Some(eur(1)), None)), None),
        "no payments" => document(Ok(Vec::new()), None),
        "too many payments" => document(
            (0..100)
                .map(|_| order(Some(eur(1)), None).build())
                .collect::<Result<Vec<_>, _>>(),
            None,
        ),
        "long invoice id" => document(one(order(Some(eur(1)), None)), Some("12345678901")),
        "no accounts" => document(one(Payment::order(Some(eur(1)), Vec::new())), None),
        "negative amount" => document(one(order(Some(eur(-1)), None)), None),
        "huge amount" => document(
            one(order(Some(Money::of_minor("10000000000000000", "EUR").unwrap()), None)),
            None,
        ),
        "mismatched currency" => document(one(order(Some(eur(1)), None).currency("CZK")), None),
        "no currency" => document(one(order(None, None)), None),
        "bad currency" => document(one(order(None, None).currency("EURO")), None),
        "unknown currency" => document(one(order(None, None).currency("XYZ")), None),
        "bad symbol" => document(one(order(Some(eur(1)), None).variable_symbol("12345678901")), None),
        "bad constant symbol" => document(one(order(Some(eur(1)), None).constant_symbol("12a")), None),
        "long note" => document(one(order(Some(eur(1)), None).note("n".repeat(141))), None),
        "standing order bad day" => document(
            StandingOrderDetails::new(Periodicity::Weekly, Some(8), Vec::new(), None).and_then(|details| {
                one(Payment::standing_order(details, None, vec![account(IBAN, None)]).currency("EUR"))
            }),
            None,
        ),
        "standing order daily day" => document(
            StandingOrderDetails::new(Periodicity::Daily, Some(1), Vec::new(), None).and_then(|details| {
                one(Payment::standing_order(details, None, vec![account(IBAN, None)]).currency("EUR"))
            }),
            None,
        ),
        "direct debit max amount currency" => document(
            one(Payment::direct_debit(
                DirectDebitDetails::new().max_amount(Money::of_minor(1, "CZK").unwrap()),
                Some(eur(1)),
                vec![account(IBAN, None)],
            )),
            None,
        ),
        "direct debit long mandate" => document(
            one(Payment::direct_debit(
                DirectDebitDetails::new().mandate_id("m".repeat(36)),
                None,
                vec![account(IBAN, None)],
            )
            .currency("EUR")),
            None,
        ),
        other => panic!("unknown case {other}"),
    }
}

fn by_square_setting(document: PayBySquare, setting: &str) -> PayBySquare {
    match setting {
        "default" => document,
        "1.0.0" => document.version(BySquareVersion::V1_0_0),
        "1.1.0 no deburr" => document.version(BySquareVersion::V1_1_0).deburr(false),
        "1.2.0 no deburr" => document.version(BySquareVersion::V1_2_0).deburr(false),
        other => panic!("unknown setting {other}"),
    }
}

#[test]
fn every_pay_by_square_document_matches_php() {
    let fixture = golden("bysquare");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "cases");
    for case in cases {
        let (name, setting) = (case["name"].as_str().unwrap(), case["setting"].as_str().unwrap());
        let result = by_square(name).and_then(|document| {
            let document = by_square_setting(document, setting);
            let code = document.encode()?;
            Ok(json!({ "serialized": document.serialize(), "code": code }))
        });
        mismatches.check(
            format!("{name} / {setting}"),
            &outcome(case),
            &attempt(result, |value| value),
        );
    }
    mismatches.finish(cases.len());
}

#[test]
fn every_pay_by_square_code_decodes_like_php() {
    let fixture = golden("bysquare");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "decoded");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let result = PayBySquare::decode(case["code"].as_str().unwrap()).map(|document| {
            json!({
                "version": document.specification().map(BySquareVersion::as_str),
                "serialized": document.serialize(),
            })
        });
        mismatches.check(name, &outcome(case), &attempt(result, |value| value));
    }
    mismatches.finish(cases.len());
}
