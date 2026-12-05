//! Wi-Fi network codes.

use crate::enums::{Sensitivity, WifiSecurity};
use crate::error::{Problem, QrError, payload};
use crate::php;
use std::fmt::Write as _;

use super::{Payload, trans};

/// A Wi-Fi network code (`WIFI:T:WPA;S:ssid;P:password;;`).
///
/// `\ ; , : "` are backslash-escaped and an all-hex value is quoted so readers don't take it
/// for a hex key. A raw hex key is written unquoted only through [`Wifi::with_hex_key`]. A WPA
/// passphrase is 8 to 63 bytes. Always a secret; `Debug` never shows the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Wifi {
    ssid: String,
    password: Option<String>,
    security: WifiSecurity,
    hidden: bool,
    hex_key: bool,
}

/// Hex digits of a raw WEP key (64-, 128- and 256-bit WEP).
const WEP_HEX_KEY_LENGTHS: [usize; 3] = [10, 26, 58];

/// Hex digits of a raw WPA pre-shared key.
const WPA_HEX_KEY_LENGTH: usize = 64;

fn check_ssid(ssid: &str) -> Result<(), QrError> {
    if ssid.is_empty() {
        return Err(payload("Wifi", "ssid", Problem::Required));
    }
    if ssid.len() > 32 {
        return Err(payload("Wifi", "ssid", Problem::TooLong(32)));
    }
    Ok(())
}

impl Wifi {
    /// A network secured with `password` (`None` for an open network).
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for an empty or over-32-byte SSID, a password on an open
    /// network, no password on a secured one, or a WPA passphrase outside 8–63 bytes.
    pub fn new(ssid: impl Into<String>, password: Option<&str>, security: WifiSecurity) -> Result<Self, QrError> {
        let ssid = ssid.into();
        check_ssid(&ssid)?;
        let password = password.filter(|password| !password.is_empty());
        match (security, password) {
            (WifiSecurity::None, Some(_)) => {
                return Err(payload(
                    "Wifi",
                    "password",
                    Problem::MutuallyExclusive("security".to_owned()),
                ));
            }
            (WifiSecurity::None, None) => {}
            (_, None) => return Err(payload("Wifi", "password", Problem::Required)),
            (WifiSecurity::Wpa, Some(password)) if password.len() < 8 => {
                return Err(payload("Wifi", "password", Problem::TooShort(8)));
            }
            (WifiSecurity::Wpa, Some(password)) if password.len() > 63 => {
                return Err(payload("Wifi", "password", Problem::TooLong(63)));
            }
            _ => {}
        }
        Ok(Self {
            ssid,
            password: password.map(str::to_owned),
            security,
            hidden: false,
            hex_key: false,
        })
    }

    /// A network secured with a raw hex key instead of a passphrase: exactly 64 hex digits for
    /// WPA, 10, 26 or 58 for WEP. The key is written unquoted, so readers take it as hex.
    ///
    /// # Errors
    ///
    /// [`QrError::InvalidPayload`] for a bad SSID, another security type, or a key of the wrong
    /// shape.
    pub fn with_hex_key(ssid: impl Into<String>, key: &str, security: WifiSecurity) -> Result<Self, QrError> {
        let ssid = ssid.into();
        check_ssid(&ssid)?;
        let lengths: &[usize] = match security {
            WifiSecurity::Wpa => &[WPA_HEX_KEY_LENGTH],
            WifiSecurity::Wep => &WEP_HEX_KEY_LENGTHS,
            _ => {
                return Err(payload(
                    "Wifi",
                    "hexKey",
                    Problem::MutuallyExclusive("security".to_owned()),
                ));
            }
        };
        if !php::is_xdigit(key) || !lengths.contains(&key.len()) {
            return Err(payload("Wifi", "password", Problem::InvalidFormat));
        }
        Ok(Self {
            ssid,
            password: Some(key.to_owned()),
            security,
            hidden: false,
            hex_key: true,
        })
    }

    /// Marks the network as hidden (`H:true`).
    #[must_use]
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    /// The SSID.
    pub fn ssid(&self) -> &str {
        &self.ssid
    }

    /// The security type.
    pub fn security(&self) -> WifiSecurity {
        self.security
    }
}

impl std::fmt::Debug for Wifi {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Wifi")
            .field("ssid", &self.ssid)
            .field("password", &self.password.as_ref().map(|_| "[secret]"))
            .field("security", &self.security)
            .field("hidden", &self.hidden)
            .field("hex_key", &self.hex_key)
            .finish()
    }
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len() + 2);
    for character in value.chars() {
        if matches!(character, '\\' | ';' | ',' | ':' | '"') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    if php::is_xdigit(value) {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

impl Payload for Wifi {
    fn to_qr_bytes(&self) -> Result<Vec<u8>, QrError> {
        Ok({
            let mut fields = format!("T:{};S:{};", self.security.as_str(), escape(&self.ssid));
            let password = self.password.as_deref().unwrap_or_default();
            if self.hex_key {
                let _ = write!(fields, "P:{password};");
            } else if self.security != WifiSecurity::None {
                let _ = write!(fields, "P:{};", escape(password));
            }
            if self.hidden {
                fields.push_str("H:true;");
            }
            format!("WIFI:{fields};").into_bytes()
        })
    }

    fn sensitivity(&self) -> Sensitivity {
        Sensitivity::Secret
    }

    fn description(&self) -> Option<String> {
        Some(trans("descriptions.wifi", &[]))
    }
}
