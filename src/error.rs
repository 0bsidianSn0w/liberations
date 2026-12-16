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
    #[error("This book is a PDF, and only EPUBs can be opened so far.")]
    Pdf,
    #[error("Can't connect. Check that Wi-Fi is on.")]
    Offline,
    #[error("No library was found by that name.")]
    NoLibrary,
    #[error("The library didn't accept that card number and PIN.")]
    WrongCard,
    /// The service said no, for a reason worth showing.
    #[error("{0}")]
    Refused(&'static str),
    #[error("Renewed, but the new copy didn't download. {0}")]
    OnlyRenewed(Box<Error>),
    #[error("The library's service gave an unexpected answer ({0}).")]
    Service(String),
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
            Error::Pdf => "pdf",
            Error::Offline => "offline",
            Error::NoLibrary => "no-library",
            Error::WrongCard => "wrong-card",
            Error::Refused(_) => "refused",
            Error::OnlyRenewed(_) => "only-renewed",
            Error::Service(_) => "service",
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
