//! `laravel qr:make`, the boot checks and the validation rules.

use laravel::testing::prelude::*;
use laravel::validation::{Validate, ValidationError};
use qr_for_rust_laravel::rules::{Bic, CreditorReference, FitsInQrCode, Iban};
use qr_for_rust_laravel::{ErrorCorrection, QrConfig, QrServiceProvider, qr};

const DIR: &str = env!("CARGO_MANIFEST_DIR");

fn create() -> Application {
    testing_for_rust_laravel::app::configure(DIR, QrServiceProvider).create()
}

fn scratch(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("qr-console-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().into_owned()
}

#[laravel::test(app = create)]
async fn the_command_prints_the_svg(app: Application) {
    let expected = qr()
        .text("HELLO")
        .render()
        .unwrap()
        .with_xml_declaration(true)
        .to_markup();
    app.command("qr:make HELLO")
        .await
        .assert_successful()
        .assert_output_contains(&expected);
    app.command(
        "qr:make HELLO --ecc H --size 100 --margin 2 --fg red --bg none --mask 3 --min-version 2 --max-version 4",
    )
    .await
    .assert_successful()
    .assert_output_contains(r#"width="100""#)
    .assert_output_contains(r#"fill="red""#);
}

#[laravel::test(app = create)]
async fn the_command_reports_the_encoding(app: Application) {
    app.command("qr:make HELLO --info")
        .await
        .assert_successful()
        .assert_output_contains("Version: 1")
        .assert_output_contains("Error correction: H (boosted)")
        .assert_output_contains("Segments: alphanumeric ×5")
        .assert_output_contains("Data bits: 41 / 72")
        .assert_output_contains("ECI: none");
    app.command("qr:make HELLO --info --mask 2 --ecc L")
        .await
        .assert_successful()
        .assert_output_contains("Mask: 2")
        .assert_output_contains("Mask penalties: forced");
}

#[laravel::test(app = create)]
async fn bad_options_fail_with_the_php_messages(app: Application) {
    for (command, message) in [
        ("qr:make x --size abc", "The --size option must be an integer."),
        ("qr:make x --mask 1.5", "The --mask option must be an integer."),
        (
            "qr:make x --mask 9",
            "Invalid mask 9: expected 0-7 or null for automatic selection.",
        ),
        (
            "qr:make x --size 0",
            "Invalid size 0: expected 1-8192 pixels or null for a responsive symbol.",
        ),
        ("qr:make x --margin -1", "Invalid margin -1: expected 0-64 modules."),
        ("qr:make x --min-version 3 --max-version 2", "Invalid version range 3-2"),
        ("qr:make x --max-version 41", "Invalid version range 1-41"),
        ("qr:make x --ecc X", "Invalid error correction level"),
        ("qr:make x --fg url(#x)", "Invalid colour for [foreground]"),
        ("qr:make x --info --max-version 1 --ecc H --mask 0", ""),
    ] {
        if message.is_empty() {
            continue;
        }
        let result = app.command(command).await;
        result.assert_failed();
        assert!(
            result.output().contains(message) || result.error_output().contains(message),
            "{command}: {} / {}",
            result.output(),
            result.error_output()
        );
    }
    let long = format!("qr:make {} --info --max-version 1", "x".repeat(40));
    let result = app.command(&long).await;
    result.assert_failed();
    assert!(format!("{}{}", result.output(), result.error_output()).contains("The data needs"));
}

#[laravel::test(app = create)]
async fn the_command_writes_a_file_once_unless_forced(app: Application) {
    let path = scratch("code.svg");
    let result = app.command(&format!("qr:make HELLO --output {path}")).await;
    result.assert_successful();
    assert!(format!("{}{}", result.output(), result.error_output()).contains(&format!("QR code written to [{path}].")));
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.starts_with("<?xml"));
    let result = app.command(&format!("qr:make OTHER --output {path}")).await;
    result.assert_failed();
    assert!(
        format!("{}{}", result.output(), result.error_output())
            .contains("already exists. Use --force to overwrite it.")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
    app.command(&format!("qr:make OTHER --output {path} --force"))
        .await
        .assert_successful();
    assert_ne!(std::fs::read_to_string(&path).unwrap(), written);
    let missing = format!("{}/missing/dir/code.svg", scratch("x"));
    let result = app.command(&format!("qr:make HELLO --output {missing}")).await;
    result.assert_failed();
    assert!(format!("{}{}", result.output(), result.error_output()).contains("Could not write ["));
}

/// The boot error, or `None` when the application starts.
fn boot_error(configure: impl FnOnce(&mut QrConfig) + Send + 'static) -> Option<String> {
    let app = testing_for_rust_laravel::app::configure(DIR, QrServiceProvider)
        .with_config(move |config, _| configure(config.section_mut::<QrConfig>()))
        .create();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(app.boot()).err().map(|error| format!("{error:#}"))
}

#[test]
fn the_default_settings_boot() {
    assert_eq!(boot_error(|_| {}), None);
}

type Configure = Box<dyn FnOnce(&mut QrConfig) + Send>;

#[test]
fn every_bad_setting_stops_the_boot() {
    let cases: [(&str, Configure); 12] = [
        (
            "qr.error_correction",
            Box::new(|config| config.error_correction = "X".to_owned()),
        ),
        ("qr.versions.min", Box::new(|config| config.min_version = 0)),
        ("qr.versions.max", Box::new(|config| config.max_version = 41)),
        ("must not exceed", Box::new(|config| config.min_version = 30)),
        ("qr.mask", Box::new(|config| config.mask = Some(8))),
        ("qr.svg.size", Box::new(|config| config.svg_size = Some(9000))),
        ("qr.svg.margin", Box::new(|config| config.svg_margin = 65)),
        (
            "qr.svg.foreground",
            Box::new(|config| config.svg_foreground = "url(#x)".to_owned()),
        ),
        (
            "qr.svg.finder_color",
            Box::new(|config| config.svg_finder_color = Some("x".to_owned())),
        ),
        (
            "qr.svg.module_radius",
            Box::new(|config| config.svg_module_radius = 0.0),
        ),
        (
            "qr.response.max_age",
            Box::new(|config| config.response_max_age = 31_536_001),
        ),
        ("qr.memo.entries", Box::new(|config| config.memo_entries = 100_001)),
    ];
    for (key, configure) in cases {
        let error = boot_error(move |config| {
            if key == "must not exceed" {
                config.max_version = 20;
            }
            configure(config);
        })
        .unwrap_or_else(|| panic!("{key} booted"));
        assert!(error.contains(key), "{key}: {error}");
    }
}

#[test]
fn reading_the_config_outside_an_app_gives_the_defaults() {
    let config = QrConfig::current();
    assert_eq!(config.error_correction(), ErrorCorrection::Medium);
    assert_eq!(config.svg_size, Some(256));
    assert!(qr().text("outside").render().is_ok());
}

#[derive(Validate)]
struct Payee {
    #[validate(Iban::new())]
    iban: Option<String>,
    #[validate(Iban::eea_only())]
    sepa: Option<String>,
    #[validate(Bic)]
    bic: Option<String>,
    #[validate(CreditorReference)]
    reference: Option<String>,
    #[validate(FitsInQrCode::new().error_correction(ErrorCorrection::High).max_version(1))]
    label: Option<String>,
}

async fn messages(payee: Payee) -> Vec<String> {
    match payee.validate().await {
        Ok(()) => Vec::new(),
        Err(ValidationError::Invalid(errors)) => {
            let mut lines: Vec<String> = errors.errors().values().flatten().cloned().collect();
            lines.sort();
            lines
        }
        Err(ValidationError::Failed(error)) => panic!("{error}"),
    }
}

fn payee() -> Payee {
    Payee {
        iban: None,
        sepa: None,
        bic: None,
        reference: None,
        label: None,
    }
}

#[laravel::test(app = create)]
async fn the_rules_accept_valid_values_and_skip_missing_ones(_app: Application) {
    assert_eq!(messages(payee()).await, Vec::<String>::new());
    let valid = Payee {
        iban: Some("CH9300762011623852957".to_owned()),
        sepa: Some("sk96 1100 0000 0029 1859 9669".to_owned()),
        bic: Some("TATRSKBX".to_owned()),
        reference: Some("RF18 5390 0754 7034".to_owned()),
        label: Some("short".to_owned()),
    };
    assert_eq!(messages(valid).await, Vec::<String>::new());
    let blank = Payee {
        iban: Some("  ".to_owned()),
        ..payee()
    };
    assert_eq!(messages(blank).await, Vec::<String>::new());
}

#[laravel::test(app = create)]
async fn the_rules_reject_with_the_translated_messages(_app: Application) {
    let invalid = Payee {
        iban: Some("SK9611000000002918599668".to_owned()),
        sepa: Some("CH9300762011623852957".to_owned()),
        bic: Some("TATRXXBX".to_owned()),
        reference: Some("RF00539007547034".to_owned()),
        label: Some("x".repeat(20)),
    };
    let lines = messages(invalid).await;
    assert_eq!(lines.len(), 5, "{lines:?}");
    let en = |key: &str| {
        package_toolkit_for_rust_laravel::translation::trans_in("en", &format!("qr::qr.validation.{key}"), &[])
    };
    for key in ["iban", "iban_eea", "bic", "creditor_reference", "fits_in_qr_code"] {
        let line = en(key);
        assert!(!line.starts_with("qr::"), "{key} untranslated");
        let stem = line.split(":attribute").last().unwrap_or(&line).trim().to_owned();
        assert!(lines.iter().any(|message| message.contains(&stem)), "{key}: {lines:?}");
    }
}
