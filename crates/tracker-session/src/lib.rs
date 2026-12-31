//! Turn a folder of images into groups. Candidates and orbits come later.

mod error;
mod folder;
mod group;

pub use error::{ErrorCode, SessionError, Unread};
pub use folder::{Folder, Unreadable, open_folder};
pub use group::{Group, ImageFile, group};
pub use tracker_image::{Image, ImageError, SkyPosition, stretch};
