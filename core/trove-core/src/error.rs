use thiserror::Error;

#[derive(Debug, Error)]
pub enum TroveError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("invalid data: {0}")]
    InvalidData(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("not trusted: {0}")]
    NotTrusted(String),
    #[error("device revoked: {0}")]
    Revoked(String),
    #[error("file is pinned: {0}")]
    Pinned(String),
    #[error("missing chunks: {0:?}")]
    MissingChunks(Vec<u32>),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, TroveError>;
