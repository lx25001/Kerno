use serde::Serialize;
use std::fmt;

/// Structured application error categories for Kerno backend commands.
/// Serializes with a stable `[CODE]` prefix so the frontend can map errors to user-friendly messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernoError {
    NotFound(String),
    FileLocked(String),
    PermissionDenied(String),
    Unauthorized(String),
    InvalidWorkspace(String),
    CorruptData(String),
    SaveFailed(String),
    ExportFailed(String),
    GitFailed(String),
    InvalidInput(String),
    Timeout(String),
    Io(String),
}

impl KernoError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "NOT_FOUND",
            Self::FileLocked(_) => "FILE_LOCKED",
            Self::PermissionDenied(_) => "PERMISSION_DENIED",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::InvalidWorkspace(_) => "INVALID_WORKSPACE",
            Self::CorruptData(_) => "CORRUPT_DATA",
            Self::SaveFailed(_) => "SAVE_FAILED",
            Self::ExportFailed(_) => "EXPORT_FAILED",
            Self::GitFailed(_) => "GIT_FAILED",
            Self::InvalidInput(_) => "INVALID_INPUT",
            Self::Timeout(_) => "TIMEOUT",
            Self::Io(_) => "IO_ERROR",
        }
    }

    pub fn from_io(context: &str, err: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        match err.kind() {
            ErrorKind::NotFound => Self::NotFound(format!("{context}: {err}")),
            ErrorKind::PermissionDenied => Self::PermissionDenied(format!("{context}: {err}")),
            _ => Self::Io(format!("{context}: {err}")),
        }
    }
}

impl fmt::Display for KernoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::NotFound(m)
            | Self::FileLocked(m)
            | Self::PermissionDenied(m)
            | Self::Unauthorized(m)
            | Self::InvalidWorkspace(m)
            | Self::CorruptData(m)
            | Self::SaveFailed(m)
            | Self::ExportFailed(m)
            | Self::GitFailed(m)
            | Self::InvalidInput(m)
            | Self::Timeout(m)
            | Self::Io(m) => m,
        };
        write!(f, "[{}] {msg}", self.code())
    }
}

impl std::error::Error for KernoError {}

impl Serialize for KernoError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl From<KernoError> for String {
    fn from(value: KernoError) -> Self {
        value.to_string()
    }
}
