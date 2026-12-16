//! Liberations in a window of its own, for the Kindle's home screen.
//!
//! One thread owns `App`. Anything slow happens on another, in order, and comes back as a `Msg`.

#[allow(clippy::too_many_arguments)]
mod gfx;
#[allow(clippy::too_many_arguments, clippy::collapsible_if)]
mod look;
mod mock;
mod screens;
mod window;

pub use mock::{icon, mockups};
pub use window::{run, stop};

use gfx::*;
use liberations::{
    Error, Result,
    borrowbox::BorrowBox,
    identity::write_private,
    library::Book,
    net::Net,
    shelf::{Item, Shelf},
};
use look::Look;
use screens::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use time::{OffsetDateTime, macros::format_description};

const SETTINGS: &str = "settings.json";
const DAY: i64 = 24 * 60 * 60;
const MAX_COVER: u64 = 5 << 20;
/// Enough for anything that's likely to be looked at again. Each takes about 0.1 MB.
const MOST_COVERS: usize = 100;

type Job = Box<dyn FnOnce(&Shelf) + Send>;
type Then = Box<dyn FnOnce(&mut App) + Send>;

pub enum Msg {
    Tap(f32, f32),
    Swipe(i32),
    Size(u32, u32),
    Paint,
    Show,
    Quit,
    Done(Then),
    Cover(String, Art),
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Words,
    Library,
    Number,
    Pin,
}

/// Pages on top of the one whose tab is chosen. Loans and books come with their card.
enum Page {
    Loan(u32, Item),
    Book(u32, Book),
    GiveBack(u32, Item),
    SignOut(u32, String),
    Type { field: Field, text: String, hidden: bool },
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    look: String,
}

#[derive(Default)]
struct Search {
    words: String,
    found: Vec<(u32, Book)>,
    /// How far into each library's results this has read.
    offset: u64,
    more: bool,
}

pub struct App {
    home: PathBuf,
    c: Canvas,
    fonts: Fonts,
    look: Look,
    tab: usize,
    /// Which part of the tab's list is in view.
    page: usize,
    pages: usize,
    stack: Vec<Page>,
    keys: Keys,
    hits: Hits,
    cards: Vec<(u32, String)>,
    loans: Vec<(u32, Item)>,
    /// Looking for changes to the loans, which doesn't stop anyone from using them.
    checking: bool,
    search: Search,
    /// What is being signed in to, for the pages after the first.
    library: String,
    library_name: String,
    covers: HashMap<String, Art>,
    /// What everyone has to wait for.
    busy: Option<String>,
    notice: Option<String>,
    jobs: Sender<Job>,
    wanted: Sender<String>,
    send: Sender<Msg>,
    dirty: bool,
    quit: bool,
    /// The book to open in KOReader after closing.
    read: Option<PathBuf>,
}

impl App {
    fn new(shelf: Shelf, size: (u32, u32), send: Sender<Msg>) -> App {
        let settings: Settings = fs::read(shelf.home.join(SETTINGS))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        let (jobs, todo) = channel::<Job>();
        let home = shelf.home.clone();
        let cards = cards(&shelf);
        let loans = cards.iter().flat_map(|c| shelf.remembered(c.0).into_iter().map(|l| (c.0, l))).collect();
        std::thread::spawn(move || todo.into_iter().for_each(|job| job(&shelf)));
        let (wanted, urls) = channel::<String>();
        let covers = send.clone();
        std::thread::spawn(move || {
            let net = Net::default();
            for url in urls {
                let art = cover(&net, &url).map(Arc::new);
                if covers.send(Msg::Cover(url, art)).is_err() {
                    return;
                }
            }
        });
        let mut app = App {
            home,
            c: canvas(size),
            fonts: Fonts::load(),
            look: Look::from_key(&settings.look),
            tab: 0,
            page: 0,
            pages: 1,
            stack: vec![],
            keys: Keys::Small,
            hits: vec![],
            cards,
            loans,
            checking: false,
            search: Search::default(),
            library: String::new(),
            library_name: String::new(),
            covers: HashMap::new(),
            busy: None,
            notice: None,
            jobs,
            wanted,
            send,
            dirty: true,
            quit: false,
            read: None,
        };
        app.sort();
        app.check();
        app
    }

    /// Does something slow elsewhere, and then something here with the result.
    fn work<T: Send + 'static>(
        &mut self,
        job: impl FnOnce(&Shelf) -> Result<T> + Send + 'static,
        then: impl FnOnce(&mut App, Result<T>) + Send + 'static,
    ) {
        let send = self.send.clone();
        let _ = self.jobs.send(Box::new(move |shelf| {
            let result = catch_unwind(AssertUnwindSafe(|| job(shelf)))
                .unwrap_or_else(|_| Err(Error::Service("something went wrong".into())));
            let _ = send.send(Msg::Done(Box::new(move |app| then(app, result))));
        }));
    }

    /// The same, while nothing else can be done. What goes wrong is shown.
    fn wait<T: Send + 'static>(
        &mut self,
        message: &str,
        job: impl FnOnce(&Shelf) -> Result<T> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.busy = Some(message.into());
        self.work(job, |app, result| {
            app.busy = None;
            match result {
                Ok(value) => then(app, value),
                Err(e) => app.say(&e.to_string()),
            }
        });
    }

    fn say(&mut self, s: &str) {
        self.notice = Some(s.into());
    }

    /// Looks for changes to the loans.
    fn check(&mut self) {
        if self.checking || self.cards.is_empty() {
            return;
        }
        self.checking = true;
        self.work(all_loans, |app, result| {
            app.checking = false;
            match result {
                Ok(loans) => app.set_loans(loans),
                Err(e) => app.say(&e.to_string()),
            }
        });
    }

    fn set_loans(&mut self, loans: Vec<(u32, Item)>) {
        self.loans = loans;
        self.sort();
        // A loan that's being looked at may have changed, or gone.
        if let Some(Page::Loan(card, item)) = self.stack.last_mut() {
            match self.loans.iter().find(|(c, i)| c == card && i.loan.id == item.loan.id) {
                Some((_, new)) => *item = new.clone(),
                None => self.stack.clear(),
            }
        }
    }

    /// What ends first comes first, then holds.
    fn sort(&mut self) {
        self.loans.sort_by_key(|(_, i)| (i.loan.hold, i.loan.until.unwrap_or(i64::MAX)));
    }

    pub fn handle(&mut self, msg: Msg) {
        self.dirty = true;
        match msg {
            Msg::Size(w, h) => self.c = canvas((w, h)),
            Msg::Paint => {}
            Msg::Show => self.check(),
            Msg::Quit => self.quit = true,
            Msg::Done(then) => then(self),
            Msg::Cover(url, art) => {
                self.covers.insert(url, art);
            }
            Msg::Swipe(by) if self.stack.is_empty() && self.busy.is_none() => self.turn(by),
            Msg::Swipe(_) => self.dirty = false,
            Msg::Tap(x, y) => {
                let (x, y) = (x / self.c.s, y / self.c.s);
                let inside = |r: &[f32; 4]| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
                // What was drawn last is on top.
                let tap = self.hits.iter().rev().find(|(r, _)| inside(r)).map(|h| h.1);
                if self.busy.is_some() && tap != Some(Tap::Exit) {
                    self.dirty = false;
                    return;
                }
                self.dirty = self.notice.take().is_some() || tap.is_some();
                if let Some(tap) = tap {
                    self.tap(tap);
                }
            }
        }
    }

    fn tap(&mut self, tap: Tap) {
        match tap {
            Tap::Dismiss => {}
            Tap::Exit => self.quit = true,
            Tap::Tab(tab) => {
                if tab == 0 {
                    self.check();
                }
                (self.tab, self.page) = (tab, 0);
                if tab == 1 && self.search.words.is_empty() && !self.cards.is_empty() {
                    self.tap(Tap::Search);
                }
            }
            Tap::Page(by) => self.turn(by),
            Tap::Back => {
                self.stack.pop();
                self.keys = Keys::Small;
            }
            Tap::Loan(i) => self.stack.extend(self.loans.get(i).map(|(c, l)| Page::Loan(*c, l.clone()))),
            Tap::Found(i) => {
                self.stack.extend(self.search.found.get(i).map(|(c, b)| Page::Book(*c, b.clone())))
            }
            Tap::Card(i) => {
                self.stack.extend(self.cards.get(i).map(|(c, name)| Page::SignOut(*c, name.clone())))
            }
            Tap::AddCard => self.type_in(Field::Library, String::new()),
            Tap::Search => self.type_in(Field::Words, self.search.words.clone()),
            Tap::Look(look) => {
                self.look = look;
                let settings = Settings { look: look.key().into() };
                let json = serde_json::to_vec(&settings).expect("plain data");
                if let Err(e) = write_private(&self.home.join(SETTINGS), &json) {
                    self.say(&format!("That choice couldn't be saved. {e}"));
                }
            }
            Tap::Key(_) | Tap::Shift | Tap::Symbols | Tap::Rub | Tap::Peek => self.key(tap),
            Tap::Done => self.typed(),
            Tap::Read | Tap::Renew | Tap::Return | Tap::GiveBack => self.on_loan(tap),
            Tap::Borrow | Tap::Hold => self.take(tap == Tap::Hold),
            Tap::SignOut => {
                let Some(Page::SignOut(card, _)) = self.stack.pop() else { return };
                self.wait(
                    "Signing out…",
                    move |shelf| shelf.sign_out(card).map(|()| cards(shelf)),
                    move |app, cards| {
                        app.cards = cards;
                        app.loans.retain(|l| l.0 != card);
                        app.search = Search::default();
                    },
                );
            }
        }
    }

    fn turn(&mut self, by: i32) {
        if by < 0 {
            self.page = self.page.saturating_sub(1);
        } else if self.page + 1 < self.pages {
            self.page += 1;
        } else if self.tab == 1 && self.search.more {
            self.find(true);
        }
    }

    // ---- typing ----

    fn type_in(&mut self, field: Field, text: String) {
        self.keys = Keys::Small;
        self.stack.push(Page::Type { field, text, hidden: field == Field::Pin });
    }

    fn key(&mut self, tap: Tap) {
        let Some(Page::Type { text, hidden, .. }) = self.stack.last_mut() else { return };
        match tap {
            Tap::Key(c) if text.chars().count() < 100 => {
                text.push(c);
                // One capital at a time, as on most keyboards.
                if self.keys == Keys::Big {
                    self.keys = Keys::Small;
                }
            }
            Tap::Rub => drop(text.pop()),
            Tap::Peek => *hidden = !*hidden,
            Tap::Shift => self.keys = if self.keys == Keys::Big { Keys::Small } else { Keys::Big },
            Tap::Symbols => self.keys = if self.keys == Keys::Signs { Keys::Small } else { Keys::Signs },
            _ => {}
        }
    }

    fn typed(&mut self) {
        let Some(Page::Type { field, text, .. }) = self.stack.last() else { return };
        let (field, text) = (*field, if *field == Field::Pin { text.clone() } else { text.trim().into() });
        if text.is_empty() {
            return;
        }
        match field {
            Field::Words => {
                self.stack.pop();
                self.search = Search { words: text, ..Search::default() };
                self.page = 0;
                self.find(false);
            }
            Field::Library => self.wait(
                "Looking for your library…",
                move |_| BorrowBox::visit(&text).map(|b| (text, b.card().library_name)),
                |app, names| {
                    (app.library, app.library_name) = names;
                    app.type_in(Field::Number, String::new());
                },
            ),
            Field::Number => self.type_in(Field::Pin, String::new()),
            Field::Pin => {
                self.stack.pop(); // if it's wrong, the number may be too
                let Some(Page::Type { text: number, .. }) = self.stack.last() else { return };
                let (library, number) = (self.library.clone(), number.trim().to_owned());
                self.wait(
                    "Signing in…",
                    move |shelf| shelf.sign_in(&library, &number, &text).map(|_| cards(shelf)),
                    |app, cards| {
                        app.cards = cards;
                        app.stack.clear();
                        (app.tab, app.page) = (0, 0);
                        app.check();
                    },
                );
            }
        }
    }

    // ---- finding books ----

    /// Asks every library. `turn` is whether to go on to the new page afterwards.
    fn find(&mut self, turn: bool) {
        let (words, offset) = (self.search.words.clone(), self.search.offset);
        let cards: Vec<u32> = self.cards.iter().map(|c| c.0).collect();
        self.wait(
            "Searching…",
            move |shelf| {
                let (mut found, mut read, mut more) = (vec![], 0, false);
                for card in cards {
                    let page = shelf.search(card, &words, offset)?;
                    let end = offset + page.books.len() as u64;
                    read = read.max(page.books.len() as u64);
                    more |= !page.books.is_empty() && end < page.total;
                    // Only what can be read here, rather than disappointing people later.
                    found.extend(page.books.into_iter().filter(|b| b.readable).map(|b| (card, b)));
                }
                Ok((found, offset + read, more))
            },
            move |app, (found, offset, more)| {
                let new = !found.is_empty();
                app.search.found.extend(found);
                (app.search.offset, app.search.more) = (offset, more);
                if turn && new {
                    app.page += 1;
                }
            },
        );
    }

    /// Borrows a book, or puts it on hold, and goes to it.
    fn take(&mut self, hold: bool) {
        let Some(Page::Book(card, book)) = self.stack.last() else { return };
        let (card, id) = (*card, book.id.clone());
        self.wait(
            if hold { "Placing a hold…" } else { "Borrowing…" },
            move |shelf| {
                if hold {
                    shelf.hold(card, &id)?
                } else {
                    shelf.borrow(card, &id)?
                }
                Ok((id, all_loans(shelf)))
            },
            move |app, (id, loans)| {
                app.stack.clear();
                (app.tab, app.page) = (0, 0);
                for (_, book) in app.search.found.iter_mut().filter(|(c, b)| *c == card && b.id == id) {
                    book.available = false;
                }
                match loans {
                    Ok(loans) => app.set_loans(loans),
                    Err(e) => return app.say(&e.to_string()),
                }
                let new = app.loans.iter().find(|(c, l)| *c == card && l.loan.book.id == id);
                app.stack.extend(new.map(|(c, l)| Page::Loan(*c, l.clone())));
            },
        );
    }

    // ---- loans ----

    fn on_loan(&mut self, tap: Tap) {
        let Some(Page::Loan(card, item) | Page::GiveBack(card, item)) = self.stack.last() else { return };
        let (card, item) = (*card, item.clone());
        let (id, title, hold) = (item.loan.id.clone(), item.loan.book.title.clone(), item.loan.hold);
        let then = |done: &'static str| {
            move |app: &mut App, (problem, loans): (Option<Error>, Result<Vec<_>>)| {
                app.say(done);
                match loans {
                    Ok(loans) => app.set_loans(loans),
                    Err(e) => app.say(&e.to_string()),
                }
                if let Some(e) = problem {
                    app.say(&e.to_string());
                }
            }
        };
        match tap {
            Tap::Read if window::koreader().is_none() => {
                self.say("Library books open in KOReader, which isn't on this Kindle yet.")
            }
            Tap::Read => match item.file {
                Some(file) => self.open(file),
                None => self.wait("Downloading…", move |shelf| shelf.download(card, &id, &title), App::open),
            },
            Tap::Renew => self.wait(
                "Renewing…",
                move |shelf| match shelf.renew(card, &id) {
                    Ok(()) => Ok((None, all_loans(shelf))),
                    Err(e @ Error::OnlyRenewed(_)) => Ok((Some(e), all_loans(shelf))),
                    Err(e) => Err(e),
                },
                then("Renewed."),
            ),
            Tap::Return => self.stack.push(Page::GiveBack(card, item)),
            _ => {
                self.stack.pop();
                self.wait(
                    if hold { "Cancelling the hold…" } else { "Returning…" },
                    move |shelf| shelf.give_back(card, &id).map(|()| (None, all_loans(shelf))),
                    then(if hold { "The hold is cancelled." } else { "Returned. Thank you!" }),
                );
            }
        }
    }

    fn open(&mut self, file: PathBuf) {
        self.read = Some(file);
        self.quit = true;
    }

    // ---- drawing ----

    fn draw(&mut self) {
        let covers = self.wanted_covers();
        let mut ui = Ui { c: &mut self.c, f: &self.fonts, look: self.look, hits: vec![] };
        let art = |book: &Book| book.cover.as_ref().and_then(|u| self.covers.get(u)).cloned().flatten();
        let now = now();
        let name = |card: &u32| self.cards.iter().find(|c| c.0 == *card).map_or("", |c| c.1.as_str());
        match self.stack.last() {
            Some(Page::Loan(card, item)) => {
                let (loan, book) = (&item.loan, &item.loan.book);
                let mut notes = vec![];
                if let Some(until) = loan.until.filter(|_| !loan.hold) {
                    notes.push(format!("Until {}", date(until)));
                }
                notes.push(name(card).into());
                let mut buttons = vec![];
                if loan.hold {
                    buttons.push(("Cancel the hold", Tap::Return));
                } else {
                    if book.readable {
                        buttons.push((
                            if item.file.is_some() { "Read" } else { "Download and read" },
                            Tap::Read,
                        ));
                    }
                    if loan.renewals > 0 {
                        buttons.push(("Renew", Tap::Renew));
                    }
                    buttons.push(("Return", Tap::Return));
                }
                ui.book(&detail(book, time_left(item, now), notes, art(book)), &buttons);
            }
            Some(Page::Book(card, book)) => {
                let (state, button) = if book.available {
                    ("Available now", ("Borrow", Tap::Borrow))
                } else {
                    ("On loan to someone else", ("Place a hold", Tap::Hold))
                };
                let mut notes = vec![name(card).to_owned()];
                if let Some(expected) = book.expected.filter(|_| !book.available) {
                    notes.insert(0, format!("Expected back on {}", date(expected)));
                }
                ui.book(&detail(book, state.into(), notes, art(book)), &[button]);
            }
            Some(Page::GiveBack(_, item)) => {
                let title = &item.loan.book.title;
                if item.loan.hold {
                    let buttons = [("Cancel the hold", Tap::GiveBack), ("Keep it", Tap::Back)];
                    ui.question("Cancel the hold", &format!("Stop waiting for {title}?"), &buttons);
                } else {
                    let buttons = [("Return", Tap::GiveBack), ("Keep it", Tap::Back)];
                    ui.question("Return", &format!("Return {title} to the library?"), &buttons);
                }
            }
            Some(Page::SignOut(_, library)) => ui.question(
                "Sign out",
                &format!("Sign out of {library}? Books you have borrowed stay borrowed."),
                &[("Sign out", Tap::SignOut), ("Stay signed in", Tap::Back)],
            ),
            Some(Page::Type { field, text, hidden }) => {
                let number = format!("Your card number at {}", self.library_name);
                let (title, hint, done) = match field {
                    Field::Words => ("Find a book", "Title, author or series", "Search"),
                    Field::Library => (
                        "Your library",
                        "Its name in BorrowBox: the first part of the address of its BorrowBox website, \
                         as in name.borrowbox.com.",
                        "Next",
                    ),
                    Field::Number => ("Library card", number.as_str(), "Next"),
                    Field::Pin => ("PIN", "The PIN or password for your library card", "Sign in"),
                };
                let hidden = (*field == Field::Pin).then_some(*hidden);
                ui.keyboard(&Typing { title, hint, text, keys: self.keys, hidden, done });
            }
            None => {
                let y = ui.top(TABS[self.tab]);
                self.pages = 1;
                let welcome = Some(("Sign in to your library", Tap::AddCard));
                match self.tab {
                    0 if self.cards.is_empty() => ui.message(
                        "Borrow books from your library, and read them here. All you need is a library \
                         card.",
                        welcome,
                    ),
                    0 if self.loans.is_empty() && self.checking => ui.message("Getting your books…", None),
                    0 if self.loans.is_empty() => {
                        ui.message("Nothing borrowed at the moment.", Some(("Find a book", Tap::Tab(1))))
                    }
                    0 => {
                        let several = self.cards.len() > 1;
                        let mut lines = vec![];
                        for (i, (card, item)) in self.loans.iter().enumerate() {
                            let first_hold = item.loan.hold && (i == 0 || !self.loans[i - 1].1.loan.hold);
                            if first_hold {
                                lines.push(Line::Section("On hold".into()));
                            }
                            let book = &item.loan.book;
                            let library = if several { name(card) } else { "" };
                            lines.push(Line::Row(Row {
                                title: book.title.clone(),
                                sub: joined(&book.author, library),
                                right: if item.loan.hold { String::new() } else { time_left(item, now) },
                                cover: Some(art(book)),
                                tap: Some(Tap::Loan(i)),
                                ..Row::default()
                            }));
                        }
                        self.pages = ui.list(y, &lines, self.page, false);
                    }
                    1 if self.cards.is_empty() => {
                        ui.message("Sign in to your library to find its books.", welcome)
                    }
                    1 => {
                        let y = ui.search_box(y, &self.search.words) + 6.0;
                        let searched = !self.search.words.is_empty() && self.busy.is_none();
                        if self.search.found.is_empty() && searched && !self.search.more {
                            ui.message("No books found.", None);
                        }
                        let several = self.cards.len() > 1;
                        let row = |(i, (card, book)): (usize, &(u32, Book))| {
                            Line::Row(Row {
                                title: book.title.clone(),
                                sub: joined(&book.author, if several { name(card) } else { "" }),
                                right: if book.available { "Available" } else { "On loan" }.into(),
                                cover: Some(art(book)),
                                tap: Some(Tap::Found(i)),
                                ..Row::default()
                            })
                        };
                        let lines: Vec<Line> = self.search.found.iter().enumerate().map(row).collect();
                        self.pages = ui.list(y, &lines, self.page, self.search.more);
                    }
                    _ => {
                        let mut lines = vec![Line::Section("Library cards".into())];
                        lines.extend(self.cards.iter().enumerate().map(|(i, (_, name))| {
                            let (title, right) = (name.clone(), "Sign out".into());
                            Line::Row(Row { title, right, tap: Some(Tap::Card(i)), ..Row::default() })
                        }));
                        let (title, tap) = ("Add a library card".into(), Some(Tap::AddCard));
                        lines.push(Line::Row(Row { title, tap, ..Row::default() }));
                        lines.push(Line::Section("Appearance".into()));
                        lines.extend(Look::ALL.map(|look| {
                            let (title, ticked) = (look.name().into(), look == self.look);
                            Line::Row(Row { title, ticked, tap: Some(Tap::Look(look)), ..Row::default() })
                        }));
                        self.pages = ui.list(y, &lines, self.page, false);
                    }
                }
                self.page = self.page.min(self.pages - 1);
                ui.tabs(self.tab);
            }
        }
        if let Some(s) = self.busy.as_deref().or(self.notice.as_deref()) {
            let place = match self.stack.last() {
                None => Place::AboveTabs,
                Some(Page::Type { .. }) => Place::AboveKeyboard,
                Some(_) => Place::Bottom,
            };
            ui.notice(s, place);
        }
        self.hits = ui.hits;
        self.dirty = false;
        for url in covers {
            self.covers.insert(url.clone(), None);
            let _ = self.wanted.send(url);
        }
    }

    /// Covers of the books being looked at that nobody has asked for yet.
    fn wanted_covers(&mut self) -> Vec<String> {
        if self.covers.len() > MOST_COVERS {
            self.covers.clear();
        }
        let books: Vec<&Book> = match (self.stack.last(), self.tab) {
            (Some(Page::Loan(_, item)), _) => vec![&item.loan.book],
            (Some(Page::Book(_, book)), _) => vec![book],
            (None, 0) => self.loans.iter().map(|l| &l.1.loan.book).collect(),
            (None, 1) => self.search.found.iter().map(|f| &f.1).collect(),
            _ => vec![],
        };
        let new = |url: &&String| !self.covers.contains_key(*url);
        books
            .into_iter()
            .filter_map(|b| b.cover.as_ref())
            .filter(new)
            .take(MOST_COVERS / 2)
            .cloned()
            .collect()
    }
}

fn cards(shelf: &Shelf) -> Vec<(u32, String)> {
    shelf.cards().unwrap_or_default().into_iter().map(|c| (c.id, c.library_name)).collect()
}

fn all_loans(shelf: &Shelf) -> Result<Vec<(u32, Item)>> {
    let mut all = vec![];
    for (card, _) in cards(shelf) {
        all.extend(shelf.loans(card)?.into_iter().map(|l| (card, l)));
    }
    Ok(all)
}

fn cover(net: &Net, url: &str) -> Option<Image> {
    let mut bytes = vec![];
    net.download(url, MAX_COVER, &mut bytes).ok()?;
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(48 << 20);
    reader.limits(limits);
    let grey = reader.decode().ok()?.thumbnail(400, 600).into_luma8();
    Some(Image { w: grey.width() as usize, h: grey.height() as usize, px: grey.into_raw() })
}

fn detail(book: &Book, state: String, notes: Vec<String>, cover: Art) -> Detail {
    Detail {
        title: book.title.clone(),
        author: book.author.clone(),
        series: book.series.clone().unwrap_or_default(),
        state,
        notes,
        cover,
    }
}

fn joined(a: &str, b: &str) -> String {
    [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn time_left(item: &Item, now: i64) -> String {
    if item.loan.hold {
        return "On hold".into();
    }
    match item.loan.until.map(|until| (until - now + DAY - 1).div_euclid(DAY)) {
        None => String::new(),
        Some(..=0) => "Ended".into(),
        Some(1) => "1 day left".into(),
        Some(days) => format!("{days} days left"),
    }
}

fn date(at: i64) -> String {
    let format = format_description!("[day padding:none] [month repr:long]");
    OffsetDateTime::from_unix_timestamp(at).ok().and_then(|d| d.format(format).ok()).unwrap_or_default()
}

fn canvas((w, h): (u32, u32)) -> Canvas {
    // Every Kindle so far has one of three densities, and its width gives it away.
    let dpi = match w.min(h) {
        0..=700 => 167.0,
        701..=1000 => 212.0,
        _ => 300.0,
    };
    Canvas::new(w.max(1), h.max(1), dpi)
}
