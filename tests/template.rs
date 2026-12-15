//! The `qr_code()` template function: the PHP twin's `<x-qr-code>` Blade component.

// The app-backed tests render views synchronously; the attribute still needs an async fn.
#![allow(clippy::unused_async)]

use laravel::testing::prelude::*;
use laravel::view::{data, view};
use qr_for_rust_laravel::{QrConfig, QrServiceProvider, qr};

const DIR: &str = env!("CARGO_MANIFEST_DIR");

fn create() -> Application {
    testing_for_rust_laravel::app::configure(DIR, QrServiceProvider)
        .with_services(|app| {
            app.views().namespace("host", laravel::embed!("tests/views"));
        })
        .create()
}

fn render(name: &str) -> laravel::Result<String> {
    Ok(view(format!("host::{name}"), data! {}).render()?.into_string())
}

#[laravel::test(app = create)]
async fn renders_an_inline_svg_with_allow_listed_attributes(_app: Application) -> laravel::Result<()> {
    let html = render("card")?;
    let expected = qr()
        .text("HELLO")
        .size(Some(120))?
        .title("Scan to pay")
        .render()?
        .with_attributes([("class", "mx-auto"), ("data-id", "7"), ("aria-hidden", "aria-hidden")])?
        .to_html();
    assert_eq!(html.trim(), format!("<div>{expected}</div>"));
    assert!(!html.contains("onclick"), "{html}");
    Ok(())
}

#[laravel::test(app = create)]
async fn renders_an_img_tag_with_every_option(_app: Application) -> laravel::Result<()> {
    let html = render("img")?;
    let svg = qr()
        .text("HELLO")
        .error_correction_named("H")?
        .margin(2)?
        .foreground("#111111")?
        .background("transparent")?
        .title("Ticket 7")
        .description("Your ticket")
        .render()?;
    assert_eq!(html.trim(), svg.to_img_tag(Some("Ticket 7"), [("id", "t7")])?);
    assert!(
        html.starts_with("<img src=\"data:image/svg+xml;charset=utf-8,"),
        "{html}"
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn never_renders_generated_markup_as_a_template(_app: Application) -> laravel::Result<()> {
    let text = "{{ 7*7 }}";
    let title = "{{ 7*7 }} <script>";
    let html = view("host::injection", data! { text, title }).render()?.into_string();
    assert!(html.contains("{{ 7*7 }} &lt;script&gt;"), "{html}");
    assert!(!html.contains("49"), "{html}");
    Ok(())
}

#[laravel::test(app = create)]
async fn refuses_an_unknown_render_mode_and_bad_options(_app: Application) {
    let error = render("render_as").unwrap_err().to_string();
    assert!(
        error.contains("Invalid render mode: expected \"svg\" or \"img\"."),
        "{error}"
    );
    let error = render("bad_size").unwrap_err().to_string();
    assert!(error.contains("Invalid size -5"), "{error}");
}

fn renamed() -> Application {
    testing_for_rust_laravel::app::configure(DIR, QrServiceProvider)
        .with_config(|config, _| {
            config.section_mut::<QrConfig>().template_function = Some("qr_tag".to_owned());
        })
        .with_services(|app| {
            app.views().namespace("host", laravel::embed!("tests/views"));
        })
        .create()
}

#[laravel::test(app = renamed)]
async fn registers_under_the_configured_name(_app: Application) -> laravel::Result<()> {
    assert!(render("renamed")?.trim().starts_with("<svg "));
    assert!(render("card").is_err());
    Ok(())
}

fn disabled() -> Application {
    testing_for_rust_laravel::app::configure(DIR, QrServiceProvider)
        .with_config(|config, _| {
            config.section_mut::<QrConfig>().template_function = Some("  ".to_owned());
        })
        .with_services(|app| {
            app.views().namespace("host", laravel::embed!("tests/views"));
        })
        .create()
}

#[laravel::test(app = disabled)]
async fn a_blank_name_registers_no_function(_app: Application) {
    assert!(render("card").is_err());
}

#[test]
fn an_invalid_function_name_stops_the_boot() {
    for name in ["qr-code", "1qr", "qr code"] {
        let config = QrConfig {
            template_function: Some(name.to_owned()),
            ..QrConfig::default()
        };
        let error = config.check().unwrap_err().to_string();
        assert!(error.contains("qr.blade.component"), "{name}: {error}");
    }
    let mut config = QrConfig::default();
    assert_eq!(config.template_function.as_deref(), Some("qr_code"));
    config.template_function = None;
    assert!(config.check().is_ok());
}

#[laravel::test(app = create)]
async fn attributes_must_be_a_map_and_drop_false_or_none(_app: Application) -> laravel::Result<()> {
    let attributes = vec!["data-a"];
    let error = view("host::attrs", data! { attributes })
        .render()
        .unwrap_err()
        .to_string();
    assert!(error.contains("`attributes` must be a map"), "{error}");
    let html = render("flags")?;
    assert!(
        html.contains(r#"data-ratio="1.5""#) && html.contains(r#"data-label="x""#),
        "{html}"
    );
    assert!(!html.contains("data-off") && !html.contains("data-none"), "{html}");
    Ok(())
}

#[laravel::test(app = create)]
async fn drops_attributes_that_are_not_scalar(_app: Application) -> laravel::Result<()> {
    let html = render("nested")?;
    assert!(html.contains(r#"data-ok="y""#), "{html}");
    assert!(!html.contains("data-ids") && !html.contains("data-map"), "{html}");
    Ok(())
}

#[laravel::test(app = create)]
async fn a_repeated_img_attribute_renders_once_last_wins(_app: Application) -> laravel::Result<()> {
    let html = render("img_class")?;
    assert!(html.contains(r#"class="b""#), "{html}");
    assert_eq!(html.matches("class=").count(), 1, "{html}");
    Ok(())
}
