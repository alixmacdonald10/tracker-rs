//! Download, cache and match catalogue orbits.

mod cache;
mod download;
mod error;
mod matching;
mod records;

#[cfg(test)]
#[path = "../test-support/made_up_elements.rs"]
mod made_up_elements;
#[cfg(test)]
#[path = "../test-support/temporary_folder.rs"]
mod temporary_folder;

pub use cache::{Day, load};
pub use download::{Login, download};
pub use error::{CatalogueError, ErrorCode};
pub use matching::{Candidate, Limits, NEAR_ARCMIN, search};
pub use records::{Object, Orbit, read};
