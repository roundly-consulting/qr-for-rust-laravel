//! The `qr_code()` template function: the PHP twin's `<x-qr-code>` Blade component.
//!
//! ```jinja
//! {{ qr_code(order.payment_link, size=200, title="Scan to pay", class="mx-auto") }}
//! {{ qr_code("HELLO", as="img", attributes={"data-id": 7, "aria-hidden": true}) }}
//! ```
//!
//! The markup comes back as safe HTML and is never rendered as a template itself, so a title
//! such as `{{ 7*7 }}` stays text. Attributes outside the allow-list (`class`, `style`, `id`,
//! `data-*`, `aria-*`) are dropped, as PHP drops them from the attribute bag.

use laravel::view::minijinja::value::{Kwargs, ValueKind};
use laravel::view::minijinja::{self, Error, ErrorKind, Value};

use crate::error::{InvalidOption, QrError};
use crate::svg::{AttributeValue, allowed_attribute};

/// The keyword arguments that set an option; every other one is an attribute candidate.
const OPTIONS: [&str; 9] = [
    "size",
    "margin",
    "error_correction",
    "foreground",
    "background",
    "title",
    "description",
    "as",
    "attributes",
];

/// `qr_code(data, size=, margin=, error_correction=, foreground=, background=, title=,
/// description=, as="svg"|"img", attributes={..}, class=, style=, id=)`.
// MiniJinja hands keyword arguments over by value.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn qr_code(data: &str, kwargs: Kwargs) -> Result<Value, Error> {
    markup(data, &kwargs).map(Value::from_safe_string)
}

fn markup(data: &str, kwargs: &Kwargs) -> Result<String, Error> {
    let render_as: Option<String> = kwargs.get("as")?;
    let render_as = render_as.unwrap_or_else(|| "svg".to_owned());
    if render_as != "svg" && render_as != "img" {
        return Err(failure(InvalidOption::RenderAs.into()));
    }

    let mut pending = crate::qr().text(data.as_bytes());
    if let Some(size) = kwargs.get::<Option<i64>>("size")? {
        let size = u32::try_from(size).map_err(|_| failure(InvalidOption::Size(size).into()))?;
        pending = pending.size(Some(size)).map_err(failure)?;
    }
    if let Some(margin) = kwargs.get::<Option<i64>>("margin")? {
        let margin = u32::try_from(margin).map_err(|_| failure(InvalidOption::Margin(margin).into()))?;
        pending = pending.margin(margin).map_err(failure)?;
    }
    if let Some(level) = kwargs.get::<Option<String>>("error_correction")? {
        pending = pending.error_correction_named(&level).map_err(failure)?;
    }
    if let Some(color) = kwargs.get::<Option<String>>("foreground")? {
        pending = pending.foreground(&color).map_err(failure)?;
    }
    if let Some(color) = kwargs.get::<Option<String>>("background")? {
        pending = pending.background(&color).map_err(failure)?;
    }
    let title: Option<String> = kwargs.get("title")?;
    if let Some(title) = &title {
        pending = pending.title(title.clone());
    }
    if let Some(description) = kwargs.get::<Option<String>>("description")? {
        pending = pending.description(description);
    }

    let attributes = attributes(kwargs)?;
    let svg = pending.render().map_err(failure)?;
    if render_as == "img" {
        svg.to_img_tag(title.as_deref(), attributes).map_err(failure)
    } else {
        Ok(svg.with_attributes(attributes).map_err(failure)?.to_html())
    }
}

/// The allow-listed attributes: the other keyword arguments first, then the `attributes` map.
/// `true` stands for the name itself (`aria-hidden="aria-hidden"`); `false`, `none` and
/// non-scalar values (sequences, maps, objects) drop it.
fn attributes(kwargs: &Kwargs) -> Result<Vec<(String, AttributeValue)>, Error> {
    let mut pairs = Vec::new();
    for name in kwargs.args().filter(|name| !OPTIONS.contains(name)) {
        pairs.push((name.to_owned(), kwargs.get::<Value>(name)?));
    }
    if let Some(map) = kwargs.get::<Option<Value>>("attributes")? {
        if map.kind() != ValueKind::Map {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                "qr_code(): `attributes` must be a map",
            ));
        }
        for name in map.try_iter()? {
            let value = map.get_item(&name)?;
            pairs.push((name.to_string(), value));
        }
    }

    Ok(pairs
        .into_iter()
        .filter(|(name, _)| allowed_attribute(name))
        .filter_map(|(name, value)| attribute(&name, &value).map(|value| (name, value)))
        .collect())
}

fn attribute(name: &str, value: &Value) -> Option<AttributeValue> {
    match value.kind() {
        ValueKind::Bool => value.is_true().then(|| AttributeValue::from(name)),
        ValueKind::Undefined | ValueKind::None => None,
        ValueKind::Number => Some(i64::try_from(value.clone()).map_or_else(
            |_| f64::try_from(value.clone()).map_or_else(|_| value.to_string().into(), AttributeValue::from),
            AttributeValue::from,
        )),
        ValueKind::String => value.as_str().map(AttributeValue::from),
        ValueKind::Bytes => value
            .as_bytes()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned().into()),
        // Like the PHP component's `is_scalar()`: sequences, maps and objects are dropped.
        _ => None,
    }
}

fn failure(error: QrError) -> Error {
    Error::new(ErrorKind::InvalidOperation, error.to_string()).with_source(error)
}

/// Registers the function under `name` in the application's `MiniJinja` environment.
pub(crate) fn register(views: &mut laravel::view::ViewConfig, name: String) {
    views.minijinja(move |environment: &mut minijinja::Environment<'static>| {
        environment.add_function(name.clone(), qr_code);
    });
}
