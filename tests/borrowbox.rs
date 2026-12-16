//! The BorrowBox client against a small stand-in for the service.

use liberations::{Error, borrowbox::BorrowBox, cards};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

const END: i64 = 1_798_761_600_000;

#[derive(Default)]
struct Library {
    /// The session that counts as signed in. Each sign-in makes a new one.
    session: u32,
    /// Every request after the home page and signing in.
    requests: Vec<String>,
}

fn serve() -> (String, Arc<Mutex<Library>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let library = Arc::new(Mutex::new(Library::default()));
    let shared = library.clone();
    thread::spawn(move || listener.incoming().for_each(|s| reply(s.unwrap(), &shared)));
    (base, library)
}

fn reply(mut stream: TcpStream, library: &Mutex<Library>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).unwrap() == 0 {
            return;
        }
    }
    let header = |name: &str| {
        let line = head.lines().find(|l| l.to_lowercase().starts_with(&format!("{name}:")));
        line.map(|l| l[name.len() + 1..].trim().to_owned()).unwrap_or_default()
    };
    let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    let (what, _) = head.split_once(" HTTP/").unwrap();

    let mut library = library.lock().unwrap();
    let mut cookie = String::new();
    let guarded = header("x-xsrf-token") == "token" && header("app-siteid") == "42";
    let signed_in = header("cookie").contains(&format!("session=s{};", library.session))
        || header("cookie").ends_with(&format!("session=s{}", library.session));
    let (status, answer) = match what {
        "GET /" => {
            cookie = "Set-Cookie: XSRF-TOKEN=token; Path=/\r\n".into();
            let data = json!({ "props": { "siteContext": { "siteId": "42", "siteName": "Test Library" } } });
            (
                200,
                format!(
                    "<html><script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script></html>"
                ),
            )
        }
        _ if !what.starts_with("GET") && !guarded => (403, String::new()),
        "POST /api/v1/auth/login" if body == r#"{"password":"1234","username":"C1"}"# => {
            library.session += 1;
            cookie = format!("Set-Cookie: session=s{}; Path=/; HttpOnly\r\n", library.session);
            (200, "{}".into())
        }
        "POST /api/v1/auth/login" => (401, r#"{"errorKeys":[]}"#.into()),
        _ if what.starts_with("POST /api/v1/search/products?siteId=42&") => {
            library.requests.push(body);
            let books = json!([product("B_1", "ePub", "AVAILABLE"), product("B_2", "PDF", "ON_LOAN")]);
            (200, json!({ "products": books, "totalCount": { "eBooks": 2, "eAudiobooks": 0 } }).to_string())
        }
        _ if !signed_in => (401, r#"{"errorKeys":[],"messages":["Invalid auth provided."]}"#.into()),
        _ => {
            library.requests.push(what.into());
            match what {
                "GET /api/v1/loans" => (200, loans()),
                "PUT /api/v1/loans/checkout?productId=B_9&loanType=loan" => {
                    (400, r#"{"errorKeys":["err.loan.request.invalid.notEnoughCredits"]}"#.into())
                }
                "GET /home/my-loans/access/7" => {
                    let data = json!({ "props": { "pageProps": { "accessInfo":
                        { "downloadInfo": { "acsUrl": "/book.acsm" } } } } });
                    (200, format!("<script id=\"__NEXT_DATA__\">{data}</script>"))
                }
                "GET /book.acsm" => (200, "<fulfillmentToken/>".into()),
                _ => (200, "{}".into()),
            }
        }
    };
    let length = answer.len();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\n{cookie}Content-Length: {length}\r\nConnection: close\r\n\r\n{answer}"
    )
    .unwrap();
}

fn product(id: &str, format: &str, status: &str) -> serde_json::Value {
    json!({
        "productId": id, "title": "A Book", "format": format, "downloadProtection": "encryptedAcs",
        "authors": [{ "name": "Ann" }, { "name": "Bob" }], "formatSpecifics": { "loanFormat": "eBooks" },
        "availability": { "status": status, "nextAvailableDate": END },
    })
}

fn loans() -> String {
    let mut audiobook = product("B_3", "MP3", "ON_LOAN");
    audiobook["formatSpecifics"]["loanFormat"] = "eAudiobooks".into();
    json!({ "loans": [
        { "id": 7, "loanType": "loan", "endDate": END, "renewalsLeft": 1, "product": product("B_1", "ePub", "ON_LOAN") },
        { "id": "8", "loanType": "loan", "endDate": END, "renewalsLeft": 0, "product": product("B_4", "ePub", "ON_LOAN") },
        { "id": 9, "loanType": "reserve", "product": product("B_2", "ePub", "ON_LOAN") },
        { "id": 10, "loanType": "loan", "endDate": END, "product": audiobook },
    ] })
    .to_string()
}

fn signed_in() -> (BorrowBox, Arc<Mutex<Library>>) {
    let (base, library) = serve();
    let mut service = BorrowBox::visit_at(&base, "test").unwrap();
    service.sign_in(" C1 ", "1234").unwrap();
    (service, library)
}

#[test]
fn searching_needs_no_card() {
    let (base, library) = serve();
    let mut service = BorrowBox::visit_at(&base, "test").unwrap();
    assert_eq!(service.card().library_name, "Test Library");
    let page = service.search("some \"words\"", 0).unwrap();
    assert_eq!(page.total, 2);
    assert_eq!(page.books[0].author, "Ann, Bob");
    assert!(page.books[0].available && page.books[0].readable);
    assert!(!page.books[1].available && !page.books[1].readable);
    assert_eq!(page.books[1].expected, Some(END / 1000));
    assert!(library.lock().unwrap().requests[0].contains(r#""TITLE":"some \"words\"""#));
}

#[test]
fn a_wrong_pin_is_refused() {
    let (base, _) = serve();
    let mut service = BorrowBox::visit_at(&base, "test").unwrap();
    assert!(matches!(service.sign_in("C1", "9999"), Err(Error::WrongCard)));
}

#[test]
fn loans_and_holds_are_listed_without_audiobooks() {
    let (mut service, _) = signed_in();
    let loans = service.loans().unwrap();
    let summary: Vec<_> = loans.iter().map(|l| (l.id.as_str(), l.hold, l.until, l.renewals)).collect();
    let end = Some(END / 1000);
    assert_eq!(summary, [("7", false, end, 1), ("8", false, end, 0), ("9", true, None, 0)]);
}

#[test]
fn a_lost_session_is_started_again() {
    let (mut service, library) = signed_in();
    library.lock().unwrap().session = 50;
    assert_eq!(service.loans().unwrap().len(), 3);
}

#[test]
fn loans_are_borrowed_renewed_and_cancelled() {
    let (mut service, library) = signed_in();
    service.borrow("B_1").unwrap();
    service.hold("B_2").unwrap();
    service.renew("7").unwrap();
    service.cancel("9").unwrap();
    let requests = library.lock().unwrap().requests.clone();
    assert_eq!(
        requests,
        [
            "PUT /api/v1/loans/checkout?productId=B_1&loanType=loan",
            "PUT /api/v1/loans/checkout?productId=B_2&loanType=reserve",
            "GET /api/v1/loans",
            "PUT /api/v1/loans/7?currentEndDate=1798761600000",
            "DELETE /api/v1/loans/9",
        ]
    );
}

#[test]
fn refusals_say_why() {
    let (mut service, _) = signed_in();
    let refused = service.renew("8");
    assert!(matches!(refused, Err(Error::Refused(m)) if m.contains("can't be renewed")), "{refused:?}");
    assert!(matches!(service.renew("9"), Err(Error::Refused(_))));
    assert!(matches!(service.borrow("B_9"), Err(Error::Refused(m)) if m.contains("limit")));
    assert!(matches!(service.borrow("B_1&loanType=x"), Err(Error::Service(_))));
}

#[test]
fn the_ticket_comes_from_the_loans_page() {
    let (mut service, _) = signed_in();
    assert_eq!(service.ticket("7").unwrap(), "<fulfillmentToken/>");
}

#[test]
fn cards_are_kept_privately_with_their_session() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let (service, _) = signed_in();
    let id = cards::save(home.path(), service.card()).unwrap();
    assert_eq!(cards::save(home.path(), service.card()).unwrap(), id);
    let card = cards::find(home.path(), id).unwrap();
    assert_eq!(card.cookies["session"], "s1");
    let mode = home.path().join("cards.json").metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    cards::remove(home.path(), id).unwrap();
    assert!(cards::load(home.path()).unwrap().is_empty());
}

/// Needs the internet: `cargo test --test borrowbox -- --ignored`
#[test]
#[ignore]
fn a_real_library_can_be_searched() {
    let mut service = BorrowBox::visit("https://hampshire.borrowbox.com/").unwrap();
    assert_eq!(service.card().library_name, "Hampshire Library Service");
    let page = service.search("conan doyle", 0).unwrap();
    assert!(page.books.iter().any(|b| b.author.contains("Conan Doyle") && b.readable));
    assert!(matches!(BorrowBox::visit("no-such-library"), Err(Error::NoLibrary)));
}
