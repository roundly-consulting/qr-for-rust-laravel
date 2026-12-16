<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/qr-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=qr-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/qr-for-rust-laravel/main/art/hero.png" alt="QR for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/qr-for-rust-laravel"><img src="https://img.shields.io/crates/v/qr-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/qr-for-rust-laravel"><img src="https://img.shields.io/docsrs/qr-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/qr-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/qr-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/qr-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/qr-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=qr-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# QR for Rust Laravel

Native QR codes for Laravel Rust: an ISO/IEC 18004 encoder, one optimised SVG renderer, and typed
payloads for 2FA setup codes, links, contacts, Wi-Fi, SEPA credit transfers (EPC069-12) and Slovak
PAY by square payments. Every symbol matches the PHP twin, `qr-for-laravel`, byte for byte.

## Installation

Requires Rust 1.99 and Laravel Rust 0.3.

```bash
cargo add qr-for-rust-laravel
cargo add money-for-rust-laravel   # Money, for payment amounts
```

The crate's `sqlite`, `postgres` and `mysql` features are for its standalone builds, tests and
docs.rs only: your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql` or
`database-sqlite`) completes the build.

## Usage

Register the provider, then build a code fluently and render it as SVG, or return it from a route:

```rust
use money_for_rust_laravel::Money;
use qr_for_rust_laravel::payments::EpcPayment;
use qr_for_rust_laravel::{DataUriEncoding, ErrorCorrection, QrServiceProvider, Svg, qr};

Application::configure().with_providers(|providers| {
    providers.add(QrServiceProvider);
});

let svg = qr()
    .url("https://example.com/menu/12")?
    .size(Some(240))?
    .error_correction(ErrorCorrection::Quartile)
    .title("Scan to order")
    .svg()
    .await?;                                        // Svg: markup, data URI, <img>, response

svg.to_markup();                                    // the <svg> markup
qr().url("https://example.com")?.to_data_uri(DataUriEncoding::Percent)?;

// A handler can return the Svg itself: image/svg+xml with caching by sensitivity.
async fn table_qr(Path(table): Path<u64>) -> laravel::Result<Svg> {
    Ok(qr().url(format!("https://example.com/menu/{table}"))?.svg().await?)
}
```

Payments and 2FA enrolment codes are typed payloads too:

```rust
let payment = EpcPayment::builder("VetClinic s.r.o.", "SK96 1100 0000 0029 1859 9669")
    .amount(Money::of_minor(12550, "EUR")?)
    .reference("RF18539007547034")
    .build()?;

qr().epc(payment).svg().await?;
qr().otpauth(setup.provisioning_uri())?.svg().await?; // never cached, served with no-store
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/qr-for-rust-laravel](https://roundly-consulting.com/open-source/docs/qr-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=qr-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=qr-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=qr-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
