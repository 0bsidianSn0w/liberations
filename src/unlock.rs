//! Unlocks a loan for a reader, if it hasn't ended.

use crate::{
    Error, Result, clock::Clock, epub::Epub, identity::Identity, ram::Ram, rights::Rights,
};
use serde::Serialize;
use std::{
    fs::{File, OpenOptions},
    io::BufReader,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub struct Unlocked {
    /// The folder in memory, for the reader to remove when the book is closed.
    pub folder: PathBuf,
    pub book: PathBuf,
    /// When the loan ends, and the time now by the clock that decides it.
    pub until: i64,
    pub now: i64,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub until: i64,
    pub now: i64,
    pub ended: bool,
}

fn open(loan: &Path) -> Result<(Epub<BufReader<File>>, Rights)> {
    let mut epub = Epub::open(BufReader::new(File::open(loan)?))?;
    let rights = Rights::parse(&epub.rights()?)?;
    Ok((epub, rights))
}

pub fn status(home: &Path, loan: &Path) -> Result<Status> {
    let (_, rights) = open(loan)?;
    let now = Clock::new(home).now()?;
    Ok(Status {
        until: rights.until,
        now,
        ended: rights.ended(now),
    })
}

pub fn unlock(home: &Path, ram: &Ram, owner: u32, loan: &Path) -> Result<Unlocked> {
    let (mut epub, rights) = open(loan)?;
    let now = Clock::new(home).now()?;
    if rights.ended(now) {
        return Err(Error::Ended);
    }
    let key = rights.book_key(&Identity::load(home)?)?;

    // Until it is kept, the folder removes itself if anything goes wrong.
    let folder = ram.folder(owner)?;
    let book = folder.path().join("book.epub");
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&book)?;
    epub.unlock(&key, ram.room()?, file)?;
    Ok(Unlocked {
        folder: folder.keep(),
        book,
        until: rights.until,
        now,
    })
}
