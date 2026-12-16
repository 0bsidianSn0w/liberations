//! The library cards that have been signed in with.

use crate::{Error, Result, identity::write_private};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

const FILE: &str = "cards.json";

/// The number and PIN are kept because services forget who is signed in after a while, and loans
/// should still arrive by themselves. Only root can read the file.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Card {
    pub id: u32,
    pub service: String,
    /// As in the library's address.
    pub library: String,
    pub library_name: String,
    pub site: String,
    pub number: String,
    pub pin: String,
    pub cookies: BTreeMap<String, String>,
}

pub fn load(home: &Path) -> Result<Vec<Card>> {
    match fs::read(home.join(FILE)) {
        Ok(json) => serde_json::from_slice(&json).map_err(|_| Error::damaged("cards.json")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn find(home: &Path, id: u32) -> Result<Card> {
    load(home)?.into_iter().find(|c| c.id == id).ok_or(Error::WrongCard)
}

/// Adds a card, or updates it if it's already there.
pub fn save(home: &Path, mut card: Card) -> Result<u32> {
    let mut cards = load(home)?;
    let same = |c: &Card| (&c.service, &c.library, &c.number) == (&card.service, &card.library, &card.number);
    if let Some(old) = cards.iter_mut().find(|c| same(c)) {
        card.id = old.id;
        *old = card.clone();
    } else {
        card.id = cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        cards.push(card.clone());
    }
    store(home, &cards)?;
    Ok(card.id)
}

pub fn remove(home: &Path, id: u32) -> Result<()> {
    let mut cards = load(home)?;
    cards.retain(|c| c.id != id);
    store(home, &cards)
}

fn store(home: &Path, cards: &[Card]) -> Result<()> {
    Ok(write_private(&home.join(FILE), &serde_json::to_vec(cards).map_err(io::Error::from)?)?)
}
