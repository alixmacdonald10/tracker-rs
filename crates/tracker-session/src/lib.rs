//! Turn a folder of images into groups, a group into streaks, and streaks into catalogue
//! candidates and a fitted orbit.

mod analyse;
mod error;
mod folder;
mod group;
mod identify;
mod model;
mod orbit;
mod settings;
mod track;

#[cfg(test)]
#[path = "../../tracker-catalogue/test-support/made_up_elements.rs"]
mod made_up_elements;
#[cfg(test)]
#[path = "../test-support/made_up_fits.rs"]
mod made_up_fits;
#[cfg(test)]
#[path = "../../tracker-image/test-support/made_up_model.rs"]
mod made_up_model;
#[cfg(test)]
#[path = "../../tracker-catalogue/test-support/temporary_folder.rs"]
mod temporary_folder;

pub(crate) use analyse::IMAGES_USED;
pub use analyse::{Analysis, Measured, Shot, analyse, images_used};
pub use error::{AnalyseError, ErrorCode, SessionError, SettingsError, Unread};
pub use folder::{Folder, Unreadable, open_folder};
pub use group::{Group, ImageFile, group};
pub use identify::{Identification, Search, identify, place};
pub use model::Model;
pub use orbit::{apart_deg, fit_orbits};
pub use settings::Settings;
pub use tracker_catalogue::{Candidate, CatalogueError, Day, Limits, Login, Orbit, download};
pub use tracker_image::{Detection, Image, ImageError, SkyPosition, Streak, stretch};
pub use tracker_orbit::{
    ALONG_ARCSEC, CircularOrbit, Duration, EARTH_RADIUS_KM, Instant, OrbitFit, earth_angle,
};
