mod app;

use liberations::{
    Error, adobe, borrowbox::BorrowBox, cards::Card, net::Net, ram::Ram, shelf::Shelf, unlock,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{env, fs, io, path::PathBuf, process::ExitCode};

const USAGE: &str = "\
liberations app                 open the app, or bring it back
liberations stop                close it
liberations mockups FOLDER      draw its pages

liberations unlock OWNER LOAN   make a readable copy in memory for the process OWNER
liberations lock FOLDER         remove that copy
liberations status LOAN         say when a loan ends
liberations register            introduce this Kindle to Adobe, without a name
liberations fetch ACSM LOAN     exchange an .acsm file for the book
liberations return LOAN         give a loan back early

liberations library NAME        check a library's BorrowBox address
liberations signin NAME         sign in there, with {\"number\", \"pin\"} on standard input
liberations cards               the cards that are signed in
liberations signout CARD        forget a card

liberations search CARD OFFSET WORDS
liberations loans CARD
liberations borrow CARD BOOK
liberations hold CARD BOOK
liberations renew CARD LOAN
liberations giveback CARD LOAN  return a loan, or cancel a hold
liberations download CARD LOAN TITLE

liberations version";

/// Answers are one line of JSON, for the KOReader plugin.
fn answer(result: liberations::Result<impl Serialize>) -> ExitCode {
    let (value, code) = match result {
        Ok(value) => (serde_json::to_value(value), ExitCode::SUCCESS),
        Err(e) => (Ok(json!({ "error": e.code(), "message": e.to_string() })), ExitCode::FAILURE),
    };
    println!("{}", value.expect("answers are plain data"));
    code
}

fn id(card: &str) -> liberations::Result<u32> {
    card.parse().map_err(|_| Error::WrongCard)
}

fn folder(variable: &str, default: &str) -> PathBuf {
    env::var_os(variable).map_or_else(|| default.into(), PathBuf::from)
}

fn sign_in(shelf: &Shelf, library: &str) -> liberations::Result<u32> {
    #[derive(Deserialize)]
    struct Login {
        number: String,
        pin: String,
    }
    let login: Login = serde_json::from_reader(io::stdin()).map_err(|_| Error::WrongCard)?;
    shelf.sign_in(library, &login.number, &login.pin)
}

fn list_cards(shelf: &Shelf) -> liberations::Result<serde_json::Value> {
    let shown = |c: &Card| json!({ "id": c.id, "service": c.service, "library": c.library_name });
    Ok(shelf.cards()?.iter().map(shown).collect())
}

fn main() -> ExitCode {
    let shelf = Shelf {
        home: folder("LIBERATIONS_HOME", "/var/local/liberations"),
        folder: folder("LIBERATIONS_BOOKS", "/mnt/us/Library books"),
    };
    let home = &shelf.home;
    let ram = || Ram::open(&folder("LIBERATIONS_RAM", "/dev/shm/liberations"));

    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["app"] => window(app::run(shelf)),
        ["stop"] => {
            app::stop();
            ExitCode::SUCCESS
        }
        ["mockups", folder] => window(app::mockups(folder.as_ref(), (600, 744))),
        ["mockups", folder, "large"] => window(app::mockups(folder.as_ref(), (1264, 1600))),
        ["icon", file] => window(app::icon(file.as_ref())),

        ["unlock", owner, loan] => match owner.parse() {
            Ok(owner) => answer(ram().and_then(|r| unlock::unlock(home, &r, owner, loan.as_ref()))),
            Err(_) => usage(),
        },
        ["lock", folder] => answer(ram().and_then(|r| r.remove(folder.as_ref()))),
        ["status", loan] => answer(unlock::status(home, loan.as_ref())),

        ["register"] => answer(adobe::register(home, &Net::default())),
        ["fetch", acsm, loan] => answer(
            fs::read_to_string(acsm)
                .map_err(Into::into)
                .and_then(|acsm| adobe::fetch(home, &Net::default(), &acsm, loan.as_ref())),
        ),
        ["return", loan] => answer(adobe::give_back(home, &Net::default(), loan.as_ref())),

        ["library", name] => answer(BorrowBox::visit(name).map(|b| b.card().library_name)),
        ["signin", name] => answer(sign_in(&shelf, name)),
        ["cards"] => answer(list_cards(&shelf)),
        ["signout", card] => answer(id(card).and_then(|c| shelf.sign_out(c))),

        ["search", card, offset, words] => match offset.parse() {
            Ok(offset) => answer(id(card).and_then(|c| shelf.search(c, words, offset))),
            Err(_) => usage(),
        },
        ["loans", card] => answer(id(card).and_then(|c| shelf.loans(c))),
        ["borrow", card, book] => answer(id(card).and_then(|c| shelf.borrow(c, book))),
        ["hold", card, book] => answer(id(card).and_then(|c| shelf.hold(c, book))),
        ["renew", card, loan] => answer(id(card).and_then(|c| shelf.renew(c, loan))),
        ["giveback", card, loan] => answer(id(card).and_then(|c| shelf.give_back(c, loan))),
        ["download", card, loan, title] => answer(id(card).and_then(|c| shelf.download(c, loan, title))),

        ["version"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn window(result: Result<(), String>) -> ExitCode {
    let Err(e) = result else { return ExitCode::SUCCESS };
    eprintln!("liberations: {e}");
    ExitCode::FAILURE
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
