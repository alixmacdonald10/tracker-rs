use std::{io, path::PathBuf};

use thiserror::Error;
use tracker_image::{DetectError, ImageError};

use crate::IMAGES_USED;

/// Stable codes. Never reuse or renumber one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    Folder = 2001,
    TooLarge = 2002,
    LinkedFolder = 2003,
    TooFewImages = 2004,
    ImageChanged = 2005,
    SettingsFile = 2006,
    BadSettings = 2007,
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("cannot read the folder")]
    Folder(#[from] io::Error),
    #[error("the folder holds more than {limit} files and folders")]
    TooLarge { limit: usize },
}

impl SessionError {
    /// The stable code of this error.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Folder(_) => ErrorCode::Folder,
            Self::TooLarge { .. } => ErrorCode::TooLarge,
        }
    }
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("cannot read the settings file")]
    Read(#[source] io::Error),
    #[error("the settings file is not valid: {0}")]
    Invalid(String),
}

impl SettingsError {
    /// The stable code of this error.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Read(_) => ErrorCode::SettingsFile,
            Self::Invalid(_) => ErrorCode::BadSettings,
        }
    }
}

/// Why a group is not analysed.
#[derive(Debug, Error)]
pub enum AnalyseError {
    #[error("an analysis needs {IMAGES_USED} images")]
    TooFewImages,
    #[error("cannot read image {number} again")]
    Image {
        /// The place of the image in its group, counted from 1.
        number: usize,
        #[source]
        cause: ImageError,
    },
    #[error("cannot use the model file {}", path.display())]
    Model {
        path: PathBuf,
        #[source]
        cause: DetectError,
    },
}

impl AnalyseError {
    /// The stable code of this error. The codes of the two crates do not overlap.
    #[must_use]
    pub fn code(&self) -> u32 {
        match self {
            Self::TooFewImages => ErrorCode::TooFewImages as u32,
            Self::Image { .. } => ErrorCode::ImageChanged as u32,
            Self::Model { cause, .. } => cause.code() as u32,
        }
    }
}

/// Why a file or a subfolder is not read.
#[derive(Debug, Error)]
pub enum Unread {
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("a linked folder is not read")]
    LinkedFolder,
}

impl Unread {
    /// The stable code of this reason. The codes of the two crates do not overlap.
    #[must_use]
    pub fn code(&self) -> u32 {
        match self {
            Self::Image(cause) => cause.code() as u32,
            Self::LinkedFolder => ErrorCode::LinkedFolder as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    // Other programs act on these numbers, so a change of one is a break.
    #[rstest]
    #[case(SettingsError::Read(io::Error::other("")), 2006)]
    #[case(SettingsError::Invalid(String::new()), 2007)]
    fn settings_codes(#[case] error: SettingsError, #[case] code: u32) {
        assert_eq!(error.code() as u32, code);
    }

    #[rstest]
    #[case(AnalyseError::TooFewImages, 2004)]
    #[case(AnalyseError::Image { number: 1, cause: ImageError::Truncated }, 2005)]
    #[case(AnalyseError::Model { path: PathBuf::new(), cause: DetectError::ModelRun(String::new()) }, 1010)]
    fn analyse_codes(#[case] error: AnalyseError, #[case] code: u32) {
        assert_eq!(error.code(), code);
    }
}
