use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Ofd2PdfError {
    #[error("Target PDF already exists (refusing to overwrite): {0}")]
    TargetExistsConflict(PathBuf),

    #[error("WPS account not signed in: {0}")]
    WpsNotSignedIn(String),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("wpscli ofd2pdf failed (code={code}): {message}")]
    WpsCliFailed { code: i32, message: String },

    #[error("WPS GUI fallback failed: {0}")]
    WpsGuiFailed(String),

    #[error("Offline font embedding failed: {0}")]
    FontEmbedFailed(String),

    #[error("Conversion cancelled by user")]
    Cancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

impl Ofd2PdfError {
    pub fn is_eexist(&self) -> bool {
        matches!(self, Self::TargetExistsConflict(_))
            || matches!(self, Self::Io(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
    }

    pub fn is_retryable(&self) -> bool {
        !matches!(
            self,
            Self::TargetExistsConflict(_)
                | Self::WpsNotSignedIn(_)
                | Self::InvalidInput(_)
                | Self::Cancelled
        ) && !matches!(self, Self::Io(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
    }

    pub fn non_retryable_reason(&self) -> &'static str {
        match self {
            Self::TargetExistsConflict(_) => "target-exists-conflict",
            Self::WpsNotSignedIn(_) => "WPS_NOT_SIGNED_IN",
            Self::InvalidInput(_) => "invalid-input",
            Self::Cancelled => "cancelled",
            _ if self.is_eexist() => "target-exists-conflict",
            _ => "non-retryable-error",
        }
    }
}
