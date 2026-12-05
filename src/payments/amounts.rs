//! The single seam to the money crate: amounts stay its canonical integer strings, never floats.

use money_for_rust_laravel::{Currency, Money};

/// EPC069-12 AT-T002 maximum: 999 999 999.99 euro = 11 minor digits.
const EPC_MAX_MINOR_DIGITS: usize = 11;

/// by square: the decimal amount string is at most 15 characters.
const BY_SQUARE_MAX_LENGTH: usize = 15;

/// The exact decimal with trailing zeros trimmed: 1230 EUR → `12.3`, 1000 → `10`, 0 → `0`.
pub(crate) fn decimal(money: &Money) -> String {
    let full = money.to_decimal_trimmed();
    let decimal = if full.contains('.') {
        full.trim_end_matches('0').trim_end_matches('.')
    } else {
        &full
    };
    if decimal.is_empty() || decimal == "-0" {
        "0".to_owned()
    } else {
        decimal.to_owned()
    }
}

/// Whether a bare currency code is a registered ISO 4217 currency.
pub(crate) fn is_iso_code(code: &str) -> bool {
    Currency::of(code).is_ok_and(|currency| currency.is_iso())
}

/// Whether `money` is in the currency `code` (case-insensitive).
pub(crate) fn same_currency(money: &Money, code: &str) -> bool {
    money.currency().code() == code.to_ascii_uppercase()
}

/// EPC AT-T002: 0.01 ≤ amount ≤ 999 999 999.99.
pub(crate) fn fits_epc_range(money: &Money) -> bool {
    money.is_positive() && money.minor().len() <= EPC_MAX_MINOR_DIGITS
}

/// by square: amount ≥ 0 with a decimal representation of at most 15 characters.
pub(crate) fn fits_by_square_amount(money: &Money) -> bool {
    !money.is_negative() && decimal(money).len() <= BY_SQUARE_MAX_LENGTH
}

/// A decimal major amount (`12.3`) in `currency`.
pub(crate) fn from_decimal(decimal: &str, currency: &str) -> Option<Money> {
    Money::of_major(decimal, currency).ok()
}
