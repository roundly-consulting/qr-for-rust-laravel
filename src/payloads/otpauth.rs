//! 2FA enrolment codes in the Key URI format.

use std::collections::HashMap;
use std::sync::LazyLock;

use crypto_for_rust_laravel::codec::base32;
use crypto_for_rust_laravel::otp::{OtpAlgorithm, ProvisioningUri, Totp};
use regex::bytes::Regex;

use crate::enums::{OtpType, Sensitivity};
use crate::error::{Problem, QrError, payload};
use crate::php;

use super::{LockedOption, Payload, PayloadRequirements, trans};

/// A 2FA enrolment code (`otpauth://totp/Issuer:account?secret=…`).
///
/// [`Otpauth::from_uri`] keeps the given URI byte for byte; [`Otpauth::totp`] builds it with
/// the crypto crate's provisioning-URI builder, as two-factor does. Always a secret, and locked
/// there. Errors name fields, never the secret or another URI part; `Debug` hides the URI.
#[derive(Clone, PartialEq, Eq)]
pub struct Otpauth {
    uri: String,
    kind: OtpType,
    issuer: String,
    account: String,
}

/// `#^otpauth://([A-Za-z]+)/([^?]*)(?:\?(.*))?$#si`, on bytes like PCRE without `u`.
static URI: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?s-u)^(?i:otpauth)://([A-Za-z]+)/([^?]*)(?:\?(.*))?$").ok());

const TYPE: &str = "Otpauth";

fn otpauth_error(field: &str, problem: Problem) -> QrError {
    payload(TYPE, field, problem)
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Otpauth {
    /// The longest URI accepted, in bytes.
    pub const MAX_LENGTH: usize = 1024;

    /// Wraps an existing `otpauth://` URI, unchanged, after checking it.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an over-long or malformed URI, an unknown type, no
    /// account, a missing or non-base32 secret, an unknown algorithm, digits outside 6–10, a
    /// non-positive period, or a HOTP URI without a counter.
    pub fn from_uri(uri: impl Into<String>) -> Result<Self, QrError> {
        let uri = uri.into();
        if uri.len() > Self::MAX_LENGTH {
            return Err(otpauth_error("uri", Problem::TooLong(Self::MAX_LENGTH)));
        }
        let parts = URI
            .as_ref()
            .and_then(|regex| regex.captures(uri.as_bytes()))
            .ok_or_else(|| otpauth_error("uri", Problem::InvalidFormat))?;
        let kind_name = parts.get(1).map_or_default(|kind| kind.as_bytes().to_ascii_lowercase());
        let kind = lossy(&kind_name)
            .parse::<OtpType>()
            .map_err(|_| otpauth_error("type", Problem::InvalidFormat))?;
        let query = query(parts.get(3).map_or_default(|query| query.as_bytes()));
        let (label_issuer, account) = split_label(parts.get(2).map_or_default(|label| label.as_bytes()));
        if account.is_empty() {
            return Err(otpauth_error("account", Problem::Required));
        }
        assert_secret(&query.get("secret").map_or_default(|secret| lossy(secret)))?;
        if let Some(algorithm) = query.get("algorithm")
            && parse_algorithm(&lossy(algorithm)).is_none()
        {
            return Err(otpauth_error("algorithm", Problem::InvalidFormat));
        }
        if let Some(digits) = query.get("digits") {
            assert_integer_between(digits, "digits", 6, 10)?;
        }
        if let Some(period) = query.get("period") {
            assert_integer_between(period, "period", 1, i64::MAX)?;
        }
        if kind == OtpType::Hotp {
            let counter = query
                .get("counter")
                .ok_or_else(|| otpauth_error("counter", Problem::Required))?;
            assert_integer_between(counter, "counter", 0, i64::MAX)?;
        }
        let issuer = label_issuer
            .or_else(|| query.get("issuer").cloned())
            .unwrap_or_default();
        Ok(Self {
            uri,
            kind,
            issuer: lossy(&issuer),
            account: lossy(&account),
        })
    }

    /// A time-based code built from a base32 `secret` (written upper-case and unpadded).
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a missing or non-base32 secret, an empty account or
    /// issuer, digits outside 6–10 or a period under 1.
    pub fn totp(
        secret: &str,
        account: &str,
        issuer: &str,
        algorithm: OtpAlgorithm,
        digits: u32,
        period: u64,
    ) -> Result<Self, QrError> {
        assert_buildable(secret, account, issuer, digits)?;
        if period < 1 {
            return Err(otpauth_error("period", Problem::OutOfRange));
        }
        let totp = Totp::new(algorithm, digits, period).map_err(|_| otpauth_error("digits", Problem::OutOfRange))?;
        let uri = ProvisioningUri::totp(secret, account, issuer, &totp)
            .map_err(|_| otpauth_error("secret", Problem::InvalidFormat))?;
        Ok(Self {
            uri,
            kind: OtpType::Totp,
            issuer: issuer.to_owned(),
            account: account.to_owned(),
        })
    }

    /// A counter-based code, encoded with the same rules as [`Otpauth::totp`] plus the
    /// `counter` parameter (the secret is written as given).
    ///
    /// # Errors
    ///
    /// As [`Otpauth::totp`].
    pub fn hotp(
        secret: &str,
        account: &str,
        issuer: &str,
        counter: u64,
        algorithm: OtpAlgorithm,
        digits: u32,
    ) -> Result<Self, QrError> {
        assert_buildable(secret, account, issuer, digits)?;
        let encode = |value: &str| php::rawurlencode(value.as_bytes());
        let uri = format!(
            "otpauth://hotp/{}:{}?secret={}&issuer={}&algorithm={}&digits={digits}&counter={counter}",
            encode(issuer),
            encode(account),
            encode(secret),
            encode(issuer),
            algorithm.as_str().to_ascii_uppercase(),
        );
        Ok(Self {
            uri,
            kind: OtpType::Hotp,
            issuer: issuer.to_owned(),
            account: account.to_owned(),
        })
    }

    /// The type.
    pub fn kind(&self) -> OtpType {
        self.kind
    }

    /// The issuer (from the label, or the `issuer` parameter; empty when neither).
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The account.
    pub fn account(&self) -> &str {
        &self.account
    }
}

impl std::fmt::Debug for Otpauth {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Otpauth")
            .field("kind", &self.kind)
            .field("issuer", &self.issuer)
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

impl Payload for Otpauth {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok(self.uri.clone().into_bytes())
    }

    fn requirements(&self) -> PayloadRequirements {
        PayloadRequirements {
            locked: vec![LockedOption::Sensitivity],
            ..PayloadRequirements::default()
        }
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Secret
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.otpauth", &[]))
    }
}

fn parse_algorithm(value: &str) -> Option<OtpAlgorithm> {
    match value.to_ascii_lowercase().as_str() {
        "sha1" => Some(OtpAlgorithm::Sha1),
        "sha256" => Some(OtpAlgorithm::Sha256),
        "sha512" => Some(OtpAlgorithm::Sha512),
        _ => None,
    }
}

/// The issuer may hold `:` once decoded (`Acme%3A%20Admin:user`), so the still-encoded label is
/// split on its first literal colon, or on the first `%3A` without one.
fn split_label(label: &[u8]) -> (Option<Vec<u8>>, Vec<u8>) {
    let literal = label
        .iter()
        .position(|&byte| byte == b':')
        .map(|position| (position, 1));
    let encoded = || {
        label
            .windows(3)
            .position(|window| window.eq_ignore_ascii_case(b"%3A"))
            .map(|position| (position, 3))
    };
    match literal.or_else(encoded) {
        Some((position, length)) => (
            Some(php::rawurldecode(&label[..position])),
            php::rawurldecode(&label[position + length..]),
        ),
        None => (None, php::rawurldecode(label)),
    }
}

fn query(query: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut values = HashMap::new();
    for pair in query.split(|&byte| byte == b'&') {
        if pair.is_empty() {
            continue;
        }
        let mut halves = pair.splitn(2, |&byte| byte == b'=');
        let key = halves.next().unwrap_or_default();
        let value = halves.next().unwrap_or_default();
        values.insert(
            lossy(&php::rawurldecode(key).to_ascii_lowercase()),
            php::rawurldecode(value),
        );
    }
    values
}

fn assert_secret(secret: &str) -> Result<(), QrError> {
    if secret.is_empty() {
        return Err(otpauth_error("secret", Problem::Required));
    }
    base32::decode(secret).map_err(|_| otpauth_error("secret", Problem::InvalidFormat))?;
    Ok(())
}

fn assert_buildable(secret: &str, account: &str, issuer: &str, digits: u32) -> Result<(), QrError> {
    assert_secret(secret)?;
    if account.is_empty() {
        return Err(otpauth_error("account", Problem::Required));
    }
    if issuer.is_empty() {
        return Err(otpauth_error("issuer", Problem::Required));
    }
    if !(6..=10).contains(&digits) {
        return Err(otpauth_error("digits", Problem::OutOfRange));
    }
    Ok(())
}

/// `^\d{1,18}\z`, then the range.
fn assert_integer_between(value: &[u8], field: &str, min: i64, max: i64) -> Result<(), QrError> {
    let valid = (1..=18).contains(&value.len())
        && value.iter().all(u8::is_ascii_digit)
        && lossy(value)
            .parse::<i64>()
            .is_ok_and(|number| (min..=max).contains(&number));
    if valid {
        Ok(())
    } else {
        Err(otpauth_error(field, Problem::OutOfRange))
    }
}
