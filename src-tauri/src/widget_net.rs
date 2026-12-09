//! Read-only access to public HTTPS sites named in the manifest and approved in Settings.
use std::collections::HashMap;
use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);
/// At most this many requests a minute per widget: bursts on load are fine, floods are not.
const PER_MINUTE: usize = 60;
static RECENT: Mutex<Option<HashMap<String, Vec<Instant>>>> = Mutex::new(None);

fn check(url: &str, allowed: &[String]) -> Result<tauri::Url, String> {
    if url.len() > 4096 {
        return Err("That web address is too long.".into());
    }
    let u = tauri::Url::parse(url).map_err(|_| "That isn't a web address.")?;
    if u.scheme() != "https" || u.port().is_some() || !u.username().is_empty() || u.password().is_some() {
        return Err("Widgets need an HTTPS address without credentials or a custom port.".into());
    }
    let host = u.host_str().filter(|h| crate::kinds::valid_host(h) && h.parse::<IpAddr>().is_err())
        .ok_or("Widgets need a domain name, not an IP address.")?;
    if !allowed.iter().any(|h| h == host) {
        return Err(format!("This widget isn't allowed to contact {host}."));
    }
    Ok(u)
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(matches!(a, 0 | 10 | 127 | 224..=255)
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && (b == 168 || (b == 0 && matches!(c, 0 | 2))))
                || (a == 198 && (matches!(b, 18 | 19) || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // Global unicast only, excluding protocol assignments, documentation and 6to4.
            (0x2000..=0x3fff).contains(&a)
                && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
                && !matches!(a, 0x2002 | 0x3fff)
        }
    }
}

fn resolve(address: &str) -> io::Result<Vec<SocketAddr>> {
    let ips: Vec<_> = address.to_socket_addrs()?.collect();
    if ips.is_empty() || ips.iter().any(|ip| !public_ip(ip.ip())) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Widgets can only contact public sites"));
    }
    Ok(ips)
}

fn admit(kind: &str) -> bool {
    let mut guard = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let recent = guard.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    let times = recent.entry(kind.into()).or_default();
    times.retain(|at| now.duration_since(*at) < Duration::from_secs(60));
    if times.len() >= PER_MINUTE {
        return false;
    }
    times.push(now);
    true
}

/// Why a request didn't get an answer, in a few words (no addresses or request details).
fn reason(e: &ureq::Error) -> String {
    let text = e.to_string();
    if text.contains("only contact public sites") {
        "its address isn't a public one (a VPN, proxy or filter may be answering for it).".into()
    } else if let ureq::Error::Transport(t) = e {
        format!("{:?}", t.kind()).to_lowercase().replace("dns", "address lookup") + &t.message().map(|m| format!(" ({m})")).unwrap_or_default()
    } else {
        text
    }
}

pub fn fetch(kind: &str, url: &str, allowed: &[String]) -> Result<serde_json::Value, String> {
    let (status, content_type, url, bytes) = fetch_bytes(kind, url, allowed)?;
    Ok(serde_json::json!({ "status": status, "contentType": content_type,
        "url": url, "body": String::from_utf8_lossy(&bytes) }))
}

/// The same request, its reply as bytes (a picture a background page saves; see kinds.rs).
pub fn fetch_bytes(kind: &str, url: &str, allowed: &[String]) -> Result<(u16, String, String, Vec<u8>), String> {
    let url = check(url, allowed)?;
    if !admit(kind) {
        return Err("This widget is making too many requests; wait a moment.".into());
    }
    // Connect to the same addresses checked above; no second DNS lookup or environment proxy.
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(false).resolver(resolve)
        .redirects(0).timeout(TIMEOUT).build();
    let response = match agent.get(url.as_str()).call() {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(e) => return Err(format!("Couldn't reach {}: {}", url.host_str().unwrap_or_default(), reason(&e))),
    };
    let status = response.status();
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Err("The site redirected the request. Use its final HTTPS address instead.".into());
    }
    let content_type = response.content_type().to_string();
    let mut bytes = Vec::new();
    response.into_reader().take(MAX_RESPONSE + 1).read_to_end(&mut bytes).map_err(|_| "Couldn't read the site's reply.")?;
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err("The answer is too big for a widget.".into());
    }
    Ok((status, content_type, url.to_string(), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_approved_https_domain_on_the_default_port() {
        let allowed = vec!["api.example.com".into()];
        assert!(check("https://API.example.com:443/today", &allowed).is_ok());
        assert!(check("https://api.example.com/today", &[]).is_err());
        for url in ["http://api.example.com", "https://api.example.com.example.org", "https://api.example.com:444", "https://user@api.example.com", "https://127.0.0.1", "file:///a"] {
            assert!(check(url, &allowed).is_err(), "{url}");
        }
    }

    #[test]
    fn a_page_cant_flood_a_site() {
        let kind = format!("flood-{}", std::process::id());
        for _ in 0..PER_MINUTE {
            assert!(admit(&kind), "a burst on load is fine");
        }
        assert!(!admit(&kind));
        assert!(admit(&format!("{kind}-other")), "each widget has its own share");
    }

    /// Needs the internet: cargo test live_https -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_https() {
        let r = fetch("live-test", "https://example.com/", &["example.com".into()]);
        println!("{r:?}");
        assert!(r.is_ok());
    }

    #[test]
    fn refuses_nonpublic_addresses() {
        for addr in ["127.0.0.1", "10.0.0.1", "169.254.169.254", "100.64.0.1", "192.168.1.1", "224.0.0.1", "::1", "::ffff:127.0.0.1", "fc00::1", "fe80::1", "2002:7f00:1::1"] {
            assert!(!public_ip(addr.parse().unwrap()), "{addr}");
        }
        assert!(resolve("127.0.0.1:443").is_err());
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        assert!(public_ip("2606:4700::1111".parse().unwrap()));
    }
}
