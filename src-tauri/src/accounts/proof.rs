//! Ties a sign-in to this computer (DPoP, RFC 9449): Google then accepts the long-lived token
//! only with a signature from a key that can't leave the security chip.
use super::{sha256, url_text};

pub(super) trait Signer: Send + Sync {
    /// The public key's two halves.
    fn public(&self) -> ([u8; 32], [u8; 32]);
    fn sign(&self, hash: &[u8; 32]) -> Result<[u8; 64], String>;
}

pub(super) fn make(signer: &dyn Signer, address: &str, id: &str, nonce: Option<&str>) -> Result<String, String> {
    let (x, y) = signer.public();
    let head = serde_json::json!({ "typ": "dpop+jwt", "alg": "ES256",
        "jwk": { "kty": "EC", "crv": "P-256", "x": url_text(&x), "y": url_text(&y) } });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let mut claims = serde_json::json!({ "jti": id, "htm": "POST", "htu": address, "iat": now });
    if let Some(nonce) = nonce {
        claims["nonce"] = nonce.into();
    }
    let text = format!("{}.{}", url_text(head.to_string().as_bytes()), url_text(claims.to_string().as_bytes()));
    let signature = signer.sign(&sha256(text.as_bytes()))?;
    Ok(format!("{text}.{}", url_text(&signature)))
}

/// A key in this computer's security chip (TPM), made the first time and used from then on.
#[cfg(windows)]
pub(super) struct Chip {
    key: usize,
    x: [u8; 32],
    y: [u8; 32],
}

#[cfg(windows)]
impl Chip {
    /// An error means there's no usable chip: a sign-in can still be kept, only not tied to it.
    pub(super) fn open(name: &str) -> Result<Self, String> {
        use windows_sys::Win32::Security::Cryptography::*;
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let check = |what: &str, r: i32| if r == 0 { Ok(()) } else { Err(format!("{what}: {r:#x}")) };
        unsafe {
            let (mut provider, mut key) = (0, 0);
            check("security chip", NCryptOpenStorageProvider(&mut provider, MS_PLATFORM_CRYPTO_PROVIDER, 0))?;
            let mut made = NCryptOpenKey(provider, &mut key, name.as_ptr(), 0, NCRYPT_SILENT_FLAG);
            if made != 0 {
                made = NCryptCreatePersistedKey(provider, &mut key, NCRYPT_ECDSA_P256_ALGORITHM, name.as_ptr(), 0, 0);
                if made == 0 {
                    made = NCryptFinalizeKey(key, NCRYPT_SILENT_FLAG);
                    if made != 0 { NCryptFreeObject(key); }
                }
            }
            NCryptFreeObject(provider);
            check("key", made)?;
            let mut chip = Chip { key, x: [0; 32], y: [0; 32] };
            // a type, a length, then the two halves
            let (mut blob, mut len) = ([0u8; 72], 0);
            check("public key", NCryptExportKey(key, 0, BCRYPT_ECCPUBLIC_BLOB, std::ptr::null(), blob.as_mut_ptr(), 72, &mut len, 0))?;
            if len != 72 || blob[..4] != BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes() || blob[4..8] != 32u32.to_le_bytes() {
                return Err("an unexpected kind of key".into());
            }
            chip.x.copy_from_slice(&blob[8..40]);
            chip.y.copy_from_slice(&blob[40..]);
            Ok(chip)
        }
    }

    /// Remove the key from the chip for good.
    #[cfg(test)]
    pub(super) fn delete(mut self) {
        unsafe { windows_sys::Win32::Security::Cryptography::NCryptDeleteKey(self.key, 0) };
        self.key = 0; // (deleting also closes it)
    }

    #[cfg(test)]
    pub(super) fn signed(&self, hash: &[u8; 32], signature: &[u8; 64]) -> bool {
        unsafe { windows_sys::Win32::Security::Cryptography::NCryptVerifySignature(self.key, std::ptr::null(), hash.as_ptr(), 32, signature.as_ptr(), 64, 0) == 0 }
    }
}

#[cfg(windows)]
impl Drop for Chip {
    fn drop(&mut self) {
        if self.key != 0 {
            unsafe { windows_sys::Win32::Security::Cryptography::NCryptFreeObject(self.key) };
        }
    }
}

#[cfg(windows)]
impl Signer for Chip {
    fn public(&self) -> ([u8; 32], [u8; 32]) {
        (self.x, self.y)
    }
    fn sign(&self, hash: &[u8; 32]) -> Result<[u8; 64], String> {
        use windows_sys::Win32::Security::Cryptography::{NCryptSignHash, NCRYPT_SILENT_FLAG};
        let (mut out, mut len) = ([0u8; 64], 0);
        let r = unsafe { NCryptSignHash(self.key, std::ptr::null(), hash.as_ptr(), 32, out.as_mut_ptr(), 64, &mut len, NCRYPT_SILENT_FLAG) };
        if r != 0 || len != 64 { Err(format!("signature: {r:#x}")) } else { Ok(out) }
    }
}
