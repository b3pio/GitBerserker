use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFailure {
    pub args: Vec<String>,
    pub code: i32,
    pub stderr: String,
    pub stdout: String,
}

impl fmt::Display for GitFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = self.stderr.trim();
        let msg = if msg.is_empty() { self.stdout.trim() } else { msg };
        write!(f, "git {} failed (exit {}): {}", self.args.join(" "), self.code, msg)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(GitFailure),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Msg(String),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Msg(s.into())
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Error::Git(_) => "git",
            Error::Io(_) => "io",
            Error::Json(_) => "json",
            Error::Cancelled => "cancelled",
            Error::Msg(_) => "message",
        }
    }

    pub fn stderr(&self) -> Option<&str> {
        match self {
            Error::Git(f) => Some(&f.stderr),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[macro_export]
macro_rules! bail {
    ($($arg:tt)*) => {
        return Err($crate::error::Error::Msg(format!($($arg)*)))
    };
}
