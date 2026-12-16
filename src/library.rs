//! What every library service deals in.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub author: String,
    pub series: Option<String>,
    pub cover: Option<String>,
    /// Whether it can be borrowed now. Otherwise it can be put on hold.
    pub available: bool,
    /// When the next copy is expected, in seconds since 1970.
    pub expected: Option<i64>,
    /// Whether it's of a kind that can be read here.
    pub readable: bool,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub books: Vec<Book>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loan {
    pub id: String,
    pub book: Book,
    /// When the loan ends, in seconds since 1970.
    pub until: Option<i64>,
    pub renewals: u32,
    /// Waiting for a copy, rather than borrowed.
    pub hold: bool,
}
