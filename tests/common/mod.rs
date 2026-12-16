//! Makes loans to test with: a short made-up book, locked the way a library's server does it.

use aes::Aes128;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use cbc::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use flate2::{Compression, write::DeflateEncoder};
use liberations::identity::Identity;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, pkcs8::EncodePrivateKey, rand_core::OsRng};
use std::{fs::File, io::Write, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub const SECRET: &str = "The lighthouse keeper counted the herring twice";
const KEY: [u8; 16] = *b"sixteen byte key";

pub fn identity() -> Identity {
    let key = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
    Identity {
        user: "urn:uuid:00000000-0000-0000-0000-000000000001".into(),
        licence_key: BASE64.encode(key.to_pkcs8_der().unwrap().as_bytes()),
    }
}

fn encrypt(plain: &[u8], deflate: bool) -> Vec<u8> {
    let mut body = if deflate {
        let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
        e.write_all(plain).unwrap();
        e.finish().unwrap()
    } else {
        plain.to_vec()
    };
    let iv = [7; 16];
    let length = body.len();
    body.resize(length + 16, 0);
    let body = cbc::Encryptor::<Aes128>::new(&KEY.into(), &iv.into())
        .encrypt_padded::<Pkcs7>(&mut body, length)
        .unwrap();
    [iv.as_slice(), body].concat()
}

/// Long and varied enough that a whole book is too big for the reading engine not to cache it.
pub fn chapter(n: usize) -> String {
    const WORDS: [&str; 16] = [
        "tide", "gull", "harbour", "rope", "lantern", "salt", "morning", "boat", "window", "stone",
        "weather", "bell", "kettle", "net", "pier", "letter",
    ];
    let mut state = n as u32;
    let mut word = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        WORDS[(state >> 16) as usize % WORDS.len()]
    };
    let filler: String = (0..400)
        .map(|_| {
            format!(
                "<p>{}.</p>",
                (0..60).map(|_| word()).collect::<Vec<_>>().join(" ")
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapter {n}</title></head>
<body><h1>Chapter {n}</h1><p>{SECRET}.</p>{filler}</body></html>"#
    )
}

pub const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 800"><rect width="600" height="800" fill="#ccc"/><circle cx="300" cy="300" r="140" fill="#333"/></svg>"##;

pub fn loan(path: &Path, identity: &Identity, until: i64) {
    let until = OffsetDateTime::from_unix_timestamp(until)
        .unwrap()
        .format(&Rfc3339)
        .unwrap();
    let locked_key = identity
        .key()
        .unwrap()
        .to_public_key()
        .encrypt(&mut OsRng, Pkcs1v15Encrypt, &KEY)
        .unwrap();
    let chapters: Vec<_> = (1..=6).map(|n| format!("chapter{n}.xhtml")).collect();

    let mut zip = ZipWriter::new(File::create(path).unwrap());
    let mut add = |name: &str, bytes: &[u8]| {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(name, options).unwrap();
        zip.write_all(bytes).unwrap();
    };
    add("mimetype", b"application/epub+zip");
    add(
        "META-INF/container.xml",
        br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    add(
        "META-INF/rights.xml",
        format!(
            r#"<?xml version="1.0"?><adept:rights xmlns:adept="http://ns.adobe.com/adept"><adept:licenseToken>
<adept:user>{}</adept:user><adept:resource>urn:uuid:2</adept:resource>
<adept:permissions><adept:display><adept:until>{until}</adept:until></adept:display></adept:permissions>
<adept:encryptedKey keyInfo="user">{}</adept:encryptedKey></adept:licenseToken></adept:rights>"#,
            identity.user,
            BASE64.encode(locked_key)
        )
        .as_bytes(),
    );

    let items: String = chapters
        .iter()
        .enumerate()
        .map(|(i, c)| format!(r#"<item id="c{i}" href="{c}" media-type="application/xhtml+xml"/>"#))
        .collect();
    let spine: String = (0..chapters.len())
        .map(|i| format!(r#"<itemref idref="c{i}"/>"#))
        .collect();
    add("OEBPS/book.opf", &encrypt(format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>The Test Loan</dc:title><dc:creator>A. Stand-in</dc:creator><dc:language>en</dc:language><dc:identifier id="id">test-loan</dc:identifier><meta name="cover" content="cover"/></metadata>
<manifest><item id="cover" href="cover.svg" media-type="image/svg+xml"/>{items}</manifest><spine>{spine}</spine></package>"#
    ).as_bytes(), true));
    for (i, c) in chapters.iter().enumerate() {
        add(
            &format!("OEBPS/{c}"),
            &encrypt(chapter(i + 1).as_bytes(), true),
        );
    }
    add("OEBPS/cover.svg", &encrypt(PICTURE.as_bytes(), false));

    let entry = |name: &str, algorithm: &str| {
        format!(
            r#"<enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/><enc:CipherData><enc:CipherReference URI="OEBPS/{name}"/></enc:CipherData></enc:EncryptedData>"#
        )
    };
    let deflated = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
    let mut entries: String = chapters.iter().map(|c| entry(c, deflated)).collect();
    entries += &entry("book.opf", deflated);
    entries += &entry(
        "cover.svg",
        "http://ns.adobe.com/adept/xmlenc#aes128-cbc-uncompressed",
    );
    add("META-INF/encryption.xml", format!(
        r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">{entries}</encryption>"#
    ).as_bytes());
    zip.finish().unwrap();
}
