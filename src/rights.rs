//! Reads `META-INF/rights.xml`: who a loan is for, when it ends, and its locked key.

use crate::{Error, Result, identity::Identity};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use roxmltree::{Document, Node};
use rsa::Pkcs1v15Encrypt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const ADEPT: &str = "http://ns.adobe.com/adept";

pub type BookKey = [u8; 16];

#[derive(Debug)]
pub struct Rights {
    pub user: String,
    /// Seconds since 1970.
    pub until: i64,
    encrypted_key: Vec<u8>,
}

impl Rights {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = Document::parse(xml).map_err(Error::damaged)?;
        let token = find(doc.root(), "licenseToken").ok_or_else(|| Error::damaged("no licence"))?;
        let text = |name| find(token, name).and_then(|n| n.text()).map(str::trim);

        // There can be one end date for each thing allowed, so the first to come counts.
        // Without any, it isn't a loan, or not one that can be honoured.
        let until = token
            .descendants()
            .filter(|n| n.has_tag_name((ADEPT, "until")))
            .map(|n| {
                OffsetDateTime::parse(n.text().unwrap_or("").trim(), &Rfc3339)
                    .map(OffsetDateTime::unix_timestamp)
                    .map_err(|_| Error::damaged("unreadable end date"))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .min()
            .ok_or_else(|| Error::damaged("no end date"))?;

        let key: String = text("encryptedKey")
            .ok_or_else(|| Error::damaged("no key"))?
            .split_whitespace()
            .collect();
        Ok(Rights {
            user: text("user")
                .ok_or_else(|| Error::damaged("no user"))?
                .to_owned(),
            until,
            encrypted_key: BASE64.decode(key).map_err(Error::damaged)?,
        })
    }

    pub fn ended(&self, now: i64) -> bool {
        now >= self.until
    }

    pub fn book_key(&self, identity: &Identity) -> Result<BookKey> {
        if self.user != identity.user {
            return Err(Error::WrongDevice);
        }
        let key = identity
            .key()?
            .decrypt(Pkcs1v15Encrypt, &self.encrypted_key)
            .map_err(|_| Error::WrongDevice)?;
        key.try_into()
            .map_err(|_| Error::damaged("wrong key length"))
    }
}

fn find<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    node.descendants().find(|n| n.has_tag_name((ADEPT, name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rights(permissions: &str) -> Result<Rights> {
        Rights::parse(&format!(
            r#"<rights xmlns="{ADEPT}"><licenseToken><user>urn:uuid:1</user>
            <permissions>{permissions}</permissions><encryptedKey>AAAA</encryptedKey></licenseToken></rights>"#
        ))
    }

    #[test]
    fn the_earliest_end_date_counts() {
        let r = rights(
            "<display><until>2026-12-30T00:00:00Z</until></display>\
             <excerpt><until>2026-12-20T01:00:00+01:00</until></excerpt>",
        )
        .unwrap();
        assert_eq!(r.until, 1_797_724_800);
        assert!(!r.ended(r.until - 1));
        assert!(r.ended(r.until));
    }

    #[test]
    fn a_missing_or_unreadable_end_date_is_refused() {
        assert!(matches!(rights("<display/>"), Err(Error::Damaged(_))));
        assert!(matches!(
            rights("<display><until>whenever</until></display>"),
            Err(Error::Damaged(_))
        ));
    }
}
