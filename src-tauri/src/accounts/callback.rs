//! Where the browser comes back to: one page on this computer only, open while you sign in.
use super::Secret;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

const RETURNING: &str = "Luna is finishing your request. If this tab stays open, you can close it and return to Luna.";
const DENIED: &str = "Access wasn't approved. You can close this tab and return to Luna.";
const NOT_THIS: &str = "This isn't the sign-in Luna is waiting for.";
// Remove the code from the address bar, and close the tab if the browser lets a page do that.
// It mostly doesn't (see tab.rs), so the page stays useful.
const RETURN_SCRIPT: &str = "try { history.replaceState(null, '', '/'); } catch (_) {} window.close();";

pub(super) struct Listener {
    listener: TcpListener,
    pub(super) address: String,
    /// What the tab is called once you're done there: no other tab has this name.
    title: String,
}

enum Answer {
    Code(Secret),
    Denied,
    /// Something else on this computer, or an older sign-in.
    Unrelated,
}

impl Listener {
    /// `name`: how the address calls this computer (127.0.0.1 or localhost).
    pub(super) fn new(name: &str) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("Couldn't get ready to sign in: {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        Ok(Self { listener, address: format!("http://{name}:{port}"), title: format!("Return to Luna {}", &super::new_id()?[..12]) })
    }

    /// The code that came with `state`. Anything else is turned away and the wait goes on.
    pub(super) fn wait(&self, state: &str, patience: Duration, waiting: impl Fn() -> bool) -> Result<Secret, String> {
        let until = Instant::now() + patience;
        while Instant::now() < until {
            if !waiting() {
                return Err("Sign-in was cancelled.".into());
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => match answer(&mut stream, state) {
                    Answer::Code(code) => {
                        if !waiting() {
                            reply(&mut stream, "400 Bad Request", NOT_THIS, None);
                            return Err("Sign-in was cancelled.".into());
                        }
                        reply(&mut stream, "200 OK", RETURNING, Some((self.title.as_str(), RETURN_SCRIPT)));
                        #[cfg(all(windows, not(test)))]
                        super::tab::close_soon(self.title.clone());
                        return Ok(code);
                    }
                    Answer::Denied => {
                        reply(&mut stream, "200 OK", DENIED, None);
                        return Err("Not connected: access wasn't allowed.".into());
                    }
                    Answer::Unrelated => reply(&mut stream, "400 Bad Request", NOT_THIS, None),
                },
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(format!("Couldn't hear back from the browser: {e}")),
            }
        }
        Err("Sign-in took too long. Try again.".into())
    }
}

fn answer(stream: &mut TcpStream, state: &str) -> Answer {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let (mut head, mut buf) = (Vec::new(), [0u8; 1024]);
    let until = Instant::now() + Duration::from_secs(5);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf) {
            Ok(n) if n > 0 && head.len() + n <= 16 * 1024 && Instant::now() < until => head.extend_from_slice(&buf[..n]),
            _ => return Answer::Unrelated,
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut line = head.lines().next().unwrap_or("").split(' ');
    let (Some("GET"), Some(path)) = (line.next(), line.next()) else { return Answer::Unrelated };
    let Ok(url) = tauri::Url::parse("http://127.0.0.1").and_then(|base| base.join(path)) else { return Answer::Unrelated };
    // exactly one of each, or it isn't Google's answer
    let one = |name: &str| {
        let mut all = url.query_pairs().filter(|(k, _)| k == name).map(|(_, v)| v.into_owned());
        all.next().filter(|v| !v.is_empty() && all.next().is_none())
    };
    if url.path() != "/" || one("state").as_deref() != Some(state) {
        return Answer::Unrelated;
    }
    match (one("code"), one("error")) {
        (Some(code), None) => Answer::Code(Secret(code)),
        (None, Some(_)) => Answer::Denied,
        _ => Answer::Unrelated,
    }
}

fn reply(stream: &mut TcpStream, status: &str, text: &str, done: Option<(&str, &str)>) {
    use base64::Engine;
    let mut page = format!("<!doctype html><html lang=en><meta charset=utf-8><title>{}</title><p>{text}</p>", done.map_or("Return to Luna", |(title, _)| title));
    let policy = match done {
        Some((_, script)) => {
            page.push_str(&format!("<script>{script}</script>"));
            let hash = base64::engine::general_purpose::STANDARD.encode(super::sha256(script.as_bytes()));
            format!("default-src 'none'; base-uri 'none'; frame-ancestors 'none'; script-src 'sha256-{hash}'")
        }
        None => "default-src 'none'; base-uri 'none'; frame-ancestors 'none'".into(),
    };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
        Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {policy}\r\nConnection: close\r\n\r\n{page}", page.len());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_accepted_callback_offers_to_close_its_tab() {
        let listener = Listener::new("127.0.0.1").unwrap();
        std::thread::scope(|scope| {
            let wait = scope.spawn(|| listener.wait("test-state", Duration::from_secs(5), || true));
            let visit = |query: &str| {
                let mut stream = TcpStream::connect(listener.address.trim_start_matches("http://")).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                write!(stream, "GET /?{query} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
                let mut result = String::new();
                stream.read_to_string(&mut result).unwrap();
                result
            };
            let invalid = visit("state=wrong&code=unrelated");
            assert!(invalid.starts_with("HTTP/1.1 400") && !invalid.contains("<script>") && !invalid.contains(&listener.title));
            let accepted = visit("state=test-state&code=ordinary-test-code");
            assert!(accepted.starts_with("HTTP/1.1 200") && accepted.contains(RETURN_SCRIPT) && accepted.contains(&format!("<title>{}</title>", listener.title)));
            assert_ne!(listener.title, Listener::new("127.0.0.1").unwrap().title);
            assert!(accepted.contains("Cache-Control: no-store") && accepted.contains("script-src 'sha256-"));
            assert!(accepted.contains("If this tab stays open") && !accepted.contains("ordinary-test-code"));
            assert_eq!(wait.join().unwrap().unwrap().0, "ordinary-test-code");
        });
    }
}
