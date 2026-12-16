//! Registers this Kindle with Adobe, once.

use super::{
    SERVICE, SOFTWARE, SYSTEM, VERSION,
    message::{Message, checked, send},
};
use crate::{Error, Result, identity::Identity, net::Net, rights::find};
use aes::Aes128;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use p12_keystore::Pkcs12Archive;
use roxmltree::Document;
use rsa::{
    Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey,
    pkcs8::{DecodePublicKey, EncodePrivateKey, EncodePublicKey},
    rand_core::{OsRng, RngCore},
};
use sha1::{Digest, Sha1};
use std::path::Path;
use x509_cert::{
    Certificate,
    der::{Decode, Encode},
};

type DeviceKey = [u8; 16];

/// Does nothing if it has been done before: Adobe limits how often it can be.
pub fn register(home: &Path, net: &Net) -> Result<()> {
    match Identity::load(home) {
        Err(Error::NotSetUp) => new_identity(net)?.save(home),
        other => other.map(drop),
    }
}

fn new_identity(net: &Net) -> Result<Identity> {
    let service = checked(net.get(&format!("{SERVICE}/AuthenticationServiceInfo"))?)?;
    let service_certificate = value(&service, "certificate")?;

    let device_key: DeviceKey = random();
    let licence_key = new_key()?;
    let request = sign_in(&device_key, &licence_key, &service_certificate)?;
    let answer = send(net, &format!("{SERVICE}/SignInDirect"), &request)?;

    let user = value(&answer, "user")?;
    let licence_key = decrypt(&device_key, &decode(&value(&answer, "encryptedPrivateLicenseKey")?)?)?;
    let (signing_key, signing_certificate) = open_store(&device_key, &decode(&value(&answer, "pkcs12")?)?)?;

    let serial: [u8; 20] = random();
    let fingerprint = BASE64.encode(Sha1::new().chain_update(serial).chain_update(device_key).finalize());
    let mut identity = Identity {
        user,
        device: String::new(),
        fingerprint,
        licence_key: BASE64.encode(licence_key),
        licence_certificate: value(&answer, "licenseCertificate")?,
        signing_key: BASE64.encode(signing_key),
        signing_certificate: BASE64.encode(signing_certificate),
        service_certificate,
    };
    identity.licence_key()?;

    let request = activate(&identity).sign(&identity.signing_key()?)?;
    let answer = send(net, &format!("{SERVICE}/Activate"), &request)?;
    identity.device = value(&answer, "device")?;
    Ok(identity)
}

/// Signs in as nobody: "anonymous", with an empty name and password.
fn sign_in(device_key: &DeviceKey, licence_key: &RsaPrivateKey, service: &str) -> Result<String> {
    let login = [device_key.as_slice(), &[0, 0]].concat();
    let login =
        public_key(&decode(service)?)?.encrypt(&mut OsRng, Pkcs1v15Encrypt, &login).map_err(unexpected)?;
    let auth_key = new_key()?;
    let public = |key: &RsaPrivateKey| -> Result<String> {
        let der = key.to_public_key().to_public_key_der().map_err(unexpected)?;
        Ok(BASE64.encode(der.as_bytes()))
    };
    let private = |key: &RsaPrivateKey| -> Result<String> {
        let der = key.to_pkcs8_der().map_err(unexpected)?;
        Ok(BASE64.encode(encrypt(device_key, der.as_bytes())?))
    };
    Ok(Message::new("signIn")
        .attribute("method", "anonymous")
        .text("signInData", &BASE64.encode(login))
        .text("publicAuthKey", &public(&auth_key)?)
        .text("encryptedPrivateAuthKey", &private(&auth_key)?)
        .text("publicLicenseKey", &public(licence_key)?)
        .text("encryptedPrivateLicenseKey", &private(licence_key)?)
        .finish())
}

fn activate(identity: &Identity) -> Message {
    Message::new("activate")
        .attribute("requestType", "initial")
        .text("fingerprint", &identity.fingerprint)
        .text("deviceType", "standalone")
        .text("clientOS", SYSTEM)
        .text("clientLocale", "en")
        .text("clientVersion", VERSION)
        .group("targetDevice", |m| target(m, identity))
        .fresh()
        .text("user", &identity.user)
}

pub fn target(message: Message, identity: &Identity) -> Message {
    message
        .text("softwareVersion", SOFTWARE)
        .text("clientOS", SYSTEM)
        .text("clientLocale", "en")
        .text("clientVersion", VERSION)
        .text("deviceType", "standalone")
        .text("productName", "Liberations")
        .text("fingerprint", &identity.fingerprint)
}

fn value(xml: &str, name: &'static str) -> Result<String> {
    let doc = Document::parse(xml).map_err(unexpected)?;
    let text = find(doc.root(), name).and_then(|n| n.text()).map(str::trim);
    text.map(str::to_owned)
        .ok_or_else(|| Error::Service(format!("no {name} in {}", doc.root_element().tag_name().name())))
}

fn unexpected(e: impl ToString) -> Error {
    Error::Service(e.to_string())
}

/// Adobe breaks its base64 into lines.
fn decode(base64: &str) -> Result<Vec<u8>> {
    BASE64.decode(base64.split_whitespace().collect::<String>()).map_err(unexpected)
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

/// 1024 bits is short these days, but it's the length that Adobe's servers take.
fn new_key() -> Result<RsaPrivateKey> {
    RsaPrivateKey::new(&mut OsRng, 1024).map_err(unexpected)
}

fn public_key(certificate: &[u8]) -> Result<RsaPublicKey> {
    let certificate = Certificate::from_der(certificate).map_err(unexpected)?;
    let key = certificate.tbs_certificate().subject_public_key_info().to_der().map_err(unexpected)?;
    RsaPublicKey::from_public_key_der(&key).map_err(unexpected)
}

fn encrypt(key: &DeviceKey, plain: &[u8]) -> Result<Vec<u8>> {
    let iv: [u8; 16] = random();
    let mut bytes = [plain, &[0; 16]].concat();
    let body = cbc::Encryptor::<Aes128>::new(key.into(), &iv.into())
        .encrypt_padded::<Pkcs7>(&mut bytes, plain.len())
        .map_err(unexpected)?;
    Ok([iv.as_slice(), body].concat())
}

fn decrypt(key: &DeviceKey, bytes: &[u8]) -> Result<Vec<u8>> {
    let (iv, body) = bytes.split_at_checked(16).ok_or_else(|| unexpected("short key"))?;
    let mut body = body.to_vec();
    let plain = cbc::Decryptor::<Aes128>::new_from_slices(key, iv)
        .map_err(unexpected)?
        .decrypt_padded::<Pkcs7>(&mut body)
        .map_err(|_| unexpected("unreadable key"))?;
    Ok(plain.to_vec())
}

/// Takes the signing key and its certificate out of the PKCS#12 store that Adobe sends.
fn open_store(device_key: &DeviceKey, store: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let store = Pkcs12Archive::from_pkcs12(store, &BASE64.encode(device_key)).map_err(unexpected)?;
    let (key, certificate) =
        store.keys.first().zip(store.certs.first()).ok_or_else(|| unexpected("empty key store"))?;
    Ok((key.key.as_der().to_vec(), certificate.cert.as_der().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rights::ADEPT;

    #[test]
    fn keys_survive_the_trip() {
        let key = random();
        for length in [0, 15, 16, 600] {
            let plain = vec![9; length];
            assert_eq!(decrypt(&key, &encrypt(&key, &plain).unwrap()).unwrap(), plain);
        }
        assert!(decrypt(&key, b"short").is_err());
    }

    #[test]
    fn values_are_found_by_name() {
        let xml = format!("<a xmlns='{ADEPT}'><b><user> u </user></b></a>");
        assert_eq!(value(&xml, "user").unwrap(), "u");
        assert!(value(&xml, "device").is_err());
    }
}
