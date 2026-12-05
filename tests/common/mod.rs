//! Golden-fixture helpers shared by the test files.

#![allow(dead_code)]

use qr_for_rust_laravel::QrError;
use serde_json::Value;

/// A PHP contract fixture from `tests/goldens/contract`.
pub fn golden(name: &str) -> Value {
    let path = format!("{}/tests/goldens/contract/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The items of a fixture list.
pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key]
        .as_array()
        .map_or_else(|| panic!("no list `{key}`"), Vec::as_slice)
}

/// `bin2hex()` reversed.
pub fn hex(value: &Value) -> Vec<u8> {
    let text = value.as_str().unwrap_or_else(|| panic!("not hex: {value}"));
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap_or_else(|_| panic!("not hex: {text}")))
        .collect()
}

/// `bin2hex()`.
pub fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// A string field, `None` for `null`.
pub fn text(value: &Value) -> Option<&str> {
    value.as_str()
}

/// The PHP error shape: `{reason, field, message[, payloadType]}`.
pub fn error_json(error: &QrError) -> Value {
    let mut json = serde_json::json!({
        "reason": error.reason(),
        "field": error.field(),
        "message": error.to_string(),
    });
    if let Some(payload_type) = error.payload_type() {
        json["payloadType"] = payload_type.into();
    }
    json
}

/// `{ok: …}` or `{error: …}`, as the PHP fixture's `attempt()` records.
pub fn attempt<T>(result: Result<T, QrError>, ok: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => serde_json::json!({ "ok": ok(value) }),
        Err(error) => serde_json::json!({ "error": error_json(&error) }),
    }
}

/// The `ok`/`error` part of a fixture case.
pub fn outcome(case: &Value) -> Value {
    match (case.get("ok"), case.get("error")) {
        (Some(ok), _) => serde_json::json!({ "ok": ok }),
        (_, Some(error)) => serde_json::json!({ "error": error }),
        _ => panic!("case without ok or error: {case}"),
    }
}

/// Every PHP case compared at once: a failure lists all mismatches.
pub struct Mismatches(Vec<String>);

impl Mismatches {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn check(&mut self, name: impl std::fmt::Display, expected: &Value, actual: &Value) {
        if expected != actual {
            self.0.push(format!("{name}\n  php:  {expected}\n  rust: {actual}"));
        }
    }

    pub fn finish(self, count: usize) {
        assert!(count > 0, "no cases compared");
        assert!(
            self.0.is_empty(),
            "{} of {count} cases differ:\n{}",
            self.0.len(),
            self.0.join("\n")
        );
    }
}
