//! Reads an EPUB whose contents are encrypted with Adobe's ADEPT scheme.

use crate::{Error, Result, rights::BookKey};
use aes::Aes128;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use flate2::read::DeflateDecoder;
use roxmltree::Document;
use std::{
    collections::HashMap,
    io::{Read, Seek, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const XMLENC: &str = "http://www.w3.org/2001/04/xmlenc#";
const AES_DEFLATED: &str = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
const AES_PLAIN: &str = "http://ns.adobe.com/adept/xmlenc#aes128-cbc-uncompressed";
const ENCRYPTION: &str = "META-INF/encryption.xml";
const RIGHTS: &str = "META-INF/rights.xml";

const MAX_XML: u64 = 8 << 20;
/// No one file in a book may unpack to more than this, so a broken one can't use up the memory.
const MAX_FILE: u64 = 64 << 20;

#[derive(Clone, Copy, PartialEq)]
enum Packing {
    Deflated,
    Plain,
}

pub struct Epub<R> {
    zip: ZipArchive<R>,
}

impl<R: Read + Seek> Epub<R> {
    pub fn open(file: R) -> Result<Self> {
        Ok(Epub {
            zip: ZipArchive::new(file)?,
        })
    }

    pub fn rights(&mut self) -> Result<String> {
        self.text(RIGHTS)
    }

    fn text(&mut self, name: &str) -> Result<String> {
        let file = self
            .zip
            .by_name(name)
            .map_err(|_| Error::damaged(format!("no {name}")))?;
        String::from_utf8(read_up_to(file, MAX_XML)?).map_err(Error::damaged)
    }

    /// Writes a readable copy, of no more than `room` bytes.
    pub fn unlock(&mut self, key: &BookKey, room: u64, out: impl Write + Seek) -> Result<()> {
        let locked = locked_files(&self.text(ENCRYPTION)?)?;
        let mut out = ZipWriter::new(out);
        let mut used = 0;
        for i in 0..self.zip.len() {
            let file = self.zip.by_index(i)?;
            let name = file.name()?.into_owned();
            if file.is_dir() || name == ENCRYPTION || name == RIGHTS {
                continue;
            }
            // What is already compressed, such as a picture, isn't worth compressing again.
            let mut method = file.compression();
            let mut bytes = read_up_to(file, MAX_FILE)?;
            if let Some(&packing) = locked.get(&name) {
                bytes = decrypt(bytes, key, packing)?;
                method = match packing {
                    Packing::Deflated => CompressionMethod::Deflated,
                    Packing::Plain => CompressionMethod::Stored,
                };
            }
            used += bytes.len() as u64;
            if used > room {
                return Err(Error::NoRoom);
            }
            let options = SimpleFileOptions::default()
                .compression_method(method)
                .compression_level((method == CompressionMethod::Deflated).then_some(1));
            out.start_file(name, options)?;
            out.write_all(&bytes)?;
        }
        out.finish()?.flush()?;
        Ok(())
    }
}

fn read_up_to(file: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::damaged)?;
    if bytes.len() as u64 > limit {
        return Err(Error::damaged("a file inside is too big"));
    }
    Ok(bytes)
}

fn locked_files(xml: &str) -> Result<HashMap<String, Packing>> {
    let doc = Document::parse(xml).map_err(Error::damaged)?;
    let mut files = HashMap::new();
    for data in doc
        .descendants()
        .filter(|n| n.has_tag_name((XMLENC, "EncryptedData")))
    {
        let attribute = |tag, name| {
            data.descendants()
                .find(|n| n.has_tag_name((XMLENC, tag)))
                .and_then(|n| n.attribute(name))
        };
        let packing = match attribute("EncryptionMethod", "Algorithm") {
            Some(AES_DEFLATED) => Packing::Deflated,
            Some(AES_PLAIN) => Packing::Plain,
            // Scrambled fonts, for example. The book is readable without them.
            _ => continue,
        };
        let uri =
            attribute("CipherReference", "URI").ok_or_else(|| Error::damaged("no file name"))?;
        files.insert(uri.to_owned(), packing);
    }
    Ok(files)
}

fn decrypt(mut bytes: Vec<u8>, key: &BookKey, packing: Packing) -> Result<Vec<u8>> {
    let (iv, body) = bytes
        .split_at_mut_checked(16)
        .ok_or_else(|| Error::damaged("cut short"))?;
    let plain = cbc::Decryptor::<Aes128>::new_from_slices(key, iv)
        .map_err(Error::damaged)?
        .decrypt_padded::<Pkcs7>(body)
        .map_err(|_| Error::damaged("wrong key"))?;
    match packing {
        Packing::Plain => Ok(plain.to_vec()),
        Packing::Deflated => read_up_to(DeflateDecoder::new(plain), MAX_FILE),
    }
}
