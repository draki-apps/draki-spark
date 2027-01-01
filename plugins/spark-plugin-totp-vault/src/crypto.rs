//! Argon2id + AES-GCM envelope. Secrets never appear in `Debug`.

use crown::aead::{Aead, AesGcm};
use crown::core::Zeroizing;
use crown::password::argon2;
use serde::{Deserialize, Serialize};

pub const VAULT_FILE_NAME: &str = "totp_vault.enc.json";
const VAULT_AAD: &[u8] = b"spark-totp-vault-v1";
const SCHEMA_VERSION: u32 = 1;
const ARGON2_MEMORY_KIB: u32 = 19_456;
const ARGON2_TIME: u32 = 2;
const ARGON2_THREADS: u8 = 1;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;

#[derive(Serialize, Deserialize)]
pub struct Envelope {
    pub schema_version: u32,
    pub kdf: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub tag_b64: String,
}

pub fn seal(password: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let salt = random_bytes(SALT_LEN)?;
    let key = derive(password, &salt)?;
    let nonce = random_bytes(NONCE_LEN)?;
    let cipher = AesGcm::new(key.as_slice()).map_err(|err| err.to_string())?;
    let mut body = plaintext.to_vec();
    let tag = cipher
        .seal_in_place_separate_tag(&mut body, &nonce, VAULT_AAD)
        .map_err(|err| err.to_string())?;
    let envelope = Envelope {
        schema_version: SCHEMA_VERSION,
        kdf: "argon2id".into(),
        salt_b64: b64(&salt),
        nonce_b64: b64(&nonce),
        ciphertext_b64: b64(&body),
        tag_b64: b64(&tag),
    };
    serde_json::to_vec_pretty(&envelope).map_err(|err| err.to_string())
}

pub fn open(password: &str, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let envelope: Envelope =
        serde_json::from_slice(bytes).map_err(|_| "Vault file is damaged".to_owned())?;
    if envelope.schema_version != SCHEMA_VERSION || !envelope.kdf.starts_with("argon2id") {
        return Err("Vault file is damaged".into());
    }
    let salt = b64_decode(&envelope.salt_b64)?;
    let key = derive(password, &salt)?;
    open_with_key(key.as_slice(), &envelope)
}

pub fn open_with_key(key: &[u8], envelope: &Envelope) -> Result<Zeroizing<Vec<u8>>, String> {
    let nonce = b64_decode(&envelope.nonce_b64)?;
    let tag = b64_decode(&envelope.tag_b64)?;
    let mut body = b64_decode(&envelope.ciphertext_b64)?;
    let cipher = AesGcm::new(key).map_err(|err| err.to_string())?;
    cipher
        .open_in_place_separate_tag(&mut body, &tag, &nonce, VAULT_AAD)
        .map_err(|_| "Wrong master password".to_owned())?;
    Ok(Zeroizing::new(body))
}

pub fn derive(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>, String> {
    let derived = argon2::id_key(
        password.as_bytes(),
        salt,
        ARGON2_TIME,
        ARGON2_MEMORY_KIB,
        ARGON2_THREADS,
        KEY_LEN as u32,
    )
    .map_err(|err| err.to_string())?;
    if derived.len() != KEY_LEN {
        return Err("unexpected derived key length".into());
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&derived);
    Ok(key)
}

fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0u8; len];
    crown::rng::OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|err| err.to_string())?;
    Ok(bytes)
}

pub fn b64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let mut value = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            value |= u32::from(*byte) << (16 - 8 * index);
        }
        for index in 0..=chunk.len() {
            out.push(ALPHABET[((value >> (18 - 6 * index)) & 63) as usize] as char);
        }
        while !out.len().is_multiple_of(4) {
            out.push('=');
        }
    }
    out
}

pub fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    fn value(byte: u8) -> Result<u8, String> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Vault file is damaged".into()),
        }
    }
    let bytes = input
        .bytes()
        .filter(|byte| *byte != b'=')
        .collect::<Vec<_>>();
    if bytes.len() % 4 == 1 {
        return Err("Vault file is damaged".into());
    }
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut value_acc = 0u32;
        for byte in chunk {
            value_acc = (value_acc << 6) | u32::from(value(*byte)?);
        }
        value_acc <<= 6 * (4 - chunk.len());
        for index in 0..chunk.len().saturating_sub(1) {
            out.push((value_acc >> (16 - 8 * index)) as u8);
        }
    }
    Ok(out)
}
