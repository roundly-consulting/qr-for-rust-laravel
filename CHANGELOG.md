# Changelog

All notable changes to `qr-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates. The validation rules
  read the framework's now opaque `InputValue`; what they accept is unchanged.

## 0.1.0 - 2026-12-16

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
- The `qr_code()` `MiniJinja` template function, the PHP twin's `<x-qr-code>` component: the same
  options, attribute allow-list and `render_as` error (`InvalidOption::RenderAs`), named by
  `QrConfig::template_function` (`qr.blade.component`).
- `payloads::OtpAlgorithm` is re-exported, so hosts build TOTP/HOTP payloads without adding
  `crypto-for-rust-laravel`.
- `Helpers` is re-exported, so hosts call the enums' `label()` and `to_options()` without adding
  `enums-for-rust-laravel`.
- CI runs the doctests (`cargo test --doc`), which `llvm-cov` skips.

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`). The PAY by square CRC-32 uses `crc32fast`
  (`crc` left Laravel Rust's tree with sqlx).

### Fixed

- `Svg::matrix()` returns `Result<&QrMatrix, QrError>` and works on a cache-store hit: the
  restored SVG re-encodes its symbol on the first call, as PHP's `Svg::matrix()` does.
- `qr:make -` encodes STDIN as raw bytes, like PHP, instead of replacing non-UTF-8 input with U+FFFD.
- `Svg` and `QrMatrix` no longer print their markup or modules in `Debug`, so a secret payload
  never reaches a log as a scannable copy.
- `download()` keeps its `Content-Disposition` for a name with nothing to transliterate (such as `日本`): the ASCII `filename=` fallback is `qr-code.svg` (PHP threw here; fixed in both).
- `Svg::to_img_tag` (and `qr_code(as="img")`) renders a repeated attribute once, last value in the first place, like PHP's array and `with_attributes`.
- `qr_code()` drops non-scalar attribute values (sequences, maps, objects) like the PHP component's `is_scalar()`, instead of printing them.
- `PendingQr::fits()` fails with `InvalidOption::VersionRange` for an empty version window (such as EPC's cap of 13 under `versions(14, 20)`), as `matrix()` and PHP do, instead of returning `Ok(false)`.
- Float attribute values print as PHP's `(string)` does under `precision=14` (`0.1 + 0.2` → `0.3`, `1e15` → `1.0E+15`, `1e-5` → `1.0E-5`), not as Rust's shortest round-trip.
