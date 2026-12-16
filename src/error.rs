use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This loan has ended.")]
    Ended,
    #[error("This Kindle isn't set up for library loans yet.")]
    NotSetUp,
    #[error("This book was borrowed for a different device.")]
    WrongDevice,
    #[error("There isn't enough free memory to open this book.")]
    NoRoom,
    #[error("This book's file is damaged or isn't a library loan ({0}).")]
    Damaged(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl Error {
    /// A name for the KOReader plugin to act on. The text is for people and may change.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Ended => "ended",
            Error::NotSetUp => "not-set-up",
            Error::WrongDevice => "wrong-device",
            Error::NoRoom => "no-room",
            Error::Damaged(_) => "damaged",
            Error::Io(_) => "io",
        }
    }

    pub(crate) fn damaged(why: impl ToString) -> Self {
        Error::Damaged(why.to_string())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::Io(e) => Error::Io(e),
            e => Error::damaged(e),
        }
    }
}
