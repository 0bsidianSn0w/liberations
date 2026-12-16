//! BorrowBox, through the same web service as its website.
//!
//! The service isn't documented. What is known of it comes from the website's own code, so
//! anything that isn't essential is allowed to be missing.

use crate::{
    Error, Result,
    cards::Card,
    library::{Book, Loan, Page},
    net::Net,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const SERVICE: &str = "borrowbox";
pub const PAGE: u64 = 20;

pub struct BorrowBox {
    net: Net,
    base: String,
    card: Card,
}

impl BorrowBox {
    /// Looks in without signing in, which is enough to search. `library` is the first part of its
    /// BorrowBox address, or the whole address.
    pub fn visit(library: &str) -> Result<Self> {
        let library = library.trim().to_lowercase();
        let library = library.trim_start_matches("https://").trim_end_matches('/');
        let library = library.strip_suffix(".borrowbox.com").unwrap_or(library);
        if library.is_empty() || !library.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Error::NoLibrary);
        }
        Self::visit_at(&address(library), library)
    }

    pub fn visit_at(base: &str, library: &str) -> Result<Self> {
        let card = Card { service: SERVICE.into(), library: library.into(), ..Card::default() };
        let mut service = BorrowBox { net: Net::default(), base: base.into(), card };
        service.refresh()?;
        Ok(service)
    }

    pub fn sign_in(&mut self, number: &str, pin: &str) -> Result<()> {
        self.card.number = number.trim().into();
        self.card.pin = pin.trim().into();
        self.log_in()
    }

    pub fn open(card: Card) -> Result<Self> {
        let base = address(&card.library);
        let net = Net::default();
        net.set_cookies(&base, &card.cookies)?;
        Ok(BorrowBox { net, base, card })
    }

    /// The card, with the latest session to carry on with next time.
    pub fn card(&self) -> Card {
        Card { cookies: self.net.cookies(), ..self.card.clone() }
    }

    /// Starts a session from scratch.
    fn refresh(&mut self) -> Result<()> {
        let home = self.net.get(&format!("{}/", self.base))?;
        // An unknown library has a home page too, but nothing to say about itself.
        let site = page_data(&home)
            .and_then(|d| Site::deserialize(&d["props"]["siteContext"]).ok())
            .ok_or(Error::NoLibrary)?;
        self.card.site = site.site_id;
        self.card.library_name = site.site_name;
        if self.card.number.is_empty() { Ok(()) } else { self.log_in() }
    }

    fn log_in(&self) -> Result<()> {
        let login = json!({ "username": self.card.number, "password": self.card.pin });
        match self.send("POST", "/api/v1/auth/login", Some(&login))? {
            (200..300, _) => Ok(()),
            (status @ 500.., _) => Err(Error::Service(format!("status {status}"))),
            _ => Err(Error::WrongCard),
        }
    }

    pub fn search(&mut self, words: &str, offset: u64) -> Result<Page> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            products: Vec<Product>,
            #[serde(default)]
            total_count: BTreeMap<String, u64>,
        }
        let words = words.trim();
        let (term, sort) = if words.is_empty() {
            (json!({}), "MOST_POPULAR")
        } else {
            (json!({ "TITLE": words, "AUTHOR": words, "SERIES": words, "ISBN": words }), "RELEVANCE")
        };
        let path = format!(
            "/api/v1/search/products?siteId={}&language=en&offset={offset}&limit={PAGE}&sortBy={sort}",
            self.card.site
        );
        let body = json!({
            "searchOperation": "DISJUNCTION",
            "searchTerm": term,
            "fuzzy": false,
            "filters": { "loanFormat": ["eBooks"] },
        });
        let answer: Answer = read(&self.call("POST", &path, Some(&body))?)?;
        Ok(Page {
            total: answer.total_count.get("eBooks").copied().unwrap_or(0),
            books: answer.products.into_iter().map(Book::from).collect(),
        })
    }

    /// Books that are borrowed or on hold. Audiobooks and magazines are left out.
    pub fn loans(&mut self) -> Result<Vec<Loan>> {
        #[derive(Deserialize)]
        struct Answer {
            loans: Vec<LoanEntry>,
        }
        let answer: Answer = read(&self.call("GET", "/api/v1/loans", None)?)?;
        Ok(answer.loans.into_iter().filter(|l| l.product.is_ebook()).map(Loan::from).collect())
    }

    pub fn borrow(&mut self, book: &str) -> Result<()> {
        self.check_out(book, "loan")
    }

    pub fn hold(&mut self, book: &str) -> Result<()> {
        self.check_out(book, "reserve")
    }

    fn check_out(&mut self, book: &str, kind: &str) -> Result<()> {
        let path = format!("/api/v1/loans/checkout?productId={}&loanType={kind}", id(book)?);
        self.call("PUT", &path, None).map(drop)
    }

    /// Makes a loan longer. The end date is inside the book, so it has to be downloaded again.
    pub fn renew(&mut self, loan: &str) -> Result<()> {
        let loans = self.loans()?;
        let loan = loans.iter().find(|l| l.id == loan && !l.hold).ok_or(Error::Refused(RETURNED))?;
        let until = loan.until.filter(|_| loan.renewals > 0).ok_or(Error::Refused(NO_RENEWALS))?;
        let path = format!("/api/v1/loans/{}?currentEndDate={}", id(&loan.id)?, until * 1000);
        self.call("PUT", &path, None).map(drop)
    }

    /// Cancels a hold, or returns a loan that was never downloaded. After that, it can only be
    /// returned through Adobe.
    pub fn cancel(&mut self, loan: &str) -> Result<()> {
        self.call("DELETE", &format!("/api/v1/loans/{}", id(loan)?), None).map(drop)
    }

    /// The `.acsm` file that Adobe exchanges for the book. It is only good for a few hours.
    pub fn ticket(&mut self, loan: &str) -> Result<String> {
        let page = self.call("GET", &format!("/home/my-loans/access/{}", id(loan)?), None)?;
        let data = page_data(&page).ok_or_else(|| Error::Service("no page data".into()))?;
        let url = find(&data, "acsUrl").and_then(Value::as_str).ok_or(Error::Refused(NO_DOWNLOAD))?;
        let url = if url.starts_with('/') { format!("{}{url}", self.base) } else { url.into() };
        self.net.get(&url)
    }

    /// Sends a request, signing in again if the session has run out.
    fn call(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<String> {
        let mut answer = self.send(method, path, body)?;
        if matches!(answer.0, 401 | 403) {
            self.refresh()?;
            answer = self.send(method, path, body)?;
        }
        match answer {
            (200..300, text) => Ok(text),
            (status, text) => Err(refusal(status, &text)),
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, String)> {
        let token = self.net.cookies().remove("XSRF-TOKEN").unwrap_or_default();
        let headers =
            [("app-siteId", self.card.site.as_str()), ("app-language", "en"), ("X-XSRF-TOKEN", &token)];
        self.net.json(method, &format!("{}{path}", self.base), &headers, body)
    }
}

const RETURNED: &str = "This loan has already been returned.";
const NO_RENEWALS: &str = "This loan can't be renewed any more.";
const NO_DOWNLOAD: &str = "The library doesn't offer this book as a download.";

fn refusal(status: u16, answer: &str) -> Error {
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let key = answer["errorKeys"][0].as_str().unwrap_or("");
    Error::Refused(match key.rsplit('.').next().unwrap_or("") {
        "alreadyOnLoan" => "You already have this book.",
        "alreadyOnReserve" => "This book is already on hold for you.",
        "alreadyReturnedOrCancelled" => RETURNED,
        "availableOnlyForLoan" => "This book is free to borrow now.",
        "availableOnlyForReserve" => "Someone else has this book. You can put it on hold.",
        "notEnoughCredits" => "You've reached your library's limit. Return a book or cancel a hold first.",
        "ageRestriction" => "Your library card doesn't cover this book.",
        "fulfilled_by_ade" => {
            "This loan has been downloaded, so it has to be returned from the Kindle that has it."
        }
        "daily_limit_exceeded" | "weekly_limit_exceeded" | "monthly_limit_exceeded" => {
            "You've reached your library's limit on early returns."
        }
        "" => return Error::Service(format!("status {status}")),
        key => return Error::Service(key.to_owned()),
    })
}

fn address(library: &str) -> String {
    format!("https://{library}.borrowbox.com")
}

/// Ids go into addresses, so they mustn't be able to change them.
fn id(id: &str) -> Result<&str> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    if !id.is_empty() && id.bytes().all(plain) { Ok(id) } else { Err(Error::Service("a bad id".into())) }
}

fn read<'a, T: Deserialize<'a>>(json: &'a str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| Error::Service(e.to_string()))
}

/// The data that a page was made from, which the website leaves in it.
fn page_data(html: &str) -> Option<Value> {
    let script = &html[html.find("<script id=\"__NEXT_DATA__\"")?..];
    let json = &script[script.find('>')? + 1..script.find("</script>")?];
    serde_json::from_str(json).ok()
}

fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(key).or_else(|| map.values().find_map(|v| find(v, key))),
        Value::Array(list) => list.iter().find_map(|v| find(v, key)),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Site {
    site_id: String,
    site_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    product_id: String,
    title: String,
    #[serde(default)]
    authors: Vec<Author>,
    series_name: Option<String>,
    cover_url: Option<String>,
    format: Option<String>,
    download_protection: Option<String>,
    loan_format: Option<String>,
    #[serde(default)]
    format_specifics: FormatSpecifics,
    #[serde(default)]
    availability: Availability,
}

#[derive(Deserialize)]
struct Author {
    name: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FormatSpecifics {
    loan_format: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Availability {
    status: Option<String>,
    next_available_date: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoanEntry {
    id: Value,
    product: Product,
    loan_type: Option<String>,
    end_date: Option<i64>,
    renewals_left: Option<u32>,
}

impl Product {
    fn is_ebook(&self) -> bool {
        let kind = self.loan_format.as_ref().or(self.format_specifics.loan_format.as_ref());
        kind.is_none_or(|k| k == "eBooks")
    }
}

impl From<Product> for Book {
    fn from(p: Product) -> Self {
        let adobe = p.download_protection.as_deref() == Some("encryptedAcs");
        let epub = p.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("epub"));
        Book {
            readable: adobe && epub && p.is_ebook(),
            author: p.authors.into_iter().filter_map(|a| a.name).collect::<Vec<_>>().join(", "),
            id: p.product_id,
            title: p.title,
            series: p.series_name,
            cover: p.cover_url,
            available: p.availability.status.as_deref() == Some("AVAILABLE"),
            expected: p.availability.next_available_date.map(seconds),
        }
    }
}

impl From<LoanEntry> for Loan {
    fn from(l: LoanEntry) -> Self {
        Loan {
            id: l.id.as_str().map_or_else(|| l.id.to_string(), str::to_owned),
            book: l.product.into(),
            until: l.end_date.map(seconds),
            renewals: l.renewals_left.unwrap_or(0),
            hold: l.loan_type.as_deref() == Some("reserve"),
        }
    }
}

fn seconds(milliseconds: i64) -> i64 {
    milliseconds / 1000
}
