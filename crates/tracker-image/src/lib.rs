//! Read FITS images and find streaks.

mod detect;
mod error;
mod header;
mod image;
mod streak;
mod stretch;
mod wcs;

pub use detect::{Detection, Detector};
pub use error::{DetectError, ErrorCode, ImageError};
pub use image::{Image, Site};
pub use streak::{Seed, Streak};
pub use stretch::stretch;
pub use wcs::{SkyPosition, Wcs};
