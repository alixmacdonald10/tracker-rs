use std::path::PathBuf;

use thiserror::Error;

use crate::Day;

/// Stable codes. Never reuse or renumber one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    NoLogin = 3001,
    Request = 3002,
    Status = 3003,
    LoginRefused = 3004,
    NoRecords = 3005,
    BadReply = 3006,
    Cache = 3007,
    BadCache = 3008,
}

#[derive(Debug, Error)]
pub enum CatalogueError {
    #[error(
        "no Space-Track login: set SPACETRACK_USER and SPACETRACK_PASSWORD, then start the app \
         again"
    )]
    NoLogin,
    #[error("cannot get a reply from Space-Track")]
    Request(#[source] Box<ureq::Error>),
    /// `reply` is the start of what Space-Track says about it. It can be empty.
    #[error("Space-Track answered with status {status}{}", after_colon(.reply))]
    Status { status: u16, reply: String },
    #[error("Space-Track refused the login")]
    LoginRefused,
    #[error("Space-Track has no records around {0}")]
    NoRecords(Day),
    #[error("the reply from Space-Track is too large or holds no element sets")]
    BadReply,
    #[error("cannot read or write the saved records")]
    Cache(#[from] std::io::Error),
    #[error("{} is too large or holds no element sets: download it again", .0.display())]
    BadCache(PathBuf),
}

impl CatalogueError {
    /// The stable code of this error.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NoLogin => ErrorCode::NoLogin,
            Self::Request(_) => ErrorCode::Request,
            Self::Status { .. } => ErrorCode::Status,
            Self::LoginRefused => ErrorCode::LoginRefused,
            Self::NoRecords(_) => ErrorCode::NoRecords,
            Self::BadReply => ErrorCode::BadReply,
            Self::Cache(_) => ErrorCode::Cache,
            Self::BadCache(_) => ErrorCode::BadCache,
        }
    }
}

fn after_colon(reply: &str) -> String {
    if reply.is_empty() {
        String::new()
    } else {
        format!(": {reply}")
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_orbit::Instant;

    use super::*;

    // Other programs act on these numbers, so a change of one is a break.
    #[rstest]
    #[case(CatalogueError::NoLogin, 3001)]
    #[case(CatalogueError::Request(Box::new(ureq::Error::HostNotFound)), 3002)]
    #[case(CatalogueError::Status { status: 500, reply: String::new() }, 3003)]
    #[case(CatalogueError::LoginRefused, 3004)]
    #[case(CatalogueError::NoRecords(Day::of(Instant::J2000)), 3005)]
    #[case(CatalogueError::BadReply, 3006)]
    #[case(CatalogueError::Cache(std::io::Error::other("")), 3007)]
    #[case(CatalogueError::BadCache(PathBuf::new()), 3008)]
    fn codes(#[case] error: CatalogueError, #[case] code: u32) {
        assert_eq!(error.code() as u32, code);
    }
}
