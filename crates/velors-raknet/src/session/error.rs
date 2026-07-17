use crate::protocol::error::RakCodecError;
use std::time::SystemTimeError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RakSessionError {
    #[error("RakCodecError: {0}")]
    RakCodecError(#[from] RakCodecError),
    #[error("SystemTimeError: {0}")]
    SystemTimeError(#[from] SystemTimeError),
    #[error("peer violated protocol limits: {0}")]
    LimitExceeded(&'static str),
    #[error("outbound queue overflow")]
    QueueOverflow,
    #[error("Closed")]
    Closed,
}
