//! The settings file. Each setting has a default, so the file is optional.

use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use tracker_catalogue::{Limits, NEAR_ARCMIN};

use crate::SettingsError;

/// It stops a wrong choice of file from filling the memory.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The least confidence of a box that the model reports, above 0 and no more than 1.
    pub confidence: f64,
    /// Where the model file is.
    pub model: PathBuf,
    /// The folder of the saved catalogue records.
    pub catalogue: PathBuf,
    /// How far a match can be from the streaks, in arcminutes: above 0 and no more than 60.
    pub match_arcmin: f64,
    /// How much the motion of a match can differ, in percent: above 0 and no more than 100.
    pub match_percent: f64,
    /// The app warns when the catalogue orbit of a match is more stretched than this: above 0
    /// and no more than 1.
    pub eccentricity: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            confidence: 0.3,
            model: "../tracker-data/model/thesis-streak.onnx".into(),
            catalogue: "../tracker-data/catalogue".into(),
            match_arcmin: 5.0,
            match_percent: 10.0,
            eccentricity: 0.01,
        }
    }
}

impl Settings {
    /// The limits that a match must keep to.
    #[must_use]
    pub fn limits(&self) -> Limits {
        Limits {
            position_arcmin: self.match_arcmin,
            motion_percent: self.match_percent,
        }
    }

    /// Reads the settings in `file`, or takes the defaults when there is no such file. A
    /// relative path starts at the folder of `file`.
    ///
    /// # Errors
    /// Returns a [`SettingsError`] when the file cannot be read or a setting is not valid.
    pub fn load(file: &Path) -> Result<Self, SettingsError> {
        let settings = match read(file) {
            Ok(text) => toml::from_str::<Self>(&text)
                .map_err(|cause| SettingsError::Invalid(cause.message().to_owned()))?,
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(cause) => return Err(SettingsError::Read(cause)),
        };
        for (name, value, most) in [
            ("confidence", settings.confidence, 1.0),
            ("match_arcmin", settings.match_arcmin, NEAR_ARCMIN),
            ("match_percent", settings.match_percent, 100.0),
            ("eccentricity", settings.eccentricity, 1.0),
        ] {
            // A value that is not a number fails this test too.
            if !(value > 0.0 && value <= most) {
                let why = format!("{name} must be above 0 and no more than {most}");
                return Err(SettingsError::Invalid(why));
            }
        }
        for (name, path) in [
            ("model", &settings.model),
            ("catalogue", &settings.catalogue),
        ] {
            if path.as_os_str().is_empty() {
                return Err(SettingsError::Invalid(format!("{name} has no path")));
            }
        }
        let folder = file.parent().unwrap_or(Path::new(""));
        Ok(Self {
            model: folder.join(&settings.model),
            catalogue: folder.join(&settings.catalogue),
            ..settings
        })
    }
}

/// The text of `file`, if it is not too long.
fn read(file: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("the file is too large"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use rstest::rstest;

    use super::*;
    use crate::ErrorCode;

    /// A new folder with a settings file in it, removed at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(text: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("tracker-settings-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("tracker.toml"), text).unwrap();
            Self(path)
        }

        fn load(&self) -> Result<Settings, SettingsError> {
            Settings::load(&self.0.join("tracker.toml"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_file_gives_the_defaults() {
        let folder = Folder::new("");
        fs::remove_file(folder.0.join("tracker.toml")).unwrap();

        let settings = folder.load().unwrap();

        assert!((settings.confidence - 0.3).abs() < f64::EPSILON);
        assert_eq!(
            settings.model,
            folder.0.join("../tracker-data/model/thesis-streak.onnx")
        );
        assert_eq!(
            settings.catalogue,
            folder.0.join("../tracker-data/catalogue")
        );
        assert_eq!(
            settings.limits(),
            Limits {
                position_arcmin: 5.0,
                motion_percent: 10.0
            }
        );
        assert!((settings.eccentricity - 0.01).abs() < f64::EPSILON);
    }

    #[rstest]
    #[case::small("eccentricity = 0.2", 0.2)]
    #[case::the_most("eccentricity = 1", 1.0)]
    fn the_eccentricity_that_warns_can_be_set(#[case] text: &str, #[case] eccentricity: f64) {
        let settings = Folder::new(text).load().unwrap();

        assert!((settings.eccentricity - eccentricity).abs() < f64::EPSILON);
    }

    #[test]
    fn the_catalogue_and_the_limits_can_be_set() {
        let folder = Folder::new("catalogue = 'c'\nmatch_arcmin = 60\nmatch_percent = 100");

        let settings = folder.load().unwrap();

        assert_eq!(settings.catalogue, folder.0.join("c"));
        let limits = Limits {
            position_arcmin: 60.0,
            motion_percent: 100.0,
        };
        assert_eq!(settings.limits(), limits);
    }

    #[test]
    fn a_file_name_alone_keeps_the_model_path_as_written() {
        let settings = Settings::load(Path::new("tracker-no-such-settings.toml")).unwrap();

        assert_eq!(
            settings.model,
            Path::new("../tracker-data/model/thesis-streak.onnx")
        );
    }

    #[rstest]
    #[case::confidence_only("confidence = 0.5", 0.5, "../tracker-data/model/thesis-streak.onnx")]
    #[case::model_only("model = 'other.onnx'", 0.3, "other.onnx")]
    #[case::both("model = 'm/a.onnx'\nconfidence = 1", 1.0, "m/a.onnx")]
    fn a_setting_in_the_file_replaces_its_default(
        #[case] text: &str,
        #[case] confidence: f64,
        #[case] model: &str,
    ) {
        let folder = Folder::new(text);

        let settings = folder.load().unwrap();

        assert!((settings.confidence - confidence).abs() < f64::EPSILON);
        assert_eq!(settings.model, folder.0.join(model));
    }

    #[test]
    fn an_absolute_model_path_stays() {
        let folder = Folder::new("model = '/models/a.onnx'");

        assert_eq!(folder.load().unwrap().model, Path::new("/models/a.onnx"));
    }

    #[rstest]
    #[case::not_toml("confidence")]
    #[case::unknown_setting("confidance = 0.5")]
    #[case::wrong_type("confidence = 'high'")]
    #[case::no_confidence("confidence = 0")]
    #[case::negative("confidence = -0.1")]
    #[case::above_one("confidence = 1.01")]
    #[case::not_a_number("confidence = nan")]
    #[case::no_model("model = ''")]
    #[case::no_catalogue("catalogue = ''")]
    #[case::no_distance("match_arcmin = 0")]
    #[case::too_far("match_arcmin = 60.1")]
    #[case::distance_that_is_no_number("match_arcmin = nan")]
    #[case::no_motion("match_percent = 0")]
    #[case::too_much_motion("match_percent = 100.1")]
    #[case::no_eccentricity("eccentricity = 0")]
    #[case::too_stretched("eccentricity = 1.01")]
    #[case::eccentricity_that_is_no_number("eccentricity = nan")]
    fn refuses_a_setting_that_is_not_valid(#[case] text: &str) {
        let result = Folder::new(text).load();

        assert_eq!(
            result.map_err(|error| error.code()),
            Err(ErrorCode::BadSettings)
        );
    }

    #[rstest]
    #[case::at_the_limit(0, true)]
    #[case::past_it(1, false)]
    fn refuses_a_file_that_is_too_large(#[case] more: u64, #[case] read: bool) {
        let length = usize::try_from(64 * 1024 + more).unwrap();
        let folder = Folder::new(&"#".repeat(length));

        let result = folder.load().map_err(|error| error.code());

        match result {
            Ok(_) => assert!(read),
            Err(code) => assert_eq!((code, read), (ErrorCode::SettingsFile, false)),
        }
    }

    #[test]
    fn a_folder_in_place_of_the_file_is_an_error() {
        let folder = Folder::new("");

        let result = Settings::load(&folder.0).map_err(|error| error.code());

        assert_eq!(result, Err(ErrorCode::SettingsFile));
    }
}
