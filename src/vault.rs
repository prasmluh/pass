//! Vault terenkripsi: Argon2id (KDF) + XChaCha20-Poly1305 (AEAD).
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{rand_core::RngCore, Aead, AeadCore, KeyInit, OsRng, Payload},
    Key, XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAGIC: &[u8; 5] = b"SVLT1";
const HDR: usize = 33; // magic(5) + m(4) + t(4) + p(4) + salt(16)
const NONCE: usize = 24;

#[derive(Serialize, Deserialize, Clone, Default, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub title: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Data {
    pub entries: Vec<Entry>,
}

pub struct Vault {
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
    hdr: [u8; HDR], // dipakai sebagai AAD: header ikut diautentikasi
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

fn derive(master: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(m, t, p, Some(32)).map_err(|e| e.to_string())?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(master.as_bytes(), salt, &mut *key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

pub fn create(path: &Path, master: &str) -> Result<(Vault, Data), String> {
    let (m, t, p) = (65536u32, 3u32, 1u32); // 64 MiB, 3 iterasi
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let mut hdr = [0u8; HDR];
    hdr[..5].copy_from_slice(MAGIC);
    hdr[5..9].copy_from_slice(&m.to_le_bytes());
    hdr[9..13].copy_from_slice(&t.to_le_bytes());
    hdr[13..17].copy_from_slice(&p.to_le_bytes());
    hdr[17..].copy_from_slice(&salt);
    let key = derive(master, &salt, m, t, p)?;
    let v = Vault { path: path.to_path_buf(), key, hdr };
    let d = Data::default();
    v.save(&d)?;
    Ok((v, d))
}

pub fn open(path: &Path, master: &str) -> Result<(Vault, Data), String> {
    let raw = fs::read(path).map_err(|e| e.to_string())?;
    if raw.len() < HDR + NONCE + 16 || &raw[..5] != MAGIC {
        return Err("File vault rusak".into());
    }
    let rd = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    let (m, t, p) = (rd(5), rd(9), rd(13));
    if m > 1 << 20 || t > 10 || p > 8 {
        return Err("Parameter KDF tidak wajar".into());
    }
    let key = derive(master, &raw[17..HDR], m, t, p)?;
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&key[..]));
    let pt = cipher
        .decrypt(
            XNonce::from_slice(&raw[HDR..HDR + NONCE]),
            Payload { msg: &raw[HDR + NONCE..], aad: &raw[..HDR] },
        )
        .map_err(|_| "Password salah atau file rusak".to_string())?;
    let pt = Zeroizing::new(pt);
    let data: Data = serde_json::from_slice(&pt).map_err(|e| e.to_string())?;
    let mut hdr = [0u8; HDR];
    hdr.copy_from_slice(&raw[..HDR]);
    Ok((Vault { path: path.to_path_buf(), key, hdr }, data))
}

impl Vault {
    /// Setiap simpan memakai nonce acak baru; tulis atomik (tmp + rename).
    pub fn save(&self, data: &Data) -> Result<(), String> {
        let cipher = XChaCha20Poly1305::new(Key::from_slice(&self.key[..]));
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let pt = Zeroizing::new(serde_json::to_vec(data).map_err(|e| e.to_string())?);
        let ct = cipher
            .encrypt(&nonce, Payload { msg: &pt, aad: &self.hdr })
            .map_err(|_| "Enkripsi gagal".to_string())?;
        let mut out = Vec::with_capacity(HDR + NONCE + ct.len());
        out.extend_from_slice(&self.hdr);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, &out).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

/// Generator password acak dengan rejection sampling (tanpa modulo bias).
pub fn generate(len: usize) -> String {
    const CS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#$%^&*-_=+?";
    let lim = (256 / CS.len()) * CS.len();
    let mut out = String::with_capacity(len);
    let mut b = [0u8; 1];
    while out.len() < len {
        OsRng.fill_bytes(&mut b);
        if (b[0] as usize) < lim {
            out.push(CS[b[0] as usize % CS.len()] as char);
        }
    }
    out
}
