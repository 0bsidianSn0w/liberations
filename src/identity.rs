//! This Kindle's own key, which its loans are locked to.

use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use rsa::{RsaPrivateKey, pkcs8::DecodePrivateKey};
use serde::{Deserialize, Serialize};
use std::{fs, io, io::Write, path::Path};

const FILE: &str = "identity.json";

#[derive(Serialize, Deserialize)]
pub struct Identity {
    /// The Adobe user the loans are made out to, as `urn:uuid:…`.
    pub user: String,
    /// The private key that opens them, as base64 of PKCS#8.
    pub licence_key: String,
}

impl Identity {
    pub fn load(home: &Path) -> Result<Self> {
        match fs::read(home.join(FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| Error::NotSetUp),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(Error::NotSetUp),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::from)?;
        Ok(write_private(&home.join(FILE), &bytes)?)
    }

    pub fn key(&self) -> Result<RsaPrivateKey> {
        let der = BASE64
            .decode(&self.licence_key)
            .map_err(|_| Error::NotSetUp)?;
        RsaPrivateKey::from_pkcs8_der(&der).map_err(|_| Error::NotSetUp)
    }
}

/// Replaces a file in one step, readable only by its owner.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    // A temporary file starts out as 0600, and keeps that when it is renamed.
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
