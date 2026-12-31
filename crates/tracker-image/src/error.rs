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
    ModelOpen = 1008,
    BadModel = 1009,
    ModelRun = 1010,
    ModelTooLarge = 1011,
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

/// Why the streak model cannot be used.
#[derive(Debug, Error)]
pub enum DetectError {
    #[error("cannot open the model file")]
    ModelOpen(#[source] std::io::Error),
    #[error("the model file is too large")]
    ModelTooLarge,
    #[error("not a usable streak model: {0}")]
    BadModel(String),
    #[error("the model did not run: {0}")]
    ModelRun(String),
}

impl DetectError {
    /// The stable code of this error.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::ModelOpen(_) => ErrorCode::ModelOpen,
            Self::ModelTooLarge => ErrorCode::ModelTooLarge,
            Self::BadModel(_) => ErrorCode::BadModel,
            Self::ModelRun(_) => ErrorCode::ModelRun,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    // Other programs act on these numbers, so a change of one is a break.
    #[rstest]
    #[case(ImageError::Open(std::io::Error::other("")), 1001)]
    #[case(ImageError::NotFits(None), 1002)]
    #[case(ImageError::MissingKeyword("A"), 1003)]
    #[case(ImageError::BadKeyword("A"), 1004)]
    #[case(ImageError::UnsupportedPixels, 1005)]
    #[case(ImageError::UnsupportedProjection, 1006)]
    #[case(ImageError::Truncated, 1007)]
    fn image_codes(#[case] error: ImageError, #[case] code: u32) {
        assert_eq!(error.code() as u32, code);
    }

    #[rstest]
    #[case(DetectError::ModelOpen(std::io::Error::other("")), 1008)]
    #[case(DetectError::BadModel(String::new()), 1009)]
    #[case(DetectError::ModelRun(String::new()), 1010)]
    #[case(DetectError::ModelTooLarge, 1011)]
    fn model_codes(#[case] error: DetectError, #[case] code: u32) {
        assert_eq!(error.code() as u32, code);
    }
}
