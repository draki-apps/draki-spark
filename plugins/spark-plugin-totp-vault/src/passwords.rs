//! Password, passphrase, and OpenSSH Ed25519 generation.

use crown::core::{Update, Zeroizing};
use crown::ed25519::Ed25519PrivateKey;
use crown::hash::{Hash as DigestHash, Sha256};
use crown::rng::OsRng;

const STRONG: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()-_=+[]{}:,.?";
const URL_SAFE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const WORDS: &[&str] = &[
    "amber", "birch", "cinder", "delta", "ember", "flint", "grove", "harbor", "ivory", "juniper",
    "kepler", "lumen", "maple", "north", "orbit", "pebble", "quartz", "river", "spruce", "timber",
];

pub struct PasswordOptions {
    pub strong: String,
    pub url_safe: String,
    pub passphrase: String,
}

pub fn generate_passwords(length: usize) -> Result<PasswordOptions, String> {
    let mut rng = OsRng;
    Ok(PasswordOptions {
        strong: random_string(&mut rng, STRONG, length)?,
        url_safe: random_string(&mut rng, URL_SAFE, length)?,
        passphrase: passphrase(&mut rng)?,
    })
}

fn random_string(rng: &mut OsRng, alphabet: &[u8], length: usize) -> Result<String, String> {
    let mut chars = Vec::with_capacity(length);
    for _ in 0..length {
        chars.push(alphabet[random_index(rng, alphabet.len())?]);
    }
    String::from_utf8(chars).map_err(|err| err.to_string())
}

fn passphrase(rng: &mut OsRng) -> Result<String, String> {
    let mut words = Vec::new();
    for _ in 0..4 {
        words.push(WORDS[random_index(rng, WORDS.len())?]);
    }
    let number = random_index(rng, 100)?;
    Ok(format!("{}-{number:02}", words.join("-")))
}

fn random_index(rng: &mut OsRng, length: usize) -> Result<usize, String> {
    let mut bytes = [0u8; 8];
    rng.try_fill_bytes(&mut bytes)
        .map_err(|err| err.to_string())?;
    Ok((u64::from_le_bytes(bytes) as usize) % length.max(1))
}

pub struct SshKey {
    #[allow(dead_code)]
    pub public_line: String,
    #[allow(dead_code)]
    pub fingerprint: String,
    #[allow(dead_code)]
    pub private_pem: String,
}

pub fn generate_ed25519(comment: &str) -> Result<SshKey, String> {
    let mut rng = OsRng;
    let private_key = Ed25519PrivateKey::generate(&mut rng).map_err(|err| err.to_string())?;
    let seed = Zeroizing::new(*private_key.to_bytes());
    let public = *private_key.public_key().as_bytes();
    let blob = ed25519_blob(&public)?;
    Ok(SshKey {
        public_line: format!("ssh-ed25519 {} {comment}", b64(&blob)),
        fingerprint: fingerprint(&blob)?,
        private_pem: private_pem(&seed, &public, comment)?,
    })
}

fn ed25519_blob(public_key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let mut blob = ssh_bytes(b"ssh-ed25519")?;
    blob.extend(ssh_bytes(public_key)?);
    Ok(blob)
}

fn fingerprint(blob: &[u8]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    hasher.update(blob);
    Ok(format!("SHA256:{}", b64_unpadded(&hasher.finalize())))
}

fn private_pem(seed: &[u8; 32], public_key: &[u8; 32], comment: &str) -> Result<String, String> {
    let mut check = [0u8; 4];
    OsRng
        .try_fill_bytes(&mut check)
        .map_err(|err| err.to_string())?;
    let mut secret = Vec::new();
    secret.extend_from_slice(&check);
    secret.extend_from_slice(&check);
    secret.extend(ssh_bytes(b"ssh-ed25519")?);
    secret.extend(ssh_bytes(public_key)?);
    let mut private = seed.to_vec();
    private.extend_from_slice(public_key);
    secret.extend(ssh_bytes(&private)?);
    secret.extend(ssh_bytes(comment.as_bytes())?);
    let pad = (8 - (secret.len() % 8)) % 8;
    for byte in 1..=pad {
        secret.push(byte as u8);
    }
    let mut outer = b"openssh-key-v1\0".to_vec();
    outer.extend(ssh_bytes(b"none")?);
    outer.extend(ssh_bytes(b"none")?);
    outer.extend(ssh_bytes(b"")?);
    outer.extend_from_slice(&1u32.to_be_bytes());
    outer.extend(ssh_bytes(&ed25519_blob(public_key)?)?);
    outer.extend(ssh_bytes(&secret)?);
    Ok(wrap_pem(&outer))
}

fn ssh_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(data);
    Ok(out)
}

fn wrap_pem(body: &[u8]) -> String {
    let encoded = b64(body);
    let begin = format!("-----BEGIN {}-----\n", "OPENSSH PRIVATE KEY");
    let end_line = format!("-----END {}-----\n", "OPENSSH PRIVATE KEY");
    let mut out = begin;
    for chunk in encoded.as_bytes().chunks(70) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str(&end_line);
    out
}

fn b64(data: &[u8]) -> String {
    super::crypto::b64(data)
}

fn b64_unpadded(data: &[u8]) -> String {
    b64(data).trim_end_matches('=').to_owned()
}
