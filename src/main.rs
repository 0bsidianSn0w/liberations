use liberations::{Error, adobe, borrowbox::BorrowBox, cards, net::Net, ram::Ram, unlock};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "\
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
liberations cancel CARD LOAN    cancel a hold, or return a loan that was never downloaded
liberations download CARD LOAN FILE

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

fn folder(variable: &str, default: &str) -> PathBuf {
    env::var_os(variable).map_or_else(|| default.into(), PathBuf::from)
}

/// Does something with a card, and keeps its session for next time.
fn with_card<T>(
    home: &Path,
    card: &str,
    act: impl FnOnce(&mut BorrowBox) -> liberations::Result<T>,
) -> liberations::Result<T> {
    let mut service = BorrowBox::open(cards::find(home, card.parse().map_err(|_| Error::WrongCard)?)?)?;
    let result = act(&mut service);
    cards::save(home, service.card())?;
    result
}

fn sign_in(home: &Path, library: &str) -> liberations::Result<u32> {
    #[derive(Deserialize)]
    struct Login {
        number: String,
        pin: String,
    }
    let login: Login = serde_json::from_reader(io::stdin()).map_err(|_| Error::WrongCard)?;
    let mut service = BorrowBox::visit(library)?;
    service.sign_in(&login.number, &login.pin)?;
    cards::save(home, service.card())
}

fn list_cards(home: &Path) -> liberations::Result<serde_json::Value> {
    let cards = cards::load(home)?;
    let shown = |c: &cards::Card| json!({ "id": c.id, "service": c.service, "library": c.library_name });
    Ok(cards.iter().map(shown).collect())
}

fn download(home: &Path, service: &mut BorrowBox, loan: &str, file: &str) -> liberations::Result<()> {
    let net = Net::default();
    adobe::register(home, &net)?;
    adobe::fetch(home, &net, &service.ticket(loan)?, file.as_ref())
}

fn main() -> ExitCode {
    // Not on the USB drive, where the key would be one copy away from anyone who plugs it in.
    let home = folder("LIBERATIONS_HOME", "/var/local/liberations");
    let ram = || Ram::open(&folder("LIBERATIONS_RAM", "/dev/shm/liberations"));

    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["unlock", owner, loan] => match owner.parse() {
            Ok(owner) => answer(ram().and_then(|r| unlock::unlock(&home, &r, owner, loan.as_ref()))),
            Err(_) => usage(),
        },
        ["lock", folder] => answer(ram().and_then(|r| r.remove(folder.as_ref()))),
        ["status", loan] => answer(unlock::status(&home, loan.as_ref())),

        ["register"] => answer(adobe::register(&home, &Net::default())),
        ["fetch", acsm, loan] => answer(
            fs::read_to_string(acsm)
                .map_err(Into::into)
                .and_then(|acsm| adobe::fetch(&home, &Net::default(), &acsm, loan.as_ref())),
        ),
        ["return", loan] => answer(adobe::give_back(&home, &Net::default(), loan.as_ref())),

        ["library", name] => answer(BorrowBox::visit(name).map(|b| b.card().library_name)),
        ["signin", name] => answer(sign_in(&home, name)),
        ["cards"] => answer(list_cards(&home)),
        ["signout", card] => {
            answer(card.parse().map_err(|_| Error::WrongCard).and_then(|c| cards::remove(&home, c)))
        }

        ["search", card, offset, words] => match offset.parse() {
            Ok(offset) => answer(with_card(&home, card, |b| b.search(words, offset))),
            Err(_) => usage(),
        },
        ["loans", card] => answer(with_card(&home, card, |b| b.loans())),
        ["borrow", card, book] => answer(with_card(&home, card, |b| b.borrow(book))),
        ["hold", card, book] => answer(with_card(&home, card, |b| b.hold(book))),
        ["renew", card, loan] => answer(with_card(&home, card, |b| b.renew(loan))),
        ["cancel", card, loan] => answer(with_card(&home, card, |b| b.cancel(loan))),
        ["download", card, loan, file] => answer(with_card(&home, card, |b| download(&home, b, loan, file))),

        ["version"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
