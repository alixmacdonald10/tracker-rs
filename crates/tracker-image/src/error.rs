use thiserror::Error;

/// Stable codes. Never reuse or renumber one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    Open = 1001,
    NotFits = 1002,
    MissingKeyword = 1003,
    BadKeyword = 1004,
    UnsupportedPixels = 1005,
    UnsupportedProjection = 1006,
    Truncated = 1007,
}

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("cannot open the file")]
    Open(#[from] std::io::Error),
    #[error("not a readable FITS file")]
    NotFits(#[source] Option<fitsrs::error::Error>),
    #[error("the header has no {0} keyword")]
    MissingKeyword(&'static str),
    #[error("the {0} keyword has a bad value")]
    BadKeyword(&'static str),
    #[error("only two-dimensional unsigned 16-bit images are supported")]
    UnsupportedPixels,
    #[error("unsupported projection or distortion")]
    UnsupportedProjection,
    #[error("the file ends before the last pixel")]
    Truncated,
}

impl ImageError {
    /// The stable code of this error.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Open(_) => ErrorCode::Open,
            Self::NotFits(_) => ErrorCode::NotFits,
            Self::MissingKeyword(_) => ErrorCode::MissingKeyword,
            Self::BadKeyword(_) => ErrorCode::BadKeyword,
            Self::UnsupportedPixels => ErrorCode::UnsupportedPixels,
            Self::UnsupportedProjection => ErrorCode::UnsupportedProjection,
            Self::Truncated => ErrorCode::Truncated,
        }
    }
}
