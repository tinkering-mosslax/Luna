//! Keeps one connection's sign-in on disk: encrypted for your Windows account, in a file that
//! agents can't open (see write_scope.rs). Without that protection nothing is kept or read.
use super::{provider::Client, Account, Provider, Saved, Secret, Store};
use std::path::PathBuf;

/// One file here.
pub(super) struct Sealed {
    file: PathBuf,
    /// Mixed into the encryption, so one file is no use as another.
    purpose: String,
}

pub(super) struct Vault(Sealed);

impl Sealed {
    pub(super) fn new(name: &str, purpose: &str) -> Result<Self, String> {
        Ok(Self { file: folder()?.join(format!("{name}.bin")), purpose: purpose.into() })
    }

    pub(super) fn read(&self) -> Result<Option<Vec<u8>>, String> {
        protected()?;
        match std::fs::read(&self.file) {
            Ok(sealed) => platform::unseal(&sealed, &self.purpose).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("The saved sign-in can't be read: {e}")),
        }
    }

    pub(super) fn write(&self, plain: &[u8]) -> Result<(), String> {
        protected()?;
        let sealed = platform::seal(plain, &self.purpose)?;
        let failed = |e: std::io::Error| format!("The sign-in couldn't be kept: {e}");
        std::fs::create_dir_all(self.file.parent().ok_or("no folder")?).map_err(failed)?;
        // Its permissions are there before its contents are, and move with it.
        let new = self.file.with_extension("new");
        let _ = std::fs::remove_file(&new);
        let done = (|| {
            let mut f = private_file(&new)?;
            std::io::Write::write_all(&mut f, &sealed)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&new, &self.file)
        })();
        if done.is_err() { let _ = std::fs::remove_file(&new); }
        done.map_err(failed)
    }

    fn clear(&self) -> Result<(), String> {
        for file in [self.file.with_extension("new"), self.file.clone()] {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("The saved sign-in couldn't be removed: {e}")),
                _ => {}
            }
        }
        Ok(())
    }
}

impl Vault {
    pub(super) fn new(provider: Provider, connection: &str) -> Result<Self, String> {
        if !valid(connection) { return Err("That isn't a connection.".into()); }
        let name = format!("{}-{connection}", provider.id());
        Ok(Self(Sealed::new(&name, &format!("Luna sign-in: {name}"))?))
    }

    /// Every connection kept here, to pick up again when Luna starts.
    pub(super) fn list() -> Result<Vec<(Provider, String)>, String> {
        let files = match std::fs::read_dir(folder()?) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(format!("The saved sign-ins can't be read: {e}")),
        };
        let mut all: Vec<_> = files.flatten().filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let (provider, connection) = name.strip_suffix(".bin")?.split_once('-')?;
            let provider = Provider::from_id(provider)?;
            valid(connection).then(|| (provider, connection.to_string()))
        }).collect();
        all.sort();
        Ok(all)
    }
}

fn folder() -> Result<PathBuf, String> {
    Ok(crate::config::config_dir().ok_or("Luna has nowhere to keep a sign-in.")?.join("accounts"))
}

fn valid(connection: &str) -> bool {
    connection.len() == 32 && connection.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A new file only Windows, you and Luna can open; no agent can.
fn private_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    #[cfg(all(windows, feature = "local-build"))]
    return crate::write_scope::new_private_build_grant(path);
    #[cfg(not(all(windows, feature = "local-build")))]
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, path.display().to_string()))
}

fn protected() -> Result<(), String> {
    if crate::write_scope::guarded() { Ok(()) } else { Err("Luna can't keep agents out on this computer, so she won't keep a sign-in.".into()) }
}

impl Store for Vault {
    fn load(&self) -> Result<Option<Saved>, String> {
        let Some(plain) = self.0.read()? else { return Ok(None) };
        let bad = "The saved sign-in is damaged.";
        let v: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| bad)?;
        let scopes = v["scopes"].as_array().ok_or(bad)?.iter().map(|s| s.as_str().map(str::to_string)).collect::<Option<_>>().ok_or(bad)?;
        let text = |k: &str| v[k].as_str().map(str::to_string);
        let account = Account { id: text("account").ok_or(bad)?, email: text("email").ok_or(bad)? };
        let client = Client { id: text("client").ok_or(bad)?, secret: text("clientSecret").map(Secret) };
        Ok(Some(Saved { client, account, refresh: text("refresh").map(Secret), scopes, may: serde_json::from_value(v["may"].clone()).unwrap_or_default(), bound: v["bound"].as_bool().ok_or(bad)? }))
    }

    fn save(&self, saved: &Saved) -> Result<(), String> {
        let plain = serde_json::json!({ "client": saved.client.id, "clientSecret": saved.client.secret.as_ref().map(|s| &s.0), "account": saved.account.id, "email": saved.account.email, "refresh": saved.refresh.as_ref().map(|r| &r.0), "scopes": saved.scopes, "may": saved.may, "bound": saved.bound }).to_string();
        self.0.write(plain.as_bytes())
    }

    fn clear(&self) -> Result<(), String> {
        self.0.clear()
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn seal(_: &[u8], _: &str) -> Result<Vec<u8>, String> { Err("this needs Windows".into()) }
    pub fn unseal(_: &[u8], _: &str) -> Result<Vec<u8>, String> { Err("this needs Windows".into()) }
}

#[cfg(windows)]
mod platform {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::*;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
    }

    /// Copy out what Windows made, then wipe and free its copy.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let made = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let bytes = made.to_vec();
        made.fill(0);
        LocalFree(out.pbData as _);
        bytes
    }

    pub fn seal(plain: &[u8], purpose: &str) -> Result<Vec<u8>, String> {
        let mut out = blob(&[]);
        let ok = unsafe { CryptProtectData(&blob(plain), null(), &blob(purpose.as_bytes()), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
        if ok == 0 { return Err(format!("Windows couldn't encrypt the sign-in: {}", std::io::Error::last_os_error())); }
        Ok(unsafe { take(out) })
    }

    pub fn unseal(sealed: &[u8], purpose: &str) -> Result<Vec<u8>, String> {
        let mut out = blob(&[]);
        let ok = unsafe { CryptUnprotectData(&blob(sealed), null_mut(), &blob(purpose.as_bytes()), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
        if ok == 0 { return Err(format!("The saved sign-in can't be opened: {}", std::io::Error::last_os_error())); }
        Ok(unsafe { take(out) })
    }
}
