//! Typed access to the header cards of one image.

use fitsrs::{
    card::Value,
    hdu::header::{Header, extension::image::Image as ImageExtension},
};

use crate::ImageError;

pub(crate) type FitsHeader = Header<ImageExtension>;

/// The finite number in a card. Some telescope software writes numbers as text.
#[allow(clippy::cast_precision_loss)] // Header integers are small.
pub(crate) fn as_number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::Float { value, .. } => *value,
        Value::Integer { value, .. } => *value as f64,
        Value::String { value, .. } => value.trim().parse().ok()?,
        _ => return None,
    };
    number.is_finite().then_some(number)
}

/// The number in `key`, or `None` when the header has no such card.
pub(crate) fn optional_number(
    header: &FitsHeader,
    key: &'static str,
) -> Result<Option<f64>, ImageError> {
    header
        .get(key)
        .map(|value| as_number(value).ok_or(ImageError::BadKeyword(key)))
        .transpose()
}

/// The number in `key`.
pub(crate) fn number(header: &FitsHeader, key: &'static str) -> Result<f64, ImageError> {
    optional_number(header, key)?.ok_or(ImageError::MissingKeyword(key))
}

/// The text in `key`. The library has removed the padding spaces at the end. A space at the
/// start is part of the text, as it is for the Python reference.
pub(crate) fn text<'a>(header: &'a FitsHeader, key: &'static str) -> Result<&'a str, ImageError> {
    match header.get(key) {
        Some(Value::String { value, .. }) => Ok(value),
        Some(_) => Err(ImageError::BadKeyword(key)),
        None => Err(ImageError::MissingKeyword(key)),
    }
}
