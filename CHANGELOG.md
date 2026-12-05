# Changelog

All notable changes to `qr-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- The `qr-for-laravel` port: a byte-exact ISO/IEC 18004 encoder (versions 1–40, every level,
  optimal numeric/alphanumeric/byte/kanji segmentation, ECI, mask selection) and the
  accessible SVG renderer (square, rounded and dot modules, styled finders, `<title>`/`<desc>`).
- `qr()` / `QrManager` with a fluent `PendingQr`: matrix, info, fits, SVG, data URI, `<img>`
  tag and the `image/svg+xml` response with `ETag`s and caching by sensitivity.
- Typed payloads: text, URL, e-mail, phone, SMS, Wi-Fi, vCard, geo and 2FA (`otpauth://`).
- Payment QR: EPC069-12 (SEPA credit transfer) and PAY by square 1.0–1.2, with IBAN, BIC and
  RF creditor reference values and the `Iban`, `Bic`, `CreditorReference` and `FitsInQrCode`
  validation rules.
- `laravel qr:make`, the boot-time `qr` settings check, the optional SVG cache store and the
  in-process matrix memo (public content only).
- `testing::MatrixDecoder` to read a matrix back in tests.

### Fixed

- `qr:make -` encodes STDIN as raw bytes, like PHP, instead of replacing non-UTF-8 input with U+FFFD.
- `Svg` and `QrMatrix` no longer print their markup or modules in `Debug`, so a secret payload
  never reaches a log as a scannable copy.
