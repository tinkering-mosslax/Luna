//! Files that come and go with your emails: the ones you pick to send, and the ones you save. A
//! widget only ever hears their names and sizes.
use super::{new_id, page::lock, Provider};
use crate::util::plain_text;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type R<T> = Result<T, String>;
/// How many go with one email.
const MOST: usize = 10;

/// What a provider takes with one email, before it's written out as text (a third longer).
/// (Outlook takes more only in pieces, which Luna doesn't do.)
pub(super) fn room(provider: Provider) -> usize {
    match provider { Provider::Google => 18 * 1024 * 1024, Provider::Microsoft => 2_500_000 }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Attached {
    pub(super) name: String,
    pub(super) bytes: Arc<Vec<u8>>,
}

/// They fit in one email together.
pub(super) fn fit(provider: Provider, files: &[Attached]) -> R<()> {
    if files.len() > MOST { return Err(format!("That's more than {MOST} files.")); }
    if files.iter().map(|f| f.bytes.len()).sum::<usize>() > room(provider) {
        return Err(format!("Those files are too big for one email. {} takes {} MB from Luna.", provider.name(), if provider == Provider::Google { "18" } else { "2.5" }));
    }
    Ok(())
}

struct Picked { token: String, who: String, file: Attached }
/// In memory only, and gone when the widget is put away.
static PICKED: Mutex<Vec<Picked>> = Mutex::new(vec![]);

pub(super) fn put_away() { lock(&PICKED).clear(); }

/// You picked these in Windows' own window for the widget `who`: what to call each, and its size.
pub(super) fn picked(who: &str, paths: &[PathBuf]) -> R<Vec<(String, String, usize)>> {
    let most = room(Provider::Google);
    let mut all = vec![];
    for path in paths {
        let info = std::fs::metadata(path).map_err(|_| "That file couldn't be read.")?;
        let name = safe_name(&path.file_name().unwrap_or_default().to_string_lossy());
        if !info.is_file() || info.len() > most as u64 { return Err(format!("“{name}” is too big for an email.")); }
        let bytes = std::fs::read(path).map_err(|_| format!("“{name}” couldn't be read."))?;
        all.push(Picked { token: new_id()?, who: who.into(), file: Attached { name, bytes: Arc::new(bytes) } });
    }
    let mut kept = lock(&PICKED);
    let (count, size) = kept.iter().chain(&all).fold((0, 0), |(n, size), p| (n + 1, size + p.file.bytes.len()));
    // (a few drafts' worth)
    if count > 3 * MOST || size > 3 * most { return Err("Those are more files than Luna keeps at once. Close the widget and start again.".into()); }
    let told = all.iter().map(|p| (p.token.clone(), p.file.name.clone(), p.file.bytes.len())).collect();
    kept.extend(all);
    Ok(told)
}

pub(super) fn take(who: &str, tokens: &[String]) -> R<Vec<Attached>> {
    let kept = lock(&PICKED);
    tokens.iter().map(|t| kept.iter().find(|p| p.who == who && p.token == *t).map(|p| p.file.clone()).ok_or_else(|| "Pick that file again.".to_string())).collect()
}

/// Into Downloads, beside anything that has the same name. Windows treats it as coming from the
/// internet. Luna never opens it.
pub(super) fn save(folder: &Path, name: &str, bytes: &[u8]) -> R<String> {
    let name = safe_name(name);
    let (stem, ext) = match name.rsplit_once('.') { Some((s, e)) if !s.is_empty() => (s, format!(".{e}")), _ => (name.as_str(), String::new()) };
    for n in 1..1000 {
        let name = if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") };
        let path = folder.join(&name);
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("The file couldn't be saved in Downloads.".into()),
        };
        #[cfg(windows)]
        {
            let mut mark = path.clone().into_os_string();
            mark.push(":Zone.Identifier");
            // (a drive that can't hold the mark still gets the file, as with a browser)
            let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        if file.write_all(bytes).and_then(|()| file.flush()).is_err() {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err("The file couldn't be saved in Downloads.".into());
        }
        return Ok(name);
    }
    Err("Downloads has too many files with that name.".into())
}

/// A name that is only a name on Windows.
pub(super) fn safe_name(name: &str) -> String {
    let clean: String = plain_text(name, 1000).chars().map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches(|c: char| c == ' ' || c == '.');
    let (stem, ext) = match clean.rsplit_once('.') { Some((s, e)) if e.chars().count() <= 16 => (s, format!(".{e}")), _ => (clean, String::new()) };
    let stem: String = stem.chars().take(120).collect();
    let first = stem.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || first.strip_prefix("COM").or_else(|| first.strip_prefix("LPT")).is_some_and(|n| n.chars().count() == 1);
    if stem.is_empty() { format!("attachment{ext}") } else if device { format!("_{stem}{ext}") } else { format!("{stem}{ext}") }
}

/// What kind of file it says it is, for the other end to show. Unknown is fine.
pub(super) fn kind(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt") => "text/plain",
        Some("csv") => "text/csv",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_saved_under_a_harmless_name_and_never_over_another() {
        for (name, is) in [("a.txt", "a.txt"), ("..\\..\\evil.exe", "_.._evil.exe"), ("C:/x.pdf", "C__x.pdf"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("  ", "attachment"), (".", "attachment"), ("a.txt:hidden", "a.txt_hidden"), ("x\u{202e}gpj.exe", "x gpj.exe"), ("trail. ", "trail")] {
            assert_eq!(safe_name(name), is, "{name}");
        }
        assert!(safe_name(&format!("{}.pdf", "x".repeat(900))).len() == 124);
        let folder = std::env::temp_dir().join(format!("luna-files-{}", new_id().unwrap()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(save(&folder, "a.txt", b"one").unwrap(), "a.txt");
        assert_eq!(save(&folder, "a.txt", b"two").unwrap(), "a (2).txt");
        assert_eq!((std::fs::read(folder.join("a.txt")).unwrap(), std::fs::read(folder.join("a (2).txt")).unwrap()), (b"one".to_vec(), b"two".to_vec()));
        // only the widget you picked it for may send it, until it's put away
        let told = picked("mail", &[folder.join("a.txt")]).unwrap();
        assert_eq!((told[0].1.as_str(), told[0].2), ("a.txt", 3));
        let token = [told[0].0.clone()];
        assert!(take("other", &token).is_err() && picked("mail", &[folder.clone()]).is_err());
        assert_eq!(*take("mail", &token).unwrap()[0].bytes, b"one".to_vec());
        put_away();
        assert!(take("mail", &token).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
        let big = Attached { name: "x".into(), bytes: Arc::new(vec![0; 3_000_000]) };
        assert!(fit(Provider::Google, std::slice::from_ref(&big)).is_ok() && fit(Provider::Microsoft, &[big]).is_err());
    }
}
