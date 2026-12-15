//! The HTTP response for an [`Svg`]: the PHP twin's headers, caching by sensitivity, an `ETag`
//! with `304 Not Modified`, and `Content-Disposition` with an ASCII fallback (Symfony's
//! `makeDisposition`).

use laravel::http::{HeaderMap, HeaderValue, IntoResponse, Method, Response, StatusCode, header};
use std::fmt::Write as _;

use super::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, Svg};
use crate::config::QrConfig;
use crate::enums::Sensitivity;
use crate::php;

impl Svg {
    /// The SVG as an inline `qr-code.svg` response. Public and personal content carries an `ETag`;
    /// a matching `If-None-Match` on a `GET`/`HEAD` request gives `304 Not Modified`.
    pub fn respond(&self, method: &Method, headers: &HeaderMap) -> Response {
        self.build("inline", "qr-code.svg", Some((method, headers)))
    }

    /// The SVG as an attachment download named `filename` (`/`, `\` and `"` become `_`; a
    /// non-ASCII name gets an ASCII `filename` fallback and a UTF-8 `filename*`).
    pub fn download(&self, filename: &str) -> Response {
        self.build("attachment", filename, None)
    }

    fn build(&self, disposition: &str, filename: &str, request: Option<(&Method, &HeaderMap)>) -> Response {
        let config = QrConfig::current();
        let etag = self.etag();
        let not_modified = self.sensitivity != Sensitivity::Secret
            && request.is_some_and(|(method, headers)| {
                (method == Method::GET || method == Method::HEAD) && matches_etag(headers, &etag)
            });
        let mut response = if not_modified {
            Response::new(StatusCode::NOT_MODIFIED)
        } else {
            Response::new(self.clone().with_xml_declaration(true).to_markup())
        };
        let headers = response.headers_mut();
        headers.remove(header::CONTENT_TYPE);
        if !not_modified {
            insert(headers, "content-type", CONTENT_TYPE);
        }
        insert(headers, "x-content-type-options", "nosniff");
        insert(headers, "content-security-policy", CONTENT_SECURITY_POLICY);
        insert(
            headers,
            "content-disposition",
            &content_disposition(disposition, filename),
        );
        insert(
            headers,
            "cache-control",
            &response_cache_control(self.sensitivity, config.response_max_age, config.response_immutable),
        );
        if self.sensitivity == Sensitivity::Secret {
            insert(headers, "pragma", "no-cache");
        } else {
            insert(headers, "etag", &etag);
        }
        response
    }
}

impl IntoResponse for Svg {
    /// The inline response, without a conditional check (use [`Svg::respond`] for `304`s).
    fn into_response(self) -> Response {
        self.build("inline", "qr-code.svg", None)
    }
}

fn insert(headers: &mut HeaderMap, name: &'static str, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

/// Symfony's `Request::getETags()` matched as `Response::isNotModified()` does.
fn matches_etag(headers: &HeaderMap, etag: &str) -> bool {
    let Some(value) = headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let etag = etag.strip_prefix("W/").unwrap_or(etag);
    value
        .split(',')
        .map(|candidate| candidate.trim_matches(|character: char| character.is_ascii_whitespace()))
        .filter(|candidate| !candidate.is_empty())
        .any(|candidate| candidate.strip_prefix("W/").unwrap_or(candidate) == etag || candidate == "*")
}

/// The `Cache-Control` header as Symfony's response header bag renders it: the directives
/// sorted, with `private` added when the response isn't public.
pub(crate) fn response_cache_control(sensitivity: Sensitivity, max_age: u32, immutable: bool) -> String {
    match sensitivity {
        Sensitivity::Public if immutable => format!("immutable, max-age={max_age}, public"),
        Sensitivity::Public => format!("max-age={max_age}, public"),
        Sensitivity::Personal => format!("max-age={max_age}, private"),
        Sensitivity::Secret => "max-age=0, no-store, private".to_owned(),
    }
}

/// The ASCII fallback file name: transliterated, then anything outside `A-Za-z0-9._-` as `_`.
pub fn filename_fallback(filename: &str) -> String {
    sluggable_for_rust_laravel::to_ascii(filename, "en")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn content_disposition(disposition: &str, filename: &str) -> String {
    let filename: String = filename
        .chars()
        .map(|character| {
            if matches!(character, '/' | '\\' | '"') {
                '_'
            } else {
                character
            }
        })
        .collect();
    let mut fallback = filename_fallback(&filename);
    if fallback.is_empty() && !filename.is_empty() {
        // Nothing transliterated (e.g. "日本"): the fallback must still be ASCII.
        "qr-code.svg".clone_into(&mut fallback);
    }
    let mut header = format!("{disposition}; filename={}", quote(&fallback));
    if filename != fallback {
        let _ = write!(
            header,
            "; filename*={}",
            quote(&format!("utf-8''{}", php::rawurlencode(filename.as_bytes())))
        );
    }
    header
}

/// Symfony's `HeaderUtils::quote()`: a token stays bare, anything else is quoted.
fn quote(value: &str) -> String {
    let token = !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*.^_`|~-".contains(&byte));
    if token {
        value.to_owned()
    } else {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    }
}
