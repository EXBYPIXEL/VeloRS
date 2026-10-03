//! Command errors.

/// An error running a command; carries enough context for a usage message.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandError {
    /// The command name is not registered.
    #[error("unknown command: {0}")]
    UnknownCommand(String),
    /// The sender lacks the required permission.
    #[error("you do not have permission to use this command")]
    PermissionDenied,
    /// A required argument was missing.
    #[error("missing argument: {0}")]
    MissingArgument(&'static str),
    /// An argument could not be parsed as the expected type.
    #[error("invalid {0}: {1}")]
    InvalidArgument(&'static str, String),
    /// More arguments were given than the command accepts.
    #[error("too many arguments")]
    TooManyArguments,
    /// The command ran but failed for a runtime reason (no target, etc.).
    #[error("{0}")]
    Failed(String),
}
