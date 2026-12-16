//! Everything people do with their library books, for both the app and the KOReader plugin.

use crate::{
    Error, Result, adobe,
    borrowbox::BorrowBox,
    cards::{self, Card},
    clock::Clock,
    identity::write_private,
    library::{Loan, Page},
    net::Net,
    unlock,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// Where each loan was downloaded to, by its name from `key`.
const DOWNLOADS: &str = "downloads.json";
/// The books each card had last time, for when there is no connection.
const BOOKS: &str = "books.json";
const DAY: i64 = 24 * 60 * 60;
/// In bytes, with room for what's added to it. The USB drive allows 255.
const LONGEST_NAME: usize = 150;

pub struct Shelf {
    /// Out of reach of USB, where the key would be one copy away from anyone who plugs it in.
    pub home: PathBuf,
    /// On the USB drive, for KOReader to find.
    pub folder: PathBuf,
}

/// A loan, and the book itself if it has been downloaded and is good until the loan ends.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    #[serde(flatten)]
    pub loan: Loan,
    #[serde(default)]
    pub file: Option<PathBuf>,
}

type Downloads = BTreeMap<String, PathBuf>;
type Books = BTreeMap<u32, Vec<Loan>>;

fn key(card: u32, loan: &str) -> String {
    format!("{card}/{loan}")
}

impl Shelf {
    pub fn cards(&self) -> Result<Vec<Card>> {
        cards::load(&self.home)
    }

    pub fn sign_in(&self, library: &str, number: &str, pin: &str) -> Result<u32> {
        let mut service = BorrowBox::visit(library)?;
        service.sign_in(number, pin)?;
        cards::save(&self.home, service.card())
    }

    pub fn sign_out(&self, card: u32) -> Result<()> {
        let mut books: Books = self.read(BOOKS);
        books.remove(&card);
        self.write(BOOKS, &books)?;
        cards::remove(&self.home, card)
    }

    /// Does something with a card, and keeps its session for next time.
    fn with<T>(&self, card: u32, act: impl FnOnce(&mut BorrowBox) -> Result<T>) -> Result<T> {
        let mut service = BorrowBox::open(cards::find(&self.home, card)?)?;
        let result = act(&mut service);
        cards::save(&self.home, service.card())?;
        result
    }

    pub fn search(&self, card: u32, words: &str, offset: u64) -> Result<Page> {
        self.with(card, |service| service.search(words, offset))
    }

    pub fn borrow(&self, card: u32, book: &str) -> Result<()> {
        self.with(card, |service| service.borrow(book))
    }

    pub fn hold(&self, card: u32, book: &str) -> Result<()> {
        self.with(card, |service| service.hold(book))
    }

    pub fn loans(&self, card: u32) -> Result<Vec<Item>> {
        let loans = self.with(card, BorrowBox::loans)?;
        self.tidy(card, &loans)?;
        let mut books: Books = self.read(BOOKS);
        books.insert(card, loans);
        self.write(BOOKS, &books)?;
        Ok(self.remembered(card))
    }

    /// The loans as they were last time.
    pub fn remembered(&self, card: u32) -> Vec<Item> {
        let downloads: Downloads = self.read(DOWNLOADS);
        let loans = self.read::<Books>(BOOKS).remove(&card).unwrap_or_default();
        let file = |loan: &Loan| downloads.get(&key(card, &loan.id)).filter(|f| current(f, loan)).cloned();
        loans.into_iter().map(|loan| Item { file: file(&loan), loan }).collect()
    }

    /// Downloads a loan, again if it was before, and says where to.
    pub fn download(&self, card: u32, loan: &str, title: &str) -> Result<PathBuf> {
        let mut downloads: Downloads = self.read(DOWNLOADS);
        let key = key(card, loan);
        let file = downloads.get(&key).cloned().unwrap_or_else(|| self.unused(title));
        fs::create_dir_all(&self.folder)?;
        let net = Net::default();
        adobe::register(&self.home, &net)?;
        let ticket = self.with(card, |service| service.ticket(loan))?;
        adobe::fetch(&self.home, &net, &ticket, &file)?;
        downloads.insert(key, file.clone());
        self.write(DOWNLOADS, &downloads)?;
        Ok(file)
    }

    /// Makes a loan longer. The end date is inside the book, so a downloaded one is fetched again.
    pub fn renew(&self, card: u32, loan: &str) -> Result<()> {
        self.with(card, |service| service.renew(loan))?;
        if self.read::<Downloads>(DOWNLOADS).get(&key(card, loan)).is_some_and(|f| f.exists()) {
            self.download(card, loan, "").map_err(|e| Error::OnlyRenewed(Box::new(e)))?;
        }
        Ok(())
    }

    /// Returns a loan, or cancels a hold. Once downloaded, a loan can only go back through Adobe.
    pub fn give_back(&self, card: u32, loan: &str) -> Result<()> {
        let mut downloads: Downloads = self.read(DOWNLOADS);
        match downloads.get(&key(card, loan)).filter(|f| f.exists()) {
            Some(file) => adobe::give_back(&self.home, &Net::default(), file)?,
            None => self.with(card, |service| service.cancel(loan))?,
        }
        downloads.remove(&key(card, loan));
        self.write(DOWNLOADS, &downloads)
    }

    /// Removes books that have ended, which nothing can open any more.
    fn tidy(&self, card: u32, loans: &[Loan]) -> Result<()> {
        let mut downloads: Downloads = self.read(DOWNLOADS);
        let before = downloads.len();
        let now = Clock::new(&self.home).now()?;
        downloads.retain(|name, file| {
            let ours = name.strip_prefix(&format!("{card}/"));
            let gone = ours.is_some_and(|id| !loans.iter().any(|l| l.id == id));
            let ended = || unlock::open(file).map_or(!file.exists(), |(_, rights)| rights.ended(now));
            if gone && ended() {
                let _ = fs::remove_file(file);
                return false;
            }
            true
        });
        if downloads.len() == before { Ok(()) } else { self.write(DOWNLOADS, &downloads) }
    }

    /// A name for a new book that isn't taken.
    fn unused(&self, title: &str) -> PathBuf {
        let name = file_name(title);
        (1..)
            .map(|n| if n == 1 { format!("{name}.loan") } else { format!("{name} ({n}).loan") })
            .map(|n| self.folder.join(n))
            .find(|f| !f.exists())
            .expect("numbers don't run out")
    }

    /// These files only save time, so one that is missing or damaged starts again.
    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        fs::read(self.home.join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write(&self, name: &str, value: &impl Serialize) -> Result<()> {
        Ok(write_private(&self.home.join(name), &serde_json::to_vec(value).map_err(io::Error::from)?)?)
    }
}

/// Whether a download is there and lasts as long as its loan, which it doesn't if the loan was
/// renewed somewhere else.
fn current(file: &Path, loan: &Loan) -> bool {
    let Ok((_, rights)) = unlock::open(file) else { return false };
    match (rights.until, loan.until) {
        (Some(book), Some(loan)) => book + DAY > loan,
        _ => true,
    }
}

/// A title, without what the USB drive can't have in a name.
fn file_name(title: &str) -> String {
    let allowed = |c: char| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c };
    let mut name = title.chars().map(allowed).collect::<String>();
    name.truncate(name.floor_char_boundary(LONGEST_NAME));
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match name.trim_matches('.').trim() {
        "" => "Library book".into(),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_suit_the_usb_drive() {
        assert_eq!(file_name("Who? What: a/b"), "Who What a b");
        assert_eq!(file_name("..."), "Library book");
        assert!(file_name(&"é".repeat(300)).len() <= LONGEST_NAME);
    }

    #[test]
    fn a_second_book_of_the_same_name_gets_its_own_file() {
        let home = tempfile::tempdir().unwrap();
        let shelf = Shelf { home: home.path().into(), folder: home.path().into() };
        assert_eq!(shelf.unused("Emma"), home.path().join("Emma.loan"));
        fs::write(home.path().join("Emma.loan"), "").unwrap();
        assert_eq!(shelf.unused("Emma"), home.path().join("Emma (2).loan"));
    }

    #[test]
    fn a_missing_download_is_not_offered() {
        let home = tempfile::tempdir().unwrap();
        let shelf = Shelf { home: home.path().into(), folder: home.path().into() };
        let loan = r#"{"1":[{"id":"L1","book":{"id":"B","title":"Emma","author":"","available":false,
            "readable":true},"until":5,"renewals":1,"hold":false}]}"#;
        fs::write(home.path().join(BOOKS), loan).unwrap();
        fs::write(home.path().join(DOWNLOADS), r#"{"1/L1":"/nowhere"}"#).unwrap();
        let books = shelf.remembered(1);
        assert_eq!((books[0].loan.book.title.as_str(), &books[0].file), ("Emma", &None));
        assert!(shelf.remembered(2).is_empty());
    }
}
