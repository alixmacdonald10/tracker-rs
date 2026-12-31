use std::io;

use thiserror::Error;
use tracker_image::ImageError;

/// Stable codes. Never reuse or renumber one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    Folder = 2001,
    TooLarge = 2002,
    LinkedFolder = 2003,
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
