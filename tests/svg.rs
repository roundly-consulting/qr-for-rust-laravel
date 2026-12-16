//! The SVG markup, its views and the HTTP responses match the PHP twin byte for byte.

mod common;

use common::{Mismatches, attempt, golden, hex, list, outcome};
use laravel::http::{HeaderMap, Method, Response};
use laravel::testing::prelude::*;
use qr_for_rust_laravel::svg::{self, AttributeValue, SvgOptions};
use qr_for_rust_laravel::{
    Color, DataUriEncoding, EncodeOptions, Encoder, ErrorCorrection, FinderStyle, ModuleStyle, QrConfig, QrMatrix,
    QrServiceProvider, Sensitivity, qr,
};
use serde_json::{Value, json};

fn color(value: &str) -> Color {
    Color::parse(value, "foreground").unwrap()
}

fn matrices() -> [(&'static str, QrMatrix); 2] {
    let hello = EncodeOptions {
        error_correction: ErrorCorrection::Quartile,
        mask: Some(2),
        boost_error_correction: false,
        ..EncodeOptions::default()
    };
    let url = EncodeOptions {
        error_correction: ErrorCorrection::Medium,
        ..EncodeOptions::default()
    };
    [
        ("hello", Encoder.encode(b"HELLO WORLD", &hello).unwrap()),
        (
            "url",
            Encoder
                .encode(
                    b"https://roundly-consulting.com/open-source/docs/qr-for-rust-laravel",
                    &url,
                )
                .unwrap(),
        ),
    ]
}

fn style(name: &str) -> SvgOptions {
    let base = SvgOptions::default();
    let rounded = |radius: f64| SvgOptions {
        module_style: ModuleStyle::Rounded,
        module_radius: radius,
        ..SvgOptions::default()
    };
    let dots = |radius: f64| SvgOptions {
        module_style: ModuleStyle::Dots,
        module_radius: radius,
        ..SvgOptions::default()
    };
    match name {
        "default" => base,
        "responsive" => SvgOptions { size: None, ..base },
        "margin 0" => SvgOptions {
            size: Some(100),
            margin: 0,
            ..base
        },
        "margin 7" => SvgOptions {
            size: Some(8192),
            margin: 7,
            ..base
        },
        "colours" => SvgOptions {
            foreground: color("rgb(10, 20, 30)"),
            background: color("AliceBlue"),
            ..base
        },
        "transparent" => SvgOptions {
            background: color("transparent"),
            ..base
        },
        "current colour" => SvgOptions {
            foreground: color("currentColor"),
            ..base
        },
        "rounded 0.5" => rounded(0.5),
        "rounded 0.35" => rounded(0.35),
        "rounded 0.1" => rounded(0.1),
        "rounded 0.0625" => rounded(0.0625),
        "rounded 0.123456" => rounded(0.123_456),
        "dots 0.4" => dots(0.4),
        "dots 0.5" => dots(0.5),
        "dots 0.0005" => dots(0.0005),
        "dots 0.3333" => SvgOptions {
            finder_style: FinderStyle::Rounded,
            ..dots(0.3333)
        },
        "rounded finders" => SvgOptions {
            finder_style: FinderStyle::Rounded,
            ..base
        },
        "rounded both" => SvgOptions {
            finder_style: FinderStyle::Rounded,
            ..rounded(0.25)
        },
        "finder colour" => SvgOptions {
            size: None,
            margin: 2,
            background: color("transparent"),
            finder_color: Some(color("#0A58CA")),
            ..base
        },
        "finder same colour" => SvgOptions {
            finder_color: Some(color("#000000")),
            ..base
        },
        "finder colour rounded" => SvgOptions {
            finder_style: FinderStyle::Rounded,
            finder_color: Some(color("red")),
            ..rounded(0.5)
        },
        "xml declaration" => SvgOptions {
            xml_declaration: true,
            ..base
        },
        other => panic!("unknown style {other}"),
    }
}

#[test]
fn every_render_matches_php() {
    let fixture = golden("svg");
    let matrices = matrices();
    let mut mismatches = Mismatches::new();
    let renders = list(&fixture, "renders");
    for case in renders {
        let name = case["matrix"].as_str().unwrap();
        let matrix = &matrices.iter().find(|(key, _)| *key == name).unwrap().1;
        let options = style(case["style"].as_str().unwrap());
        let svg = svg::render(matrix, &options, Some("QR code"), None, Sensitivity::Public).unwrap();
        mismatches.check(
            format!("{name} {}", case["style"]),
            &case["svg"],
            &json!(svg.to_markup()),
        );
    }
    mismatches.finish(renders.len());
}

#[test]
fn titles_and_descriptions_match_php() {
    let fixture = golden("svg");
    let [(_, hello), _] = matrices();
    let mut mismatches = Mismatches::new();
    let titles = list(&fixture, "titles");
    for case in titles {
        let title = case["title"].as_str().unwrap();
        let description = case["description"].as_str();
        let svg = svg::render(
            &hello,
            &SvgOptions::default(),
            Some(title),
            description,
            Sensitivity::Public,
        )
        .unwrap();
        mismatches.check(title, &case["svg"], &json!(svg.to_markup()));
    }
    mismatches.finish(titles.len());
}

#[test]
fn every_view_matches_php() {
    let fixture = golden("svg");
    let views = &fixture["views"];
    let [(_, hello), _] = matrices();
    let svg = svg::render(
        &hello,
        &SvgOptions::default(),
        Some("Pay \"now\" & <then>"),
        Some("A description"),
        Sensitivity::Public,
    )
    .unwrap();
    let responsive = svg::render(
        &hello,
        &SvgOptions {
            size: None,
            ..SvgOptions::default()
        },
        Some("T"),
        None,
        Sensitivity::Public,
    )
    .unwrap();
    let alt_attributes: Vec<(&str, AttributeValue)> = vec![
        ("class", "qr mx-auto".into()),
        ("data-id", 42.into()),
        ("aria-hidden", true.into()),
        ("id", "x<y".into()),
        ("style", "width: 1.5em".into()),
        ("data-off", false.into()),
    ];
    let replaced: Vec<(&str, AttributeValue)> = vec![
        ("class", "a \"b\"".into()),
        ("aria-label", "Replaced <label>".into()),
        ("data-x-1", 1.5.into()),
    ];
    let none: [(&str, &str); 0] = [];
    let actual = json!({
        "toString": svg.to_markup(),
        "toHtml": svg.clone().with_xml_declaration(true).to_html(),
        "withXmlDeclaration": svg.clone().with_xml_declaration(true).to_markup(),
        "dataUriPercent": svg.to_data_uri(DataUriEncoding::Percent),
        "dataUriBase64": svg.to_data_uri(DataUriEncoding::Base64),
        "imgTag": svg.to_img_tag(None, none).unwrap(),
        "imgTagAlt": svg.to_img_tag(Some("Alt & \"text\""), alt_attributes).unwrap(),
        "imgTagResponsive": responsive.to_img_tag(None, none).unwrap(),
        "withAttributes": svg.clone().with_attributes(replaced).unwrap().to_markup(),
        "etag": svg.etag(),
        "etagXml": svg.clone().with_xml_declaration(true).etag(),
    });
    let mut mismatches = Mismatches::new();
    for (key, value) in actual.as_object().unwrap() {
        mismatches.check(key, &views[key], value);
    }
    mismatches.finish(11);
}

#[test]
fn attribute_names_outside_the_allow_list_fail_like_php() {
    let fixture = golden("svg");
    let [(_, hello), _] = matrices();
    let svg = svg::render(&hello, &SvgOptions::default(), None, None, Sensitivity::Public).unwrap();
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "attributeErrors");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let actual = attempt(svg.clone().with_attributes([(name, "x")]), |svg| json!(svg.to_markup()));
        mismatches.check(name, &outcome(case), &actual);
    }
    mismatches.finish(cases.len());
}

#[test]
fn escaping_matches_php() {
    let fixture = golden("svg");
    let cases = list(&fixture, "escape");
    for case in cases {
        let input = if case["hex"].as_bool() == Some(true) {
            // Invalid UTF-8 can't be a Rust string; it arrives already replaced.
            String::from_utf8_lossy(&hex(&case["input"])).into_owned()
        } else {
            case["input"].as_str().unwrap().to_owned()
        };
        assert_eq!(json!(svg::escape(&input)), case["escaped"], "{input:?}");
    }
    assert_eq!(cases.len(), 7);
}

#[test]
fn pending_codes_render_like_php() {
    let fixture = golden("svg");
    let mut mismatches = Mismatches::new();
    let cases = list(&fixture, "pending");
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let pending = match name {
            "text" => qr().text("Hello"),
            "url" => qr().url("https://example.com/a?b=c").unwrap(),
            "otpauth" => qr()
                .otpauth("otpauth://totp/Acme:jane?secret=JBSWY3DPEHPK3PXP&issuer=Acme")
                .unwrap(),
            "styled" => qr()
                .text("Styled")
                .size(None)
                .and_then(|pending| pending.margin(1))
                .and_then(|pending| pending.foreground("#123"))
                .and_then(|pending| pending.background("none"))
                .and_then(|pending| pending.module_style(ModuleStyle::Rounded, Some(0.3)))
                .and_then(|pending| pending.finder_style(FinderStyle::Rounded, Some("navy")))
                .unwrap()
                .title("My title")
                .description("My description")
                .xml_declaration(true),
            "empty title" => qr().text("Empty").title("").description(""),
            other => panic!("unknown case {other}"),
        };
        mismatches.check(name, &case["svg"], &json!(pending.render().unwrap().to_markup()));
    }
    mismatches.finish(cases.len());
}

async fn response_json(response: Response) -> Value {
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let body = laravel::axum::body::to_bytes(response.into_http().into_body(), usize::MAX)
        .await
        .unwrap();
    let header = |name: &str| headers.get(name).map(|value| value.to_str().unwrap().to_owned());
    json!({
        "status": status,
        "content-type": header("content-type"),
        "x-content-type-options": header("x-content-type-options"),
        "content-security-policy": header("content-security-policy"),
        "content-disposition": header("content-disposition"),
        "cache-control": header("cache-control"),
        "etag": header("etag"),
        "pragma": header("pragma"),
        "body": String::from_utf8(body.to_vec()).unwrap(),
    })
}

async fn respond(name: &str) -> Value {
    let svg = match name {
        "public" | "public immutable 600" => qr().url("https://example.com").unwrap(),
        "personal" | "personal 600" => qr().email("a@b.co").unwrap(),
        "secret" => qr().otpauth("otpauth://totp/A:b?secret=JBSWY3DP").unwrap(),
        other => panic!("unknown case {other}"),
    }
    .render()
    .unwrap();
    response_json(svg.respond(&Method::GET, &HeaderMap::new())).await
}

fn app() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), QrServiceProvider).create()
}

fn app_600() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), QrServiceProvider)
        .with_config(|config, _| {
            let qr = config.section_mut::<QrConfig>();
            qr.response_max_age = 600;
            qr.response_immutable = true;
        })
        .create()
}

#[laravel::test(app = app)]
async fn responses_match_php(app: Application) {
    let _ = &app;
    let fixture = golden("responses");
    let mut mismatches = Mismatches::new();
    for name in ["public", "personal", "secret"] {
        let case = list(&fixture, "cases")
            .iter()
            .find(|case| case["name"] == name)
            .unwrap();
        mismatches.check(name, &case["response"], &respond(name).await);
    }
    let svg = qr().text("Download me").render().unwrap();
    let downloads = list(&fixture, "downloads");
    for case in downloads {
        let filename = case["filename"].as_str().unwrap();
        let response = svg.download(filename);
        let header = response
            .headers()
            .get("content-disposition")
            .map(|value| value.to_str().unwrap().to_owned());
        mismatches.check(filename, &case["content-disposition"], &json!(header));
    }
    mismatches.finish(3 + downloads.len());
}

#[laravel::test(app = app_600)]
async fn configured_responses_match_php(app: Application) {
    let _ = &app;
    let fixture = golden("responses");
    let mut mismatches = Mismatches::new();
    for name in ["public immutable 600", "personal 600"] {
        let case = list(&fixture, "cases")
            .iter()
            .find(|case| case["name"] == name)
            .unwrap();
        mismatches.check(name, &case["response"], &respond(name).await);
    }
    mismatches.finish(2);
}

#[laravel::test(app = app)]
fn a_matching_etag_gives_not_modified_except_for_secrets(_app: Application) {
    let svg = qr().url("https://example.com").unwrap().render().unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("if-none-match", format!("W/{}", svg.etag()).parse().unwrap());
    assert_eq!(svg.respond(&Method::GET, &headers).status().as_u16(), 304);
    assert_eq!(svg.respond(&Method::POST, &headers).status().as_u16(), 200);
    let secret = qr()
        .otpauth("otpauth://totp/A:b?secret=JBSWY3DP")
        .unwrap()
        .render()
        .unwrap();
    headers.insert("if-none-match", secret.etag().parse().unwrap());
    assert_eq!(secret.respond(&Method::GET, &headers).status().as_u16(), 200);
}

fn cached() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), QrServiceProvider)
        .with_config(|config, _| config.section_mut::<QrConfig>().cache_enabled = true)
        .create()
}

#[laravel::test(app = cached)]
async fn the_cache_store_serves_public_codes_and_skips_secrets(app: Application) {
    let _ = &app;
    let first = qr().text("cached").svg().await.unwrap();
    let again = qr().text("cached").svg().await.unwrap();
    assert_eq!(again.to_markup(), first.to_markup());
    let fresh = qr().text("cached").matrix().unwrap();
    let restored = again
        .matrix()
        .expect("a store hit re-encodes its matrix on demand, as PHP");
    assert_eq!(restored.size(), fresh.size());
    assert_eq!(restored.rows(), fresh.rows());
    let secret = qr()
        .wifi("Home", Some("secret-pass"), qr_for_rust_laravel::WifiSecurity::Wpa)
        .unwrap();
    assert!(secret.svg().await.unwrap().matrix().is_ok());
    assert!(
        secret.svg().await.unwrap().matrix().is_ok(),
        "secrets never enter the store"
    );
}

#[laravel::test(app = cached)]
async fn binary_inputs_never_share_a_cache_entry(app: Application) {
    let _ = &app;
    let one = qr().text(b"\xff".to_vec()).svg().await.unwrap().to_markup();
    let other = qr().text(b"\xfe".to_vec()).svg().await.unwrap().to_markup();
    assert_eq!(one, qr().text(b"\xff".to_vec()).render().unwrap().to_markup());
    assert_eq!(other, qr().text(b"\xfe".to_vec()).render().unwrap().to_markup());
    assert_ne!(one, other);
}

#[laravel::test(app = app)]
fn a_name_with_nothing_to_transliterate_still_downloads(_app: Application) {
    let svg = qr().text("Download me").render().unwrap();
    for (filename, encoded) in [("日本", "%E6%97%A5%E6%9C%AC"), ("😀", "%F0%9F%98%80")] {
        let header = svg.download(filename).headers().get("content-disposition").cloned();
        assert_eq!(
            header.map(|value| value.to_str().unwrap().to_owned()),
            Some(format!("attachment; filename=qr-code.svg; filename*=utf-8''{encoded}")),
            "{filename}"
        );
    }
}

#[test]
fn a_repeated_img_attribute_keeps_the_last_value_in_the_first_place() {
    let [(_, hello), _] = matrices();
    let svg = svg::render(&hello, &SvgOptions::default(), None, None, Sensitivity::Public).unwrap();
    let tag = svg
        .to_img_tag(None, [("class", "a"), ("id", "one"), ("class", "b"), ("id", "two")])
        .unwrap();
    assert!(tag.ends_with(r#" class="b" id="two">"#), "{tag}");
    assert_eq!(tag.matches("class=").count(), 1, "{tag}");
}

#[test]
fn float_attributes_print_as_php_casts_them_to_string() {
    let [(_, hello), _] = matrices();
    let svg = svg::render(&hello, &SvgOptions::default(), None, None, Sensitivity::Public).unwrap();
    // PHP's `(string) $float` with the default `precision=14`.
    for (value, php) in [
        (0.1 + 0.2, "0.3"),
        (1e15, "1.0E+15"),
        (1e14, "1.0E+14"),
        (1e13, "10000000000000"),
        (1e-5, "1.0E-5"),
        (1e-4, "0.0001"),
        (1.5, "1.5"),
        (2.0, "2"),
        (-0.0, "-0"),
        (123_456_789_012_345.0, "1.2345678901234E+14"),
        (0.000_123_456_789, "0.000123456789"),
        (-1.5e-7, "-1.5E-7"),
        (1e25, "1.0E+25"),
        (99_999_999_999_999.5, "1.0E+14"),
        (0.1, "0.1"),
        (f64::NAN, "NAN"),
        (f64::INFINITY, "INF"),
        (f64::NEG_INFINITY, "-INF"),
    ] {
        let markup = svg.clone().with_attributes([("data-x", value)]).unwrap().to_markup();
        assert!(markup.contains(&format!(r#"data-x="{php}""#)), "{value:?} → {php}");
    }
}
