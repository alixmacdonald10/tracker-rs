//! Download, cache and match catalogue orbits.

mod cache;
mod download;
mod error;
mod matching;
mod records;

#[cfg(test)]
#[path = "../test-support/made_up_elements.rs"]
mod made_up_elements;

pub use cache::{Day, load};
pub use download::{Login, download};
pub use error::{CatalogueError, ErrorCode};
pub use matching::{Candidate, Limits, search};
pub use records::{Object, Orbit, read};
