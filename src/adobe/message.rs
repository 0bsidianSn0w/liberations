//! The XML that Adobe's servers speak, and how it is signed.

use crate::{Error, Result, net::Net, rights::ADEPT};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use roxmltree::{Document, Node, NodeType};
use rsa::{
    Pkcs1v15Sign, RsaPrivateKey,
    rand_core::{OsRng, RngCore},
};
use sha1::{Digest, Sha1};
use time::{Duration, OffsetDateTime, macros::format_description};

pub const KIND: &str = "application/vnd.adobe.adept+xml";

/// A message under construction. `name` is its outermost element.
pub struct Message {
    name: &'static str,
    attributes: String,
    body: String,
}

impl Message {
    pub fn new(name: &'static str) -> Self {
        Message { name, attributes: String::new(), body: String::new() }
    }

    pub fn attribute(mut self, name: &str, value: &str) -> Self {
        self.attributes += &format!(" {name}=\"{}\"", escape(value));
        self
    }

    pub fn text(self, name: &str, value: &str) -> Self {
        let value = escape(value);
        self.raw(&format!("<adept:{name}>{value}</adept:{name}>"))
    }

    pub fn group(self, name: &str, inside: impl FnOnce(Message) -> Message) -> Self {
        let body = inside(Message::new("")).body;
        self.raw(&format!("<adept:{name}>{body}</adept:{name}>"))
    }

    /// Adds XML as it is.
    pub fn raw(mut self, xml: &str) -> Self {
        self.body += xml;
        self
    }

    /// Makes the message good for ten minutes, and only once.
    pub fn fresh(self) -> Self {
        let format = format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z");
        let until = OffsetDateTime::now_utc() + Duration::minutes(10);
        let mut nonce = [0; 12];
        OsRng.fill_bytes(&mut nonce);
        self.text("nonce", &BASE64.encode(nonce))
            .text("expiration", &until.format(format).expect("a date can be written"))
    }

    pub fn finish(&self) -> String {
        let Message { name, attributes, body } = self;
        format!("<adept:{name} xmlns:adept=\"{ADEPT}\"{attributes}>{body}</adept:{name}>")
    }

    pub fn sign(self, key: &RsaPrivateKey) -> Result<String> {
        let digest = digest(&self.finish())?;
        let signature = key.sign(Pkcs1v15Sign::new_unprefixed(), &digest).map_err(|_| Error::NotSetUp)?;
        Ok(self.text("signature", &BASE64.encode(signature)).finish())
    }
}

/// Sends a message and gives back the answer, unless that is an error.
pub fn send(net: &Net, url: &str, message: &str) -> Result<String> {
    checked(net.post(url, KIND, &format!("<?xml version=\"1.0\"?>\n{message}"))?)
}

pub fn checked(answer: String) -> Result<String> {
    let doc = Document::parse(&answer).map_err(|_| Error::Service("not XML".into()))?;
    let root = doc.root_element();
    if !root.has_tag_name((ADEPT, "error")) {
        return Ok(answer);
    }
    // Such as "E_ADEPT_NO_TOKEN https://… more detail". The address may hold the user's id.
    let data = root.attribute("data").unwrap_or("no reason given");
    Err(Error::Service(data.split_whitespace().next().unwrap_or(data).to_owned()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn digest(xml: &str) -> Result<[u8; 20]> {
    let doc = Document::parse(xml).map_err(Error::damaged)?;
    let mut bytes = Vec::new();
    write_node(doc.root_element(), &mut bytes);
    Ok(Sha1::digest(&bytes).into())
}

/// What is signed isn't the XML but this, so that rewriting it with other prefixes or spacing
/// doesn't matter.
fn write_node(node: Node, out: &mut Vec<u8>) {
    const ELEMENT: u8 = 1;
    const CONTENTS: u8 = 2;
    const END: u8 = 3;
    const TEXT: u8 = 4;
    const ATTRIBUTE: u8 = 5;

    fn write_string(text: &[u8], out: &mut Vec<u8>) {
        out.extend((text.len() as u16).to_be_bytes());
        out.extend(text);
    }

    let tag = node.tag_name();
    if tag.namespace() == Some(ADEPT) && matches!(tag.name(), "hmac" | "signature") {
        return;
    }
    out.push(ELEMENT);
    write_string(tag.namespace().unwrap_or("").as_bytes(), out);
    write_string(tag.name().as_bytes(), out);

    let mut attributes: Vec<_> = node.attributes().collect();
    attributes.sort_by_key(|a| (a.namespace().unwrap_or(""), a.name()));
    for a in attributes {
        out.push(ATTRIBUTE);
        write_string(a.namespace().unwrap_or("").as_bytes(), out);
        write_string(a.name().as_bytes(), out);
        write_string(a.value().as_bytes(), out);
    }

    out.push(CONTENTS);
    for child in node.children() {
        match child.node_type() {
            NodeType::Element => write_node(child, out),
            NodeType::Text => {
                for part in child.text().unwrap_or("").trim().as_bytes().chunks(0x7fff) {
                    out.push(TEXT);
                    write_string(part, out);
                }
            }
            _ => {}
        }
    }
    out.push(END);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::RsaPublicKey;

    #[test]
    fn the_digest_ignores_how_the_xml_is_written() {
        let a = format!(r#"<a:m xmlns:a="{ADEPT}" z="1" b="2"><a:user> x &amp; y </a:user></a:m>"#);
        let b = format!("<m b='2' z='1' xmlns='{ADEPT}'>\n  <user>x &amp; y</user>\n  <hmac>no</hmac>\n</m>");
        assert_eq!(digest(&a).unwrap(), digest(&b).unwrap());
        assert_ne!(digest(&a).unwrap(), digest(&a.replace(" x ", " w ")).unwrap());
    }

    #[test]
    fn the_digest_is_of_tagged_strings() {
        let mut out = Vec::new();
        write_node(Document::parse(r#"<m k="v"><n>hi</n></m>"#).unwrap().root_element(), &mut out);
        let expected = b"\x01\0\0\0\x01m\x05\0\0\0\x01k\0\x01v\x02\x01\0\0\0\x01n\x02\x04\0\x02hi\x03\x03";
        assert_eq!(out, expected);
    }

    #[test]
    fn signatures_cover_the_message() {
        let key = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
        let xml = Message::new("m").text("user", "a<b").fresh().sign(&key).unwrap();
        let doc = Document::parse(&xml).unwrap();
        let signature = doc.root_element().last_child().unwrap().text().unwrap();
        RsaPublicKey::from(&key)
            .verify(
                Pkcs1v15Sign::new_unprefixed(),
                &digest(&xml).unwrap(),
                &BASE64.decode(signature).unwrap(),
            )
            .unwrap();
    }

    #[test]
    fn errors_keep_only_their_code() {
        let answer = format!(r#"<error xmlns="{ADEPT}" data="E_ADEPT_X https://host/urn:uuid:me"/>"#);
        assert!(matches!(checked(answer), Err(Error::Service(s)) if s == "E_ADEPT_X"));
        assert!(checked(format!(r#"<success xmlns="{ADEPT}"/>"#)).is_ok());
    }
}
