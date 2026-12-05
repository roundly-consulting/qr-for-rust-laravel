//! The README's usage example, run as written.

use laravel::testing::prelude::*;
use money_for_rust_laravel::Money;
use qr_for_rust_laravel::payments::EpcPayment;
use qr_for_rust_laravel::{DataUriEncoding, ErrorCorrection, QrServiceProvider, Svg, qr};

fn create() -> Application {
    testing_for_rust_laravel::app::configure(env!("CARGO_MANIFEST_DIR"), QrServiceProvider).create()
}

async fn table_qr(table: u64) -> laravel::Result<Svg> {
    Ok(qr().url(format!("https://example.com/menu/{table}"))?.svg().await?)
}

#[laravel::test(app = create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let svg = qr()
        .url("https://example.com/menu/12")?
        .size(Some(240))?
        .error_correction(ErrorCorrection::Quartile)
        .title("Scan to order")
        .svg()
        .await?;
    let markup = svg.to_markup();
    assert!(markup.starts_with("<svg"));
    assert!(markup.contains(r#"width="240""#));
    assert!(markup.contains("<title>Scan to order</title>"));
    assert!(
        qr().url("https://example.com")?
            .to_data_uri(DataUriEncoding::Percent)?
            .starts_with("data:image/svg+xml;charset=utf-8,")
    );
    let response = laravel::http::IntoResponse::into_response(table_qr(7).await?);
    assert_eq!(response.headers()["content-type"], "image/svg+xml; charset=utf-8");

    let payment = EpcPayment::builder("VetClinic s.r.o.", "SK96 1100 0000 0029 1859 9669")
        .amount(Money::of_minor(12550, "EUR")?)
        .reference("RF18539007547034")
        .build()?;
    assert!(qr().epc(payment).svg().await?.to_markup().contains("SEPA"));
    let uri = "otpauth://totp/Acme:jane?secret=JBSWY3DPEHPK3PXP&issuer=Acme";
    let secret = qr().otpauth(uri)?.svg().await?;
    let response = laravel::http::IntoResponse::into_response(secret);
    assert_eq!(response.headers()["cache-control"], "max-age=0, no-store, private");
    Ok(())
}
