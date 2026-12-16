//! Reads `META-INF/rights.xml`: who a loan is for, when it ends, and its locked key.

use crate::{Error, Result, identity::Identity};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use roxmltree::{Document, Node};
use rsa::Pkcs1v15Encrypt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) const ADEPT: &str = "http://ns.adobe.com/adept";

pub type BookKey = [u8; 16];

#[derive(Debug)]
pub struct Rights {
    pub user: String,
    /// Seconds since 1970, or nothing for a book that isn't a loan and can be kept.
    pub until: Option<i64>,
    /// What Adobe's server calls the loan. Each renewal adds another.
    pub loans: Vec<String>,
    /// Where to return it.
    pub operator: Option<String>,
    encrypted_key: Vec<u8>,
}

impl Rights {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = Document::parse(xml).map_err(Error::damaged)?;
        let token = find(doc.root(), "licenseToken").ok_or_else(|| Error::damaged("no licence"))?;
        let text = |name| find(token, name).and_then(|n| n.text()).map(str::trim);

        // Renewing adds a permission to read until the new date beside the one for the old date, so
        // the last to end counts. Other things allowed, such as printing, don't matter here.
        let mut until = None;
        let mut endless = false;
        for display in token.descendants().filter(|n| n.has_tag_name((ADEPT, "display"))) {
            match find(display, "until") {
                Some(date) => {
                    let date = OffsetDateTime::parse(date.text().unwrap_or("").trim(), &Rfc3339)
                        .map_err(|_| Error::damaged("unreadable end date"))?;
                    until = until.max(Some(date.unix_timestamp()));
                }
                None => endless = true,
            }
        }
        let loan_token = find(doc.root(), "loanToken");
        // Never take a loan for a book to keep because its end date is somewhere unexpected.
        if until.is_none() && (loan_token.is_some() || !endless) {
            return Err(Error::damaged("no end date"));
        }
        if endless && loan_token.is_none() {
            until = None;
        }
        let loans = loan_token
            .iter()
            .flat_map(|t| t.descendants().filter(|n| n.has_tag_name((ADEPT, "loan"))))
            .filter_map(|n| n.text().map(|t| t.trim().to_owned()))
            .collect();
        let operator = find(doc.root(), "operatorURL").and_then(|n| n.text());

        let key: String =
            text("encryptedKey").ok_or_else(|| Error::damaged("no key"))?.split_whitespace().collect();
        Ok(Rights {
            user: text("user").ok_or_else(|| Error::damaged("no user"))?.to_owned(),
            until,
            loans,
            operator: operator.map(|o| o.trim().to_owned()),
            encrypted_key: BASE64.decode(key).map_err(Error::damaged)?,
        })
    }

    pub fn ended(&self, now: i64) -> bool {
        self.until.is_some_and(|until| now >= until)
    }

    pub fn book_key(&self, identity: &Identity) -> Result<BookKey> {
        if self.user != identity.user {
            return Err(Error::WrongDevice);
        }
        let key = identity
            .licence_key()?
            .decrypt(Pkcs1v15Encrypt, &self.encrypted_key)
            .map_err(|_| Error::WrongDevice)?;
        key.try_into().map_err(|_| Error::damaged("wrong key length"))
    }
}

pub(crate) fn find<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    node.descendants().find(|n| n.has_tag_name((ADEPT, name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rights(permissions: &str, extra: &str) -> Result<Rights> {
        Rights::parse(&format!(
            r#"<rights xmlns="{ADEPT}"><licenseToken><user>urn:uuid:1</user>
            <permissions>{permissions}</permissions><encryptedKey>AAAA</encryptedKey></licenseToken>{extra}</rights>"#
        ))
    }

    #[test]
    fn a_renewed_loan_lasts_until_the_later_date() {
        let r = rights(
            "<display><loan>1</loan><until>2026-12-20T01:00:00+01:00</until></display>\
             <display><loan>2</loan><until>2026-12-30T00:00:00Z</until></display>\
             <print><until>2027-12-30T00:00:00Z</until></print>",
            "<loanToken><loan>1</loan><loan>2</loan></loanToken>",
        )
        .unwrap();
        assert_eq!(r.until, Some(1_798_588_800));
        assert!(!r.ended(1_798_588_799));
        assert!(r.ended(1_798_588_800));
        assert_eq!(r.loans, ["1", "2"]);
    }

    #[test]
    fn a_loan_must_have_a_readable_end_date() {
        let token = "<loanToken><loan>urn:uuid:9</loan></loanToken>";
        assert!(matches!(rights("<display/>", token), Err(Error::Damaged(_))));
        let unreadable = "<display><until>whenever</until></display>";
        assert!(matches!(rights(unreadable, ""), Err(Error::Damaged(_))));
        assert!(matches!(rights("<print/>", ""), Err(Error::Damaged(_))));
    }

    #[test]
    fn a_book_to_keep_never_ends() {
        assert!(!rights("<display/>", "").unwrap().ended(i64::MAX));
    }
}
