//! Exchanges an `.acsm` file for the book, and gives it back.

use super::{
    SERVICE,
    message::{KIND, Message, send},
    register::target,
};
use crate::{
    Error, Result,
    epub::{Epub, RIGHTS},
    identity::Identity,
    net::Net,
    rights::{ADEPT, Rights, find},
    unlock,
};
use roxmltree::{Document, Node};
use std::{
    fs,
    io::{Read, Seek, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const MAX_BOOK: u64 = 500 << 20;

/// Fetches the book that an `.acsm` file stands for, and saves it, still locked, as `loan`.
pub fn fetch(home: &Path, net: &Net, acsm: &str, loan: &Path) -> Result<()> {
    let identity = Identity::load(home)?;
    let acsm = Acsm::parse(acsm)?;
    authorise(net, &identity, &acsm.operator)?;
    let request = fulfil(&identity, &acsm).sign(&identity.signing_key()?)?;
    let answer = send(net, &format!("{}/Fulfill", acsm.operator), &request)?;
    let book = Fulfilled::parse(&answer, &acsm.operator)?;

    // Built beside where it's going, so it appears there complete or not at all.
    let folder = loan.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut file = tempfile::Builder::new().prefix(".loan-").tempfile_in(folder)?;
    net.download(&book.source, MAX_BOOK, &mut file)?;
    add_rights(file.as_file_mut(), &book.rights)?;

    // Better to find out now than when someone sits down to read it.
    Rights::parse(&Epub::open(file.as_file())?.rights()?)?.book_key(&identity)?;
    file.as_file().sync_all()?;
    file.persist(loan).map_err(|e| e.error)?;

    // Only tells the library that it arrived, so the book is fine without.
    let _ = notify(net, &identity, &answer);
    Ok(())
}

/// Passes on what Adobe's server has to say to the library, which may otherwise never hear of it.
fn notify(net: &Net, identity: &Identity, answer: &str) -> Result<()> {
    let mut result = Ok(());
    for (url, body) in notices(answer)? {
        let message = Message::new("notification")
            .text("user", &identity.user)
            .text("device", &identity.device)
            .raw(&body)
            .fresh()
            .sign(&identity.signing_key()?)?;
        result = result.and(net.tell(&url, KIND, &message));
    }
    result
}

/// Where each notice goes, and its contents, which are signed and so copied as they are.
fn notices(answer: &str) -> Result<Vec<(String, String)>> {
    let doc = Document::parse(answer).map_err(|_| Error::Service("not XML".into()))?;
    doc.descendants()
        .filter(|n| n.has_tag_name((ADEPT, "notify")))
        .map(|notice| {
            let body = find(notice, "body").map_or("", |b| &answer[b.range()]);
            // It used the answer's default namespace, which it is being taken out of.
            let body = body.replacen("<body", &format!("<body xmlns=\"{ADEPT}\""), 1);
            Ok((text(notice, "notifyURL")?, body))
        })
        .collect()
}

/// Returns a loan early, through Adobe, and removes it.
pub fn give_back(home: &Path, net: &Net, loan: &Path) -> Result<()> {
    let (_, rights) = unlock::open(loan)?;
    let operator = rights.operator.ok_or_else(|| Error::damaged("no operator"))?;
    let identity = Identity::load(home)?;
    let mut result = Err(Error::damaged("not a loan"));
    for id in &rights.loans {
        let request = signed(&identity, Message::new("loanReturn").text("loan", id))?;
        // The library still counts the book as borrowed until it has been told.
        result =
            send(net, &format!("{operator}/LoanReturn"), &request).and_then(|a| notify(net, &identity, &a));
    }
    result?;
    Ok(fs::remove_file(loan)?)
}

/// Adds who it's from and a limited life to a message, and signs it.
fn signed(identity: &Identity, message: Message) -> Result<String> {
    message
        .text("user", &identity.user)
        .text("device", &identity.device)
        .fresh()
        .sign(&identity.signing_key()?)
}

/// Introduces this Kindle to the library's server, and that server to Adobe.
fn authorise(net: &Net, identity: &Identity, operator: &str) -> Result<()> {
    let credentials = Message::new("credentials")
        .text("user", &identity.user)
        .text("certificate", &identity.signing_certificate)
        .text("licenseCertificate", &identity.licence_certificate)
        .text("authenticationCertificate", &identity.service_certificate)
        .finish();
    send(net, &format!("{operator}/Auth"), &credentials)?;
    let request = Message::new("licenseServiceRequest")
        .attribute("identity", "user")
        .text("operatorURL", operator)
        .fresh()
        .text("user", &identity.user)
        .sign(&identity.signing_key()?)?;
    send(net, &format!("{SERVICE}/InitLicenseService"), &request)?;
    Ok(())
}

fn fulfil(identity: &Identity, acsm: &Acsm) -> Message {
    Message::new("fulfill")
        .text("user", &identity.user)
        .text("device", &identity.device)
        .text("deviceType", "standalone")
        .raw(acsm.token)
        .group("targetDevice", |m| {
            target(m, identity)
                .group("activationToken", |m| m.text("user", &identity.user).text("device", &identity.device))
        })
}

struct Acsm<'a> {
    token: &'a str,
    operator: String,
}

impl<'a> Acsm<'a> {
    fn parse(xml: &'a str) -> Result<Self> {
        let doc = Document::parse(xml).map_err(Error::damaged)?;
        let root = doc.root_element();
        if !root.has_tag_name((ADEPT, "fulfillmentToken")) {
            return Err(Error::damaged("not an .acsm file"));
        }
        // Before anything is sent, because fetching can use the loan up.
        if root.descendants().any(|n| n.tag_name().name() == "format" && n.text() == Some("application/pdf"))
        {
            return Err(Error::Pdf);
        }
        Ok(Acsm {
            token: &xml[root.range()],
            operator: text(root, "operatorURL")?.trim_end_matches('/').to_owned(),
        })
    }
}

struct Fulfilled {
    source: String,
    rights: String,
}

impl Fulfilled {
    fn parse(xml: &str, operator: &str) -> Result<Self> {
        let doc = Document::parse(xml).map_err(|_| Error::Service("not XML".into()))?;
        let raw = |name| find(doc.root(), name).map_or("", |n| &xml[n.range()]);
        let item = find(doc.root(), "resourceItemInfo").ok_or_else(|| Error::Service("no book".into()))?;
        Ok(Fulfilled {
            source: text(item, "src")?,
            // The pieces are copied as they came, so both ways of writing the namespace are there.
            rights: format!(
                "<?xml version=\"1.0\"?>\n<rights xmlns=\"{ADEPT}\" xmlns:adept=\"{ADEPT}\">{}{}<operatorURL>{}</operatorURL></rights>\n",
                raw("licenseToken"),
                raw("loanToken"),
                operator.replace('&', "&amp;"),
            ),
        })
    }
}

fn text(node: Node, name: &'static str) -> Result<String> {
    let text = find(node, name).and_then(|n| n.text()).map(|t| t.trim().to_owned());
    text.ok_or_else(|| Error::damaged(format!("no {name}")))
}

fn add_rights(file: &mut (impl Read + Write + Seek), rights: &str) -> Result<()> {
    file.rewind()?;
    let mut start = [0; 5];
    file.read_exact(&mut start).map_err(|_| Error::damaged("cut short"))?;
    if &start == b"%PDF-" {
        return Err(Error::Pdf);
    }
    file.rewind()?;
    let mut zip = ZipWriter::new_append(file)?;
    zip.start_file(RIGHTS, SimpleFileOptions::default())?;
    zip.write_all(rights.as_bytes())?;
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"<envelope xmlns="http://ns.adobe.com/adept"><notify><notifyURL>http://n/1</notifyURL>
      <body><fulfilled>true</fulfilled></body></notify><notify><notifyURL>http://n/2</notifyURL></notify>
      <fulfillmentResult><resourceItemInfo><src>http://b/book?a=1&amp;b=2</src>
        <licenseToken><user>urn:uuid:1</user><permissions><display><until>2027-01-01T00:00:00Z</until></display></permissions>
        <encryptedKey>AAAA</encryptedKey></licenseToken></resourceItemInfo>
      <loanToken><loan>urn:uuid:9</loan></loanToken></fulfillmentResult></envelope>"#;

    #[test]
    fn a_loans_details_are_kept_with_it() {
        let f = Fulfilled::parse(ANSWER, "http://o/x").unwrap();
        assert_eq!(f.source, "http://b/book?a=1&b=2");
        let rights = Rights::parse(&f.rights).unwrap();
        assert_eq!(rights.loans, ["urn:uuid:9"]);
        assert_eq!(rights.operator.as_deref(), Some("http://o/x"));
        assert_eq!(rights.until, Some(1_798_761_600));
    }

    #[test]
    fn notices_keep_their_contents() {
        let notices = notices(ANSWER).unwrap();
        let body = format!("<body xmlns=\"{ADEPT}\"><fulfilled>true</fulfilled></body>");
        assert_eq!(notices, [("http://n/1".into(), body), ("http://n/2".into(), String::new())]);
    }

    #[test]
    fn a_pdf_is_refused_before_it_is_used_up() {
        let acsm = |format| {
            format!(
                r#"<fulfillmentToken xmlns="{ADEPT}"><operatorURL>http://o/x/</operatorURL>
                <dc:format xmlns:dc="http://purl.org/dc/elements/1.1/">{format}</dc:format></fulfillmentToken>"#
            )
        };
        assert!(matches!(Acsm::parse(&acsm("application/pdf")), Err(Error::Pdf)));
        assert_eq!(Acsm::parse(&acsm("application/epub+zip")).unwrap().operator, "http://o/x");
    }
}
