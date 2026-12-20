use std::fmt;

/// Why a file was refused. Displays as `[code] Message.`, the form in which
/// engines hand refusals to the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file is not a compound file, or too broken to find anything in it.
    Damaged(&'static str),
    /// The file has no stream or storage of this name.
    Missing(String),
    /// The file needs a password, or another one than the one given.
    Password(&'static str),
    /// The file uses something this reader does not know.
    Unsupported(&'static str),
}

impl Error {
    /// The code in front of the message: `damaged`, `password` or `unsupported`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Damaged(_) | Error::Missing(_) => "damaged",
            Error::Password(_) => "password",
            Error::Unsupported(_) => "unsupported",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] ", self.code())?;
        match self {
            Error::Damaged(message) | Error::Password(message) | Error::Unsupported(message) => f.write_str(message),
            Error::Missing(name) => write!(f, "The file is damaged: its part \"{name}\" is missing."),
        }
    }
}

impl std::error::Error for Error {}
