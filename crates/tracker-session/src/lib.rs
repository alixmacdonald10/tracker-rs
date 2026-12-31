//! Turn a folder of images into groups, and a group into streaks. Candidates and orbits come
//! later.

mod analyse;
mod error;
mod folder;
mod group;
mod settings;
mod track;

pub(crate) use analyse::IMAGES_USED;
pub use analyse::{Analysis, Measured, analyse, images_used};
pub use error::{AnalyseError, ErrorCode, SessionError, SettingsError, Unread};
pub use folder::{Folder, Unreadable, open_folder};
pub use group::{Group, ImageFile, group};
pub use settings::Settings;
pub use tracker_image::{Detection, Image, ImageError, SkyPosition, Streak, stretch};
pub use tracker_orbit::{CircularOrbit, Duration, EARTH_RADIUS_KM, Instant, earth_angle};
