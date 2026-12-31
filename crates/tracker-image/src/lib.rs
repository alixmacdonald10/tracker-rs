//! Read FITS images and find streaks.

mod error;
mod header;
mod image;
mod stretch;
mod wcs;

pub use error::{ErrorCode, ImageError};
pub use image::{Image, Site};
pub use stretch::stretch;
pub use wcs::{SkyPosition, Wcs};
