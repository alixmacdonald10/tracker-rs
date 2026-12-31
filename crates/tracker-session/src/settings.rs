//! The settings file. Each setting has a default, so the file is optional.

use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::Deserialize;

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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            confidence: 0.3,
            model: "../tracker-data/model/thesis-streak.onnx".into(),
        }
    }
}

impl Settings {
    /// Reads the settings in `file`, or takes the defaults when there is no such file. A
    /// relative model path starts at the folder of `file`.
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
        // A value that is not a number fails this test too.
        if !(settings.confidence > 0.0 && settings.confidence <= 1.0) {
            let why = "confidence must be above 0 and no more than 1";
            return Err(SettingsError::Invalid(why.to_owned()));
        }
        if settings.model.as_os_str().is_empty() {
            return Err(SettingsError::Invalid("model has no path".to_owned()));
        }
        let folder = file.parent().unwrap_or(Path::new(""));
        Ok(Self {
            model: folder.join(&settings.model),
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
