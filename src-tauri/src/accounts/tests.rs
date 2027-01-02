//! A pretend Google and Microsoft on this computer. No real account, credential or internet.
use super::*;
use permissions::Can;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

type Form = BTreeMap<String, String>;
#[derive(Clone, Debug)]
struct Asked {
    path: String,
    proof: Option<Value>,
    form: Form,
    query: Form,
    bearer: Option<String>,
}
type Answer = (u16, Option<&'static str>, Value);

struct Fake {
    at: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}
impl Fake {
    fn new(answer: impl Fn(&Asked) -> Answer + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let (mut bytes, mut buf) = (vec![], [0u8; 4096]);
                let (head, body) = loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    bytes.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = header(head, "content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
                        if body.len() >= len { break (head.to_string(), body.to_string()); }
                    }
                    if n == 0 { break (String::new(), String::new()); }
                };
                let ask = Asked {
                    path: head.split([' ', '?']).nth(1).unwrap_or("").into(),
                    query: query(&format!("http://x{}", head.split(' ').nth(1).unwrap_or(""))),
                    bearer: header(&head, "authorization"),
                    proof: header(&head, "dpop").map(|p| part(&p, 1)),
                    form: tauri::Url::parse(&format!("http://x/?{body}")).unwrap().query_pairs().into_owned().collect(),
                };
                log.lock().unwrap().push(ask.clone());
                let (status, nonce, reply) = answer(&ask);
                let nonce = nonce.map(|n| format!("DPoP-Nonce: {n}\r\n")).unwrap_or_default();
                let reply = reply.to_string();
                let _ = write!(stream, "HTTP/1.1 {status} X\r\n{nonce}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            }
        });
        Self { at, asked }
    }
    fn asked(&self, path: &str) -> Vec<Asked> {
        self.asked.lock().unwrap().iter().filter(|a| a.path == path).cloned().collect()
    }
}
fn header(head: &str, name: &str) -> Option<String> {
    head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().into())
}
fn part(token: &str, n: usize) -> Value {
    let bytes = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, token.split('.').nth(n).unwrap()).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
fn person(n: &str) -> Account {
    Account { id: format!("id-{n}"), email: format!("{n}@example.invalid") }
}
fn see() -> May { May::of(&[Can::MailSee]) }
fn client() -> Client {
    Client { id: "luna-test".into(), secret: Some(Secret("not-really".into())) }
}
fn kept(provider: Provider, n: &str) -> Saved {
    Saved { client: client(), account: person(n), refresh: Some(Secret(format!("refresh-{n}"))), scopes: provider.scopes(see()).split(' ').map(str::to_string).collect(), may: see(), bound: false }
}
fn id_token(n: &str, client: &str) -> String {
    let who = json!({ "iss": "https://accounts.google.com", "aud": client, "sub": person(n).id, "email": person(n).email });
    format!("e30.{}.sig", url_text(who.to_string().as_bytes()))
}
/// `code`: "code-1" is person 1 signing in. None: a renewal.
fn given(provider: Provider, code: Option<&String>) -> Value {
    let mut v = json!({ "access_token": "access-1", "expires_in": 3600, "token_type": "Bearer", "scope": provider.scopes(see()) });
    if let Some(n) = code.map(|c| c.trim_start_matches("code-")) {
        v["refresh_token"] = format!("refresh-{n}").into();
        v["id_token"] = id_token(n, "luna-test").into();
    }
    v
}
/// Google when all is well.
fn agreeable(provider: Provider) -> impl Fn(&Asked) -> Answer + Send + 'static {
    move |a| match a.path.as_str() {
        "/token" => (200, None, given(provider, a.form.get("code"))),
        "/revoke" => (200, None, json!({})),
        _ => (404, None, json!({})),
    }
}

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<Option<Saved>>>, bool);
impl Store for Memory {
    fn load(&self) -> Result<Option<Saved>, String> { Ok(self.0.lock().unwrap().clone()) }
    fn save(&self, s: &Saved) -> Result<(), String> {
        if self.1 { return Err("disk full".into()); }
        *self.0.lock().unwrap() = Some(s.clone());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> { *self.0.lock().unwrap() = None; Ok(()) }
}

struct Pen;
impl proof::Signer for Pen {
    fn public(&self) -> ([u8; 32], [u8; 32]) { ([1; 32], [2; 32]) }
    fn sign(&self, _: &[u8; 32]) -> Result<[u8; 64], String> { Ok([3; 64]) }
}

fn sign_in(provider: Provider, google: &Fake, store: &Memory, chip: bool) -> SignIn {
    beside(&Default::default(), provider, google, store, chip)
}
/// A connection that knows of the others in `claims`.
fn beside(claims: &Arc<Claims>, provider: Provider, google: &Fake, store: &Memory, chip: bool) -> SignIn {
    let signer = chip.then(|| Box::new(Pen) as Box<dyn proof::Signer>);
    let s = SignIn::new(new_id().unwrap(), claims.clone(), provider, client(), Endpoints::fake(provider, &google.at), Box::new(store.clone()), signer);
    if s.account().is_none() { s.wants(see()); }
    s
}
fn query(url: &str) -> Form {
    tauri::Url::parse(url).unwrap().query_pairs().into_owned().collect()
}
fn visit(redirect: &str, path: &str) -> String {
    let mut s = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
    write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}
/// You, saying yes in the browser.
fn agree(url: &str) -> Result<(), String> {
    agree_as("1")(url)
}
/// You, choosing one of your accounts there.
fn agree_as(n: &'static str) -> impl FnOnce(&str) -> Result<(), String> {
    move |url| {
        let q = query(url);
        std::thread::spawn(move || visit(&q["redirect_uri"], &format!("/?state={}&code=code-{n}", q["state"])));
        Ok(())
    }
}

#[test]
fn signing_in_asks_for_this_service_only_and_proves_who_asked() {
    let (google, store) = (Fake::new(agreeable(Provider::Google)), Memory::default());
    let s = sign_in(Provider::Google, &google, &store, false);
    let page = Mutex::new(String::new());
    s.connect(|url| { *page.lock().unwrap() = url.into(); agree(url) }).unwrap();
    let q = query(&page.lock().unwrap());
    assert_eq!(q["scope"], Provider::Google.scopes(see()));
    assert!(!q.contains_key("include_granted_scopes"));
    assert!(q["redirect_uri"].starts_with("http://127.0.0.1:"));
    let sent = &google.asked("/token")[0].form;
    assert_eq!(q["code_challenge"], url_text(&sha256(sent["code_verifier"].as_bytes())));
    assert_eq!((sent["code"].as_str(), &sent["redirect_uri"]), ("code-1", &q["redirect_uri"]));
    assert!(sent["code_verifier"].len() >= 43 && q["state"].len() >= 43 && q["state"] != sent["code_verifier"]);
    assert!(!page.lock().unwrap().contains(&sent["code_verifier"]) && !page.lock().unwrap().contains("not-really"));
    assert_eq!(s.access().unwrap().0, "access-1");
    assert!(s.connect(|_| panic!("already connected")).is_err());
}

#[test]
fn only_googles_answer_to_this_sign_in_counts() {
    let (google, store) = (Fake::new(agreeable(Provider::Google)), Memory::default());
    let s = sign_in(Provider::Google, &google, &store, false);
    s.connect(|url| {
        let q = query(url);
        std::thread::spawn(move || {
            let (at, state) = (&q["redirect_uri"], &q["state"]);
            for wrong in ["/?state=guess&code=evil".to_string(), "/?code=evil".into(), "/favicon.ico".into(), format!("/other?state={state}&code=evil"),
                format!("/?state={state}&code=evil&code=evil2"), format!("/?state={state}&state=x&code=evil"), format!("/?state={state}")] {
                assert!(visit(at, &wrong).starts_with("HTTP/1.1 400"), "{wrong}");
            }
            let page = visit(at, &format!("/?state={state}&code=code-1"));
            assert!(page.starts_with("HTTP/1.1 200") && !page.contains("code-1"));
        });
        Ok(())
    }).unwrap();
    assert_eq!(google.asked("/token").len(), 1);
    assert_eq!(google.asked("/token")[0].form["code"], "code-1");
}

#[test]
fn saying_no_or_cancelling_leaves_nothing_behind() {
    let (google, store) = (Fake::new(agreeable(Provider::Google)), Memory::default());
    let s = sign_in(Provider::Google, &google, &store, false);
    let no = s.connect(|url| {
        let q = query(url);
        std::thread::spawn(move || visit(&q["redirect_uri"], &format!("/?state={}&error=access_denied", q["state"])));
        Ok(())
    });
    assert!(no.is_err() && s.state() == State::Disconnected);
    assert!(s.connect(|_| Err("no browser".into())).is_err());
    assert_eq!(s.state(), State::Disconnected);
    // disconnecting while the browser page is open ends the wait
    assert!(s.connect(|_| { s.disconnect().unwrap(); Ok(()) }).unwrap_err().contains("cancelled"));
    assert_eq!(s.state(), State::Disconnected);
    assert!(google.asked("/token").is_empty() && store.load().unwrap().is_none());
}

#[test]
fn a_late_answer_cannot_undo_a_disconnect() {
    let store = Memory::default();
    let (ask, asked) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let google = Fake::new(move |a| {
        if a.path == "/token" { ask.send(()).unwrap(); wait.recv().unwrap(); }
        agreeable(Provider::Google)(a)
    });
    let s = sign_in(Provider::Google, &google, &store, false);
    std::thread::scope(|t| {
        let connecting = t.spawn(|| s.connect(agree));
        asked.recv().unwrap();
        s.disconnect().unwrap();
        go.send(()).unwrap();
        assert!(connecting.join().unwrap().is_err());
    });
    assert_eq!(s.state(), State::Disconnected);
    assert!(store.load().unwrap().is_none() && s.access().is_err());
    assert_eq!(google.asked("/revoke")[0].form["token"], "refresh-1", "Google is told the unused sign-in is over");
}

#[test]
fn more_or_less_access_than_asked_for_is_refused() {
    let one = "https://www.googleapis.com/auth/gmail.metadata";
    let extra = format!("{} https://www.googleapis.com/auth/gmail.readonly", Provider::Google.scopes(see()));
    for scope in [one.to_string(), extra] {
        let store = Memory::default();
        let google = Fake::new(move |a| {
            let mut reply = given(Provider::Google, Some(&"code-1".into()));
            reply["scope"] = scope.clone().into();
            (200, None, if a.path == "/token" { reply } else { json!({}) })
        });
        let s = sign_in(Provider::Google, &google, &store, false);
        assert!(s.connect(agree).is_err());
        assert_eq!(s.state(), State::ReconnectRequired);
        assert!(store.load().unwrap().is_none());
        assert_eq!(google.asked("/revoke").len(), 1);
    }
}

#[test]
fn a_sign_in_that_cannot_be_kept_safely_is_given_back() {
    let (google, store) = (Fake::new(agreeable(Provider::Google)), Memory(Default::default(), true));
    let s = sign_in(Provider::Google, &google, &store, false);
    assert_eq!(s.connect(agree).unwrap_err(), "disk full");
    assert!(s.access().is_err());
    assert_eq!(google.asked("/revoke").len(), 1);
}

#[test]
fn you_stay_signed_in_after_a_restart_until_google_or_you_end_it() {
    let store = Memory::default();
    let mood = Arc::new(Mutex::new("fine"));
    let now = mood.clone();
    let google = Fake::new(move |a| match (*now.lock().unwrap(), a.path.as_str()) {
        ("busy", "/token") => (503, None, json!({})),
        ("ended", "/token") => (400, None, json!({ "error": "invalid_grant", "error_description": "refresh-1" })),
        _ => agreeable(Provider::Google)(a),
    });
    sign_in(Provider::Google, &google, &store, false).connect(agree).unwrap();

    let s = sign_in(Provider::Google, &google, &store, false);
    *mood.lock().unwrap() = "busy";
    assert!(s.access().is_err());
    assert!(s.connection_kept() && store.load().unwrap().is_some(), "a hiccup isn't the end of a sign-in");
    *mood.lock().unwrap() = "fine";
    assert_eq!(s.access().unwrap().0, "access-1");
    let before = google.asked("/token").len();
    s.access().unwrap();
    assert_eq!(google.asked("/token").len(), before, "a fresh one is used again");

    *mood.lock().unwrap() = "ended";
    let s = sign_in(Provider::Google, &google, &store, false);
    let why = s.access().unwrap_err();
    assert!(why.contains("Sign in again") && !why.contains("refresh-1"));
    assert_eq!(s.state(), State::ReconnectRequired);
    let left = store.load().unwrap().unwrap();
    assert!(left.refresh.is_none() && left.account == person("1"));

    // still listed as yours after another restart, and only that account may take it up again
    let s = sign_in(Provider::Google, &google, &store, false);
    assert_eq!((s.state(), s.account()), (State::ReconnectRequired, Some(person("1"))));
    *mood.lock().unwrap() = "fine";
    assert!(s.connect(agree_as("2")).unwrap_err().contains("1@example.invalid"));
    assert_eq!(store.load().unwrap().unwrap().account, person("1"));
    // cancelling keeps it listed, and it can still be removed or tried again
    assert!(s.connect(|_| { s.cancel(); Ok(()) }).unwrap_err().contains("cancelled"));
    assert_eq!((s.state(), s.account()), (State::ReconnectRequired, Some(person("1"))));
    s.connect(|url| { assert_eq!(query(url)["login_hint"], "1@example.invalid"); agree(url) }).unwrap();
    assert!(s.connection_kept());
}

#[test]
fn several_accounts_can_use_one_service_and_each_disconnects_alone() {
    let google = Fake::new(agreeable(Provider::Google));
    let claims = Arc::new(Claims::default());
    let (home_store, work_store) = (Memory::default(), Memory::default());
    let home = beside(&claims, Provider::Google, &google, &home_store, false);
    let work = beside(&claims, Provider::Google, &google, &work_store, false);
    home.connect(|url| { assert_eq!(query(url)["prompt"], "select_account consent"); agree(url) }).unwrap();
    work.connect(agree_as("2")).unwrap();
    assert_eq!((home.account(), work.account()), (Some(person("1")), Some(person("2"))));

    // the same account again: refused, and Google isn't told to end the one in use
    let twice = beside(&claims, Provider::Google, &google, &Memory::default(), false);
    assert!(twice.connect(agree).unwrap_err().contains("already connected"));
    assert!(google.asked("/revoke").is_empty() && home.connection_kept());

    assert_eq!(home.disconnect(), Ok(true));
    let told: Vec<_> = google.asked("/revoke").into_iter().map(|a| a.form["token"].clone()).collect();
    assert_eq!(told, ["refresh-1"]);
    assert!(home.account().is_none() && home_store.load().unwrap().is_none());
    assert!(work.connection_kept() && work.access().is_ok() && work_store.load().unwrap().is_some());
    // free to be connected anew
    twice.connect(agree).unwrap();
    // after a restart too, one account has one connection
    let claims = Arc::new(Claims::default());
    assert!(beside(&claims, Provider::Google, &google, &work_store, false).connection_kept());
    assert!(!beside(&claims, Provider::Google, &google, &work_store, false).connection_kept());
}

#[test]
fn a_sign_in_without_a_known_account_is_refused() {
    for token in [None, Some(id_token("1", "another-app")), Some("nonsense".to_string())] {
        let google = Fake::new(move |a| {
            let mut reply = given(Provider::Google, a.form.get("code"));
            reply["id_token"] = token.clone().into();
            (200, None, if a.path == "/token" { reply } else { json!({}) })
        });
        let store = Memory::default();
        let s = sign_in(Provider::Google, &google, &store, false);
        assert!(s.connect(agree).unwrap_err().contains("which account"));
        assert!(store.load().unwrap().is_none() && s.account().is_none());
        assert_eq!(google.asked("/revoke").len(), 1);
    }
}
impl SignIn {
    fn connection_kept(&self) -> bool { matches!(self.state(), State::Connected(_)) }
}

#[test]
fn each_account_disconnects_alone_even_when_google_cannot_be_told() {
    let google = Fake::new(|a| match a.path.as_str() {
        "/revoke" => (503, None, json!({})),
        _ if a.form.get("code").is_some_and(|c| c == "code-1") => (200, None, given(Provider::Google, a.form.get("code"))),
        _ => (400, None, json!({})),
    });
    let (home_store, work_store) = (Memory::default(), Memory::default());
    work_store.save(&kept(Provider::Google, "2")).unwrap();
    let claims = Arc::new(Claims::default());
    let (home, work) = (beside(&claims, Provider::Google, &google, &home_store, false), beside(&claims, Provider::Google, &google, &work_store, false));
    home.connect(agree).unwrap();
    assert_eq!(home.disconnect(), Ok(false));
    assert!(home.state() == State::Disconnected && home_store.load().unwrap().is_none());
    assert!(work.connection_kept() && work_store.load().unwrap().is_some());
    assert_eq!(home.disconnect(), Ok(true), "nothing left to do");
}

#[test]
fn an_update_that_wants_more_never_uses_an_older_sign_in() {
    let google = Fake::new(agreeable(Provider::Google));
    let store = Memory::default();
    store.save(&Saved { scopes: vec!["openid".into()], ..kept(Provider::Google, "1") }).unwrap();
    let s = sign_in(Provider::Google, &google, &store, false);
    assert_eq!(s.state(), State::ReconnectRequired);
    assert!(s.access().is_err() && google.asked("/token").is_empty());
    // nor one tied to a chip that's gone
    store.save(&Saved { bound: true, ..kept(Provider::Google, "1") }).unwrap();
    assert_eq!(sign_in(Provider::Google, &google, &store, false).state(), State::ReconnectRequired);
}

/// A Google that gives what it's asked for, if you say yes.
fn generous() -> (Fake, Arc<Mutex<String>>) {
    let asked = Arc::new(Mutex::new(String::new()));
    let gives = asked.clone();
    (Fake::new(move |a| {
        let (status, nonce, mut v) = agreeable(Provider::Google)(a);
        if a.path == "/token" { v["scope"] = gives.lock().unwrap().clone().into(); }
        (status, nonce, v)
    }), asked)
}

#[test]
fn a_new_account_allows_nothing_and_each_thing_is_asked_for_when_you_allow_it() {
    use Can::*;
    let (google, gives) = generous();
    let store = Memory::default();
    let yes = |url: &str| { *gives.lock().unwrap() = query(url)["scope"].clone(); agree(url) };
    let s = SignIn::new(new_id().unwrap(), Default::default(), Provider::Google, client(), Endpoints::fake(Provider::Google, &google.at), Box::new(store.clone()), None);
    s.connect(|url| { assert_eq!(query(url)["scope"], "openid https://www.googleapis.com/auth/userinfo.email"); yes(url) }).unwrap();
    assert!(s.may() == May::default() && s.holds() == May::default() && s.access().is_ok());

    // saying no, cancelling, less than asked, or another account: all stays as it was
    let see = May::of(&[MailSee]);
    let no = |url: &str| { let q = query(url); std::thread::spawn(move || visit(&q["redirect_uri"], &format!("/?state={}&error=access_denied", q["state"]))); Ok(()) };
    let before = store.load().unwrap();
    assert!(s.permit(see, no).is_err());
    assert!(s.permit(see, |_| { s.cancel(); Ok(()) }).unwrap_err().contains("cancelled"));
    assert!(s.permit(see, agree).unwrap_err().contains("nothing changed"), "Google was asked for more, and gave the same");
    assert!(s.permit(see, |url| { *gives.lock().unwrap() = query(url)["scope"].clone(); agree_as("2")(url) }).unwrap_err().contains("2@example.invalid"));
    assert!(s.connection_kept() && s.may() == May::default() && store.load().unwrap() == before);
    let ended: Vec<_> = google.asked("/revoke").into_iter().map(|a| a.form["token"].clone()).collect();
    assert_eq!(ended, ["access-1"], "only the other account's: ending ours would end the sign-in in use");

    // yes: kept, and there after a restart
    s.permit(see, |url| { assert_eq!((query(url)["login_hint"].as_str(), query(url)["prompt"].as_str()), ("1@example.invalid", "consent")); yes(url) }).unwrap();
    assert!(s.may() == see && s.connection_kept());
    let all = May::of(&[MailSee, MailOpen, MailSend, MailDelete]);
    s.permit(all, yes).unwrap();
    let s = sign_in(Provider::Google, &google, &store, false);
    assert!(s.may() == all && s.connection_kept() && s.access().is_ok());

    // off counts at once and is kept; on again needs no browser, as Google gave it already
    s.permit(see, |_| panic!("off needs no browser")).unwrap();
    let s = sign_in(Provider::Google, &google, &store, false);
    // (Google's one right for deleting covers sorting too: held, but off until you turn it on)
    assert!(s.may() == see && s.holds() == all.and(MailChange));
    s.permit(May::of(&[MailSee, MailSend]), |_| panic!("given already")).unwrap();
    s.permit(May::default(), |_| panic!("off needs no browser")).unwrap();
    assert!(s.may() == May::default() && s.connection_kept());
    s.disconnect().unwrap();
    assert!(s.permit(see, |_| panic!("not connected")).is_err());
}

#[test]
fn off_counts_even_when_it_cannot_be_kept() {
    let google = Fake::new(agreeable(Provider::Google));
    let store = Memory(Arc::new(Mutex::new(Some(kept(Provider::Google, "1")))), true);
    let s = sign_in(Provider::Google, &google, &store, false);
    assert!(s.may() == see());
    assert_eq!(s.permit(May::default(), |_| panic!("no browser")).unwrap_err(), "disk full");
    assert!(s.may() == May::default());
}

#[test]
fn proofs_follow_googles_rules_and_answer_its_challenge_once() {
    let google = Fake::new(|a| match a.proof.as_ref().map(|p| p["nonce"].clone()) {
        _ if a.path != "/token" => (200, None, json!({})),
        Some(n) if n == "n-1" => (200, None, given(Provider::Google, a.form.get("code"))),
        _ => (400, Some("n-1"), json!({ "error": "use_dpop_nonce" })),
    });
    let store = Memory::default();
    sign_in(Provider::Google, &google, &store, true).connect(agree).unwrap();
    assert!(store.load().unwrap().unwrap().bound);
    sign_in(Provider::Google, &google, &store, true).access().unwrap();
    let proofs: Vec<Value> = google.asked("/token").into_iter().map(|a| a.proof.unwrap()).collect();
    assert_eq!(proofs.len(), 4);
    for p in &proofs {
        assert_eq!((p["htm"].as_str(), p["htu"].as_str()), (Some("POST"), Some(format!("{}/token", google.at).as_str())));
        assert!(p["iat"].is_u64());
    }
    assert_eq!(proofs[0]["jti"], url_text(&sha256(b"code-1")));
    assert_ne!(proofs[2]["jti"], proofs[3]["jti"], "each renewal's proof is new");
    let made = proof::make(&Pen, "https://x", "id", None).unwrap();
    assert_eq!(part(&made, 0), json!({ "typ": "dpop+jwt", "alg": "ES256", "jwk": { "kty": "EC", "crv": "P-256", "x": url_text(&[1; 32]), "y": url_text(&[2; 32]) } }));
    // a Google that never stops asking isn't asked forever
    let stuck = Fake::new(|_| (400, Some("n-2"), json!({ "error": "use_dpop_nonce" })));
    assert!(sign_in(Provider::Google, &stuck, &Memory::default(), true).connect(agree).is_err());
    assert_eq!(stuck.asked("/token").len(), 2);
}

#[test]
fn secrets_do_not_show_in_messages() {
    let saved = kept(Provider::Google, "1");
    assert!(!format!("{saved:?}").contains("refresh-1"));
    let google = Fake::new(|_| (400, None, json!({ "error": "code-1 not-really" })));
    let why = sign_in(Provider::Google, &google, &Memory::default(), false).connect(agree).unwrap_err();
    assert!(!why.contains("code-1") && !why.contains("not-really"), "{why}");
    let e = Endpoints::real(Provider::Google);
    let page = e.consent_page(&Client { id: "x".into(), secret: None }, "http://127.0.0.1:1", "s", &Secret("v".into()), Asks { may: see(), again: None, more: false });
    assert!(page.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
}

/// A wrong file would only show when somebody tries to sign in. (Its contents stay out of the log.)
#[test]
fn a_local_google_registration_needs_an_explicit_isolated_launch() {
    use std::path::Path;
    let dir = std::env::temp_dir().join(format!("luna-registration-{}", new_id().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("test.json");
    let input = r#"{"installed":{"client_id":"example.apps.googleusercontent.com","client_secret":"fake-desktop-client"}}"#;
    std::fs::write(&file, input).unwrap();
    assert!(page::isolated_google(None, Some(&file)).is_none());
    assert!(page::isolated_google(Some(Path::new("relative")), Some(&file)).is_none());
    assert!(page::isolated_google(Some(&dir), Some(Path::new("test.json"))).is_none());
    assert_eq!(page::isolated_google(Some(&dir), Some(&file)), Client::from_google_file(input).ok());
    std::fs::write(&file, "not JSON").unwrap();
    assert!(page::isolated_google(Some(&dir), Some(&file)).is_none());
    std::fs::write(&file, vec![b' '; 16 * 1024 + 1]).unwrap();
    assert!(page::isolated_google(Some(&dir), Some(&file)).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_luna_was_built_with_is_a_registration_or_nothing() {
    for (provider, text) in [(Provider::Google, include_str!(concat!(env!("OUT_DIR"), "/google.json"))), (Provider::Microsoft, include_str!(concat!(env!("OUT_DIR"), "/microsoft.txt")))] {
        assert!(text.trim().is_empty() || page::embedded_registration(provider).is_some(), "registration/ has a file for {} that can't be used", provider.name());
    }
}

#[test]
fn a_sign_in_is_kept_alive_as_the_app_it_was_made_with() {
    let google = Fake::new(agreeable(Provider::Google));
    let store = Memory::default();
    let older = Client { id: "older-luna".into(), secret: None };
    store.save(&Saved { client: older, ..kept(Provider::Google, "1") }).unwrap();
    let s = sign_in(Provider::Google, &google, &store, false);
    s.renew();
    s.renew(); // (just renewed)
    let asked = google.asked("/token");
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].form["client_id"].as_str(), asked[0].form["grant_type"].as_str()), ("older-luna", "refresh_token"));
    assert!(matches!(s.state(), State::Connected(_)));
}

#[test]
fn trouble_on_the_way_never_signs_you_out() {
    #[derive(Clone)]
    struct Busy(Memory, Arc<std::sync::atomic::AtomicBool>);
    impl Store for Busy {
        fn load(&self) -> Result<Option<Saved>, String> {
            if self.1.load(std::sync::atomic::Ordering::SeqCst) { Err("in use".into()) } else { self.0.load() }
        }
        fn save(&self, s: &Saved) -> Result<(), String> { self.0.save(s) }
        fn clear(&self) -> Result<(), String> { self.0.clear() }
    }
    let google = Fake::new(agreeable(Provider::Google));
    let store = Busy(Memory::default(), Default::default());
    store.save(&kept(Provider::Google, "1")).unwrap();
    let at = |url: &str| SignIn::new(new_id().unwrap(), Default::default(), Provider::Google, client(), Endpoints::fake(Provider::Google, url), Box::new(store.clone()), None);
    let away = at("http://127.0.0.1:1");
    away.renew();
    assert!(matches!(away.state(), State::Connected(_)), "no internet");
    let s = at(&google.at);
    store.1.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(s.access().unwrap_err(), "in use");
    assert!(matches!(s.state(), State::Connected(_)), "the file was busy");
    store.1.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(s.access().is_ok());
}

#[test]
fn only_a_desktop_setup_file_from_google_is_taken() {
    let id = "1-a.apps.googleusercontent.com";
    let made = Client::from_google_file(&json!({ "installed": { "client_id": id, "client_secret": "s" } }).to_string()).unwrap();
    assert_eq!(made, Client { id: id.into(), secret: Some(Secret("s".into())) });
    assert!(!format!("{made:?}").contains("\"s\""));
    assert!(Client::from_google_file(&json!({ "web": { "client_id": id } }).to_string()).unwrap_err().contains("Desktop app"));
    for bad in ["", "{}", r#"{"installed":{"client_id":"evil.example"}}"#] { assert!(Client::from_google_file(bad).is_err(), "{bad}"); }
}

#[test]
fn a_saved_sign_in_that_cannot_be_read_can_still_be_removed() {
    struct Broken(Memory);
    impl Store for Broken {
        fn load(&self) -> Result<Option<Saved>, String> { Err("damaged".into()) }
        fn save(&self, s: &Saved) -> Result<(), String> { self.0.save(s) }
        fn clear(&self) -> Result<(), String> { self.0.clear() }
    }
    let google = Fake::new(agreeable(Provider::Google));
    let memory = Memory::default();
    memory.save(&kept(Provider::Google, "1")).unwrap();
    let s = SignIn::new(new_id().unwrap(), Default::default(), Provider::Google, client(), Endpoints::fake(Provider::Google, &google.at), Box::new(Broken(memory.clone())), None);
    assert!(s.state() == State::ReconnectRequired && s.access().is_err());
    assert_eq!(s.disconnect(), Ok(false));
    assert!(memory.load().unwrap().is_none());
}

#[test]
fn nothing_is_kept_without_protection_from_agents() {
    if crate::write_scope::guarded() { return; }
    let _env = crate::tests::isolate_config();
    let vault = vault::Vault::new(Provider::Google, &new_id().unwrap()).unwrap();
    assert!(vault.load().is_err());
    assert!(vault.save(&kept(Provider::Google, "1")).is_err());
    for bad in ["", "../../config", "0123456789ABCDEF0123456789ABCDEF"] {
        assert!(vault::Vault::new(Provider::Google, bad).is_err(), "{bad}");
    }
}

/// The mail of a signed-in account, as a widget gets it.
fn read(s: &SignIn, at: &str) -> Result<Vec<crate::google_connections::inbox::Mail>, String> {
    let access = s.access()?;
    let readers = crate::google_connections::inbox::Readers::default();
    readers.connected(s.provider, &s.account().unwrap().id, s.may(), &[("widget".into(), see())]);
    readers.read(s.provider, &s.account().unwrap().id, "widget", &crate::google_connections::inbox::View::default(), &[], &|url: &tauri::Url| mail::get_from(at, s.provider, url, &access),
        &|urls: &[tauri::Url]| urls.iter().map(|url| mail::get_from(at, s.provider, url, &access)).collect())
}

/// One answer, word for word, and what was asked.
fn say_once(answer: String) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    (at, std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let (mut bytes, mut buf) = (vec![], [0u8; 4096]);
        loop {
            let n = stream.read(&mut buf).unwrap();
            bytes.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let done = text.split_once("\r\n\r\n").is_some_and(|(head, body)| body.len() >= header(head, "content-length").and_then(|v| v.parse().ok()).unwrap_or(0));
            if n == 0 || done { let _ = stream.write_all(answer.as_bytes()); return text; }
        }
    }))
}

#[test]
fn several_emails_are_read_in_one_request_each_with_its_own_answer() {
    let access = Secret("access-1".into());
    let url = |id: &str| tauri::Url::parse(&format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{id}?format=metadata")).unwrap();
    let urls: Vec<_> = ["a", "b", "c", "d"].map(url).into();
    let http = |kind: &str, body: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    let part = |n: u32, status: &str, body: &str| format!("--xyz\r\nContent-Type: application/http\r\nContent-ID: <response-m{n}>\r\n\r\nHTTP/1.1 {status}\r\nContent-Type: application/json\r\n\r\n{body}\r\n");
    // in any order; one is gone, one came too fast
    let body = [part(2, "404 Not Found", "{}"), part(0, "200 OK", "{\r\n  \"id\": \"a\",\r\n\r\n  \"snippet\": \"\\n--xyz\\n\"\r\n}"), part(1, "429 Too Many Requests", "{}"), part(3, "200 OK", r#"{"id":"d"}"#), "--xyz--\r\n".into()].concat();
    let (at, asked) = say_once(http("multipart/mixed; boundary=xyz", &body));
    let again = Mutex::new(vec![]);
    let alone = |url: &tauri::Url| { again.lock().unwrap().push(url.path().to_string()); Ok(Some(json!({ "id": "b" }))) };
    let got = mail::get_all_at(&at, Provider::Google, &urls, &access, &alone).unwrap();
    assert_eq!(got.iter().map(|m| m.as_ref().and_then(|m| m["id"].as_str())).collect::<Vec<_>>(), [Some("a"), Some("b"), None, Some("d")]);
    assert_eq!(*again.lock().unwrap(), ["/gmail/v1/users/me/messages/b"]);
    let asked = asked.join().unwrap();
    assert!(asked.starts_with("POST /batch/gmail/v1 HTTP/1.1") && asked.matches("Bearer access-1").count() == 1);
    assert_eq!(asked.matches("GET /gmail/v1/users/me/messages/").count(), 4);
    assert!(!asked.contains("https://gmail"));
    // the sign-in itself isn't taken: said once, without repeating it
    let never = |_: &tauri::Url| -> Result<Option<Value>, String> { panic!("asked again") };
    let (at, _asked) = say_once(http("multipart/mixed; boundary=xyz", &(part(0, "401 Unauthorized", r#"{"error":{"message":"access-1"}}"#) + "--xyz--")));
    let why = mail::get_all_at(&at, Provider::Google, &urls[..1], &access, &never).unwrap_err();
    assert!(why.contains("Sign in again") && !why.contains("access-1"), "{why}");
    // only single emails at Gmail go together
    for bad in ["https://gmail.googleapis.com/gmail/v1/users/me/messages", "https://gmail.googleapis.com/gmail/v1/users/me/messages/send", "https://www.googleapis.com/calendar/v3/users/me/calendarList", "https://example.invalid/gmail/v1/users/me/messages/a"] {
        assert!(mail::get_all_at("http://127.0.0.1:1", Provider::Google, &[tauri::Url::parse(bad).unwrap()], &access, &never).is_err(), "{bad}");
    }
}

#[test]
fn signing_in_reads_the_inbox_with_that_sign_in_and_nothing_else() {
    let google = Fake::new(|a| match a.path.as_str() {
        "/gmail/v1/users/me/messages" => (200, None, json!({ "messages": [{ "id": "m1" }] })),
        "/gmail/v1/users/me/messages/m1" => (200, None, json!({ "internalDate": "1000", "snippet": "FAKE_TEXT",
            "payload": { "headers": [{ "name": "From", "value": "Ann <ann@example.invalid>" }, { "name": "Subject", "value": "Lunch" }] } })),
        _ => agreeable(Provider::Google)(a),
    });
    let s = sign_in(Provider::Google, &google, &Memory::default(), false);
    s.connect(agree).unwrap();
    let mail = read(&s, &google.at).unwrap();
    assert_eq!(mail.len(), 1);
    assert_eq!((mail[0].from.as_str(), mail[0].subject.as_str(), mail[0].at), ("Ann <ann@example.invalid>", "Lunch", 1000));
    let asked: Vec<_> = google.asked.lock().unwrap().iter().filter(|a| a.path.starts_with("/gmail")).cloned().collect();
    assert_eq!(asked.len(), 4, "the list, which ones are unread and starred, and one email");
    for a in &asked {
        assert_eq!(a.bearer.as_deref(), Some("Bearer access-1"));
        assert!(a.form.is_empty() && !a.query.contains_key("q") && !a.query.values().any(|v| v.contains("access-1")));
    }
    // a sign-in is never sent anywhere else, the other provider included: refused before any request
    let access = Secret("access-1".into());
    let outlook = "https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages";
    for (provider, url) in [(Provider::Google, "https://gmail.googleapis.com.example.invalid/gmail/v1/users/me/messages"), (Provider::Google, "http://gmail.googleapis.com/gmail/v1/users/me/messages"),
        (Provider::Google, "https://gmail.googleapis.com/gmail/v1/users/me/settings/filters"), (Provider::Google, "https://gmail.googleapis.com/gmail/v1/users/me/messages/m1/import"),
        (Provider::Google, "https://gmail.googleapis.com/gmail/v1/users/other/messages"), (Provider::Google, "https://x@gmail.googleapis.com/gmail/v1/users/me/messages"),
        (Provider::Google, "https://gmail.googleapis.com:8443/gmail/v1/users/me/messages"), (Provider::Google, outlook),
        (Provider::Google, "https://gmail.googleapis.com/calendar/v3/users/me/calendarList"), (Provider::Google, "https://www.googleapis.com/gmail/v1/users/me/messages"),
        (Provider::Google, "https://www.googleapis.com/calendar/v3/calendars/c1"), (Provider::Google, "https://www.googleapis.com/calendar/v3/calendars/c1/acl"),
        (Provider::Google, "https://tasks.googleapis.com/tasks/v1/users/other/lists"),
        (Provider::Google, "https://tasks.googleapis.com/tasks/v1/lists/L/tasks/T"),
        (Provider::Google, "https://tasks.googleapis.com/tasks/v1/lists/%40default/tasks"),
        (Provider::Google, "https://gmail.googleapis.com/tasks/v1/lists/L/tasks"),
        (Provider::Microsoft, "https://tasks.googleapis.com/tasks/v1/lists/L/tasks"),
        (Provider::Google, "https://www.googleapis.com/calendar/v3/calendars/c1/events/e1"), (Provider::Google, "https://www.googleapis.com/calendar/v3/calendars/c1/events/e1/instances"), (Provider::Microsoft, "https://www.googleapis.com/calendar/v3/users/me/calendarList"),
        (Provider::Microsoft, "https://gmail.googleapis.com/gmail/v1/users/me/messages"), (Provider::Microsoft, "https://graph.microsoft.com/v1.0/me/contacts"),
        (Provider::Microsoft, "https://graph.microsoft.com/v1.0/users/x/mailFolders/inbox/messages"), (Provider::Microsoft, "http://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages")] {
        assert!(mail::get(provider, &tauri::Url::parse(url).unwrap(), &access).unwrap_err().contains("isn't something"), "{url}");
        assert!(mail::change(provider, &tauri::Url::parse(url).unwrap(), &json!({}), &access).unwrap_err().1.contains("isn't something"), "{url}");
    }
    // a big email goes to Gmail whole, with its conversation beside it
    let (kind, body) = mail::upload(&url_text(b"To: a\r\n\r\nhi"), &json!("t1")).unwrap();
    assert_eq!((kind.as_str(), String::from_utf8(body).unwrap().as_str()), ("multipart/related; boundary=luna-upload",
        "--luna-upload\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"threadId\":\"t1\"}\r\n--luna-upload\r\nContent-Type: message/rfc822\r\n\r\nTo: a\r\n\r\nhi\r\n--luna-upload--\r\n"));
    // reading can't change anything, and changing goes to a few addresses
    for (provider, url) in [(Provider::Google, "https://gmail.googleapis.com/gmail/v1/users/me/messages/send"), (Provider::Google, "https://gmail.googleapis.com/gmail/v1/users/me/messages/m1/trash"),
        (Provider::Microsoft, "https://graph.microsoft.com/v1.0/me/sendMail"), (Provider::Microsoft, "https://graph.microsoft.com/v1.0/me/messages/m1/move")] {
        let url = tauri::Url::parse(url).unwrap();
        assert!(mail::get(provider, &url, &access).is_err());
        let there = Fake::new(|a| if a.bearer.as_deref() == Some("Bearer access-1") { (202, None, json!({})) } else { (400, None, json!({})) });
        assert_eq!(mail::change_at(&there.at, provider, &url, &json!({}), &access), Ok(()));
        for (status, says) in [(503, "may have happened"), (404, "isn't there"), (403, "may not do that"), (302, "302")] {
            let no = Fake::new(move |_| (status, None, json!({ "error": { "message": "access-1", "code": "ErrorAccessDenied" } })));
            let (outcome, why) = mail::change_at(&no.at, provider, &url, &json!({}), &access).unwrap_err();
            assert_eq!(outcome, if status == 503 { change::Outcome::Unknown } else { change::Outcome::Failed });
            assert!(why.contains(says) && !why.contains("access-1"), "{why}");
            assert_eq!(no.asked.lock().unwrap().len(), 1, "never tried twice");
        }
        assert!(mail::change_at("http://127.0.0.1:1", provider, &url, &json!({}), &access).unwrap_err().1.contains("nothing happened"));
    }
}

#[test]
fn google_tasks_are_reached_at_their_own_addresses_only() {
    use crate::google_connections::Method::{Delete, Get, Patch, Post};
    let access = Secret("access-1".into());
    let url = |path: &str| tauri::Url::parse(&format!("https://tasks.googleapis.com{path}?x=1")).unwrap();
    let say = json!({ "title": "One" });
    let all: [(&str, &[crate::google_connections::Method]); 8] = [
        ("/tasks/v1/users/@me/lists", &[Get, Post]), ("/tasks/v1/users/@me/lists/L", &[Patch, Delete]),
        ("/tasks/v1/lists/L/tasks", &[Get, Post]), ("/tasks/v1/lists/L/tasks/T", &[Patch, Delete]), ("/tasks/v1/lists/L/tasks/T/move", &[Post]),
        ("/tasks/v1/lists/L/clear", &[]), ("/tasks/v1/lists/@default/tasks", &[]), ("/tasks/v1/users/other/lists", &[]),
    ];
    for (path, takes) in all {
        let google = Fake::new(|_| (200, None, json!({ "items": [] })));
        for method in [Get, Post, Patch, Delete] {
            let ok = if method == Get { mail::get_from(&google.at, Provider::Google, &url(path), &access).is_ok() }
                else { mail::send_at(&google.at, Provider::Google, method, &url(path), (method != Delete).then_some(&say), &access).is_ok() };
            assert_eq!(ok, takes.contains(&method), "{method:?} {path}");
        }
        let asked = google.asked(path);
        assert_eq!(asked.len(), takes.len());
        assert!(asked.iter().all(|a| a.bearer.as_deref() == Some("Bearer access-1")));
        assert!(mail::send(Provider::Microsoft, Post, &url(path), Some(&say), &access).is_err());
    }
    // the other services take no other kinds of request
    let gmail = tauri::Url::parse("https://gmail.googleapis.com/gmail/v1/users/me/messages/m1").unwrap();
    assert!(mail::send(Provider::Google, Delete, &gmail, None, &access).unwrap_err().1.contains("isn't something"));
    // gone, and a change that was never confirmed
    let gone = Fake::new(|_| (404, None, json!({})));
    assert!(mail::send_at(&gone.at, Provider::Google, Delete, &url("/tasks/v1/lists/L/tasks/T"), None, &access).unwrap_err().1.starts_with("That isn't there"));
    let broken = Fake::new(|_| (503, None, json!({})));
    assert_eq!(mail::send_at(&broken.at, Provider::Google, Post, &url("/tasks/v1/lists/L/tasks"), Some(&say), &access).unwrap_err().0, change::Outcome::Unknown);
    assert_eq!(broken.asked("/tasks/v1/lists/L/tasks").len(), 1, "never tried twice");
}

#[test]
fn a_calendar_is_reached_at_its_own_addresses_only() {
    use crate::google_connections::Method::{Delete, Get, Patch, Post};
    let access = Secret("access-1".into());
    let all: [(&str, &[crate::google_connections::Method]); 6] = [
        ("/calendar/v3/users/me/calendarList", &[Get]), ("/calendar/v3/calendars/me%40example.invalid/events", &[Get, Post]),
        ("/calendar/v3/calendars/c/events/e", &[Patch, Delete]), ("/calendar/v3/calendars/c/events/e/move", &[Post]),
        ("/calendar/v3/calendars/c", &[]), ("/calendar/v3/calendars/c/acl", &[]),
    ];
    for (path, takes) in all {
        let url = tauri::Url::parse(&format!("https://www.googleapis.com{path}?x=1")).unwrap();
        let google = Fake::new(|_| (200, None, json!({ "items": [] })));
        for method in [Get, Post, Patch, Delete] {
            let ok = if method == Get { mail::get_from(&google.at, Provider::Google, &url, &access).is_ok() }
                else { mail::send_at(&google.at, Provider::Google, method, &url, None, &access).is_ok() };
            assert_eq!(ok, takes.contains(&method), "{method:?} {path}");
        }
        let asked = google.asked(path);
        assert_eq!(asked.len(), takes.len());
        assert!(asked.iter().all(|a| a.bearer.as_deref() == Some("Bearer access-1")));
    }
    let url = tauri::Url::parse("https://www.googleapis.com/calendar/v3/users/me/calendarList").unwrap();
    let off = Fake::new(|_| (403, None, json!({ "error": { "message": "access-1", "errors": [{ "reason": "accessNotConfigured" }] } })));
    let why = mail::get_from(&off.at, Provider::Google, &url, &access).unwrap_err();
    assert!(why.starts_with("Google Calendar isn't enabled") && !why.contains("access-1"), "{why}");
}

#[test]
fn refusals_are_explained_without_repeating_them() {
    let access = Secret("access-1".into());
    let gmail = tauri::Url::parse("https://gmail.googleapis.com/gmail/v1/users/me/messages").unwrap();
    for (status, reason, says) in [(401, "authError", "Sign in again"), (403, "accessNotConfigured", "This is a Luna setup issue, not a setting in your Google account."), (403, "rateLimitExceeded", "busy"), (302, "", "302")] {
        let google = Fake::new(move |_| (status, None, json!({ "error": { "message": "access-1", "errors": [{ "reason": reason }] } })));
        let why = mail::get_from(&google.at, Provider::Google, &gmail, &access).unwrap_err();
        assert!(why.contains(says) && !why.contains("access-1"), "{why}");
    }
    let google = Fake::new(|_| (404, None, json!({})));
    assert_eq!(mail::get_from(&google.at, Provider::Google, &gmail, &access), Ok(None));
    let outlook = tauri::Url::parse("https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messages").unwrap();
    let none = Fake::new(|_| (404, None, json!({ "error": { "code": "MailboxNotEnabledForRESTAPI", "message": "access-1" } })));
    assert!(mail::get_from(&none.at, Provider::Microsoft, &outlook, &access).unwrap_err().contains("no Outlook mailbox"));
}

/// Microsoft when all is well. It says less about the access, gives a new long-lived token each
/// time, and has no way to end one.
fn microsoft(a: &Asked) -> Answer {
    let tenant = "9188040d-6c67-4c5b-b112-36a304b66dad";
    match (a.path.as_str(), a.form.get("code")) {
        ("/token", code) => {
            let n = code.or(a.form.get("refresh_token")).map(|c| c.rsplit('-').next().unwrap().to_string()).unwrap();
            let mut v = json!({ "access_token": "access-1", "expires_in": 3600, "token_type": "Bearer", "scope": "https://graph.microsoft.com/Mail.ReadBasic openid profile User.Read" });
            let kind = if code.is_some() { "refresh" } else { "renewed" };
            v["refresh_token"] = format!("{kind}-{n}").into();
            let who = json!({ "iss": format!("https://login.microsoftonline.com/{tenant}/v2.0"), "tid": tenant, "aud": "luna-test", "sub": person(&n).id, "preferred_username": person(&n).email });
            if code.is_some() { v["id_token"] = format!("e30.{}.sig", url_text(who.to_string().as_bytes())).into(); }
            (200, None, v)
        }
        ("/v1.0/me/mailFolders/inbox/messages", _) => (200, None, json!({ "value": [{ "subject": "Notes", "receivedDateTime": "2026-12-31T01:00:00Z", "from": { "emailAddress": { "name": "Sam", "address": "sam@example.invalid" } } }] })),
        _ => (404, None, json!({})),
    }
}

#[test]
fn microsoft_signs_in_reads_and_stays_signed_in() {
    let (at, store) = (Fake::new(microsoft), Memory::default());
    let s = sign_in(Provider::Microsoft, &at, &store, false);
    s.connect(|url| {
        let q = query(url);
        assert!(q["redirect_uri"].starts_with("http://localhost:") && q["scope"].contains("https://graph.microsoft.com/Mail.ReadBasic") && q["scope"].contains("offline_access"));
        assert_eq!((q["response_mode"].as_str(), q["prompt"].as_str(), q["code_challenge_method"].as_str()), ("query", "select_account", "S256"));
        let state = q["state"].clone();
        let here = q["redirect_uri"].replace("localhost", "127.0.0.1");
        std::thread::spawn(move || visit(&here, &format!("/?code=code-1&state={state}&session_state=x")));
        Ok(())
    }).unwrap();
    assert_eq!(s.account().unwrap(), Account { id: format!("9188040d-6c67-4c5b-b112-36a304b66dad.{}", person("1").id), email: person("1").email });
    let mail = read(&s, &at.at).unwrap();
    assert_eq!((mail[0].from.as_str(), mail[0].subject.as_str()), ("Sam <sam@example.invalid>", "Notes"));
    // the next start: renewed, and the new long-lived one is kept for the time after
    let s = sign_in(Provider::Microsoft, &at, &store, false);
    s.access().unwrap();
    assert_eq!(store.load().unwrap().unwrap().refresh, Some(Secret("renewed-1".into())));
    assert_eq!(at.asked("/token").last().unwrap().form["refresh_token"], "refresh-1");
    // it leaves here at once; Microsoft can't be told, and that's said
    assert_eq!(s.disconnect(), Ok(false));
    assert!(store.load().unwrap().is_none() && at.asked("/revoke").is_empty() && s.access().is_err());
}

#[test]
fn microsofts_answer_must_be_for_luna_from_microsoft_and_no_more_than_asked() {
    let changed = |change: fn(&mut Value)| Fake::new(move |a| {
        let (status, nonce, mut v) = microsoft(a);
        if a.path == "/token" { change(&mut v); }
        (status, nonce, v)
    });
    let changes: [(fn(&mut Value), &str); 5] = [
        (|v: &mut Value| v["scope"] = "openid Mail.ReadBasic Files.Read".into(), "exactly the access"),
        (|v: &mut Value| v["scope"] = "openid profile".into(), "exactly the access"),
        (|v: &mut Value| v["id_token"] = Value::Null, "which account"),
        (|v: &mut Value| v["id_token"] = format!("e30.{}.sig", url_text(br#"{"iss":"https://login.microsoftonline.com/other/v2.0","tid":"t","aud":"luna-test","sub":"1","preferred_username":"a@example.invalid"}"#)).into(), "which account"),
        (|v: &mut Value| v["id_token"] = format!("e30.{}.sig", url_text(br#"{"iss":"https://login.microsoftonline.com/t/v2.0","tid":"t","aud":"another-app","sub":"1","preferred_username":"a@example.invalid"}"#)).into(), "which account"),
    ];
    for (change, says) in changes {
        let (at, store) = (changed(change), Memory::default());
        let s = sign_in(Provider::Microsoft, &at, &store, false);
        let why = s.connect(|url| {
            let q = query(url);
            let here = q["redirect_uri"].replace("localhost", "127.0.0.1");
            std::thread::spawn(move || visit(&here, &format!("/?code=code-1&state={}", q["state"])));
            Ok(())
        }).unwrap_err();
        assert!(why.contains(says), "{why}");
        assert!(store.load().unwrap().is_none());
    }
}

#[test]
fn the_same_address_at_both_providers_is_two_accounts() {
    let (google, other) = (Fake::new(agreeable(Provider::Google)), Fake::new(microsoft));
    let claims = Arc::new(Claims::default());
    let a = beside(&claims, Provider::Google, &google, &Memory::default(), false);
    let b = beside(&claims, Provider::Microsoft, &other, &Memory::default(), false);
    a.connect(agree).unwrap();
    b.connect(|url| {
        let q = query(url);
        std::thread::spawn(move || visit(&q["redirect_uri"].replace("localhost", "127.0.0.1"), &format!("/?code=code-1&state={}", q["state"])));
        Ok(())
    }).unwrap();
    assert_eq!(a.account().unwrap().email, b.account().unwrap().email);
    b.disconnect().unwrap();
    assert!(a.connection_kept());
}

#[test]
fn a_microsoft_app_is_named_by_its_id_only() {
    let made = Client::from_microsoft_id(" 12345678-ABCD-1234-1234-123456789abc\n").unwrap();
    assert_eq!(made, Client { id: "12345678-abcd-1234-1234-123456789abc".into(), secret: None });
    for bad in ["", "luna", "12345678-abcd-1234-1234-123456789ab", "12345678-abcd-1234-1234-123456789abg", "12345678abcd12341234123456789abc", "https://12345678-abcd-1234-1234-123456789abc"] {
        assert!(Client::from_microsoft_id(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_choice_for_a_widget_holds_for_its_code_and_account_only() {
    use widgets::{chosen, Asking};
    let who = |target: &str, code: &str| Asking { kind: "mail".into(), target: target.into(), code: code.into(), may: see() };
    let list = |g: &[widgets::Grant]| g.iter().map(|g| format!("{} {} {}", g.target, g.code, g.connection)).collect::<Vec<_>>();
    let mut now = chosen(&[], &who("A", "1"), "home");
    now = chosen(&now, &who("A", "1"), "work");
    now = chosen(&now, &who("A", "1"), "work"); // twice is once
    now = chosen(&now, &who("B", "1"), "home");
    assert_eq!(list(&now), ["A 1 home", "A 1 work", "B 1 home"]);
    let one = chosen(&now, &Asking { may: May::default(), ..who("A", "1") }, "home");
    assert_eq!(list(&one), ["A 1 work", "B 1 home"]);
    // its part can change, for that account only
    let more = chosen(&now, &Asking { may: May::of(&[Can::MailSee, Can::MailSend]), ..who("A", "1") }, "home");
    assert_eq!(more.iter().map(|g| (g.connection.as_str(), g.may.has(Can::MailSend))).collect::<Vec<_>>(), [("work", false), ("home", false), ("home", true)]);
    // the calendar you chose stays while it may see one, and never moves to other code or accounts
    let calendar = crate::google_connections::agenda::Calendar { id: "c1".into(), title: "Mine".into() };
    let sees = |some: &[Can], code: &str| Asking { may: May::of(some), ..who("C", code) };
    let mut with = chosen(&now, &sees(&[Can::CalendarSee], "1"), "home");
    with.last_mut().unwrap().calendars = vec![calendar.clone()];
    let of = |g: &[widgets::Grant]| g.iter().filter(|g| g.target == "C").map(|g| (g.connection.clone(), g.calendars.first().cloned())).collect::<Vec<_>>();
    assert_eq!(of(&chosen(&with, &sees(&[Can::CalendarSee, Can::MailSee], "1"), "home")), [("home".to_string(), Some(calendar.clone()))]);
    assert_eq!(of(&chosen(&with, &sees(&[Can::MailSee], "1"), "home")), [("home".to_string(), None)]);
    assert_eq!(of(&chosen(&with, &sees(&[Can::CalendarSee], "2"), "home")), [("home".to_string(), None)]);
    assert_eq!(of(&chosen(&with, &sees(&[Can::CalendarSee], "1"), "work")), [("home".to_string(), Some(calendar.clone())), ("work".to_string(), None)]);
    // what an earlier Luna saved has no calendar in it
    let saved = serde_json::to_string(&with).unwrap();
    assert_eq!(serde_json::from_str::<Vec<widgets::Grant>>(&saved).unwrap(), with);
    assert!(saved.matches("\"calendars\"").count() == 1 && serde_json::from_str::<Vec<widgets::Grant>>(&serde_json::to_string(&now).unwrap()).unwrap() == now);
    // its code changed: what was chosen for the old one is over, for that widget only
    assert_eq!(list(&chosen(&now, &who("A", "2"), "work")), ["B 1 home", "A 2 work"]);
}

/// The real file, its permissions and Windows' encryption, with made-up secrets.
#[cfg(windows)]
#[test]
fn a_saved_sign_in_is_closed_to_agents_and_each_is_removed_alone() {
    let _env = crate::tests::isolate_config();
    let before = std::env::var_os("LUNA_ISOLATED_PROFILE");
    let dir = std::env::temp_dir().join(format!("luna-vault-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("LUNA_ISOLATED_PROFILE", &dir);
    let (home, work) = (new_id().unwrap(), new_id().unwrap());
    let vault = vault::Vault::new(Provider::Google, &home).unwrap();
    assert_eq!(vault.load(), Ok(None));
    assert_eq!(vault::Vault::list(), Ok(vec![]));
    let saved = Saved { refresh: Some(Secret("made-up-secret".into())), ..kept(Provider::Google, "1") };
    vault.save(&saved).unwrap();
    vault.save(&saved).unwrap(); // (over an earlier one)
    assert_eq!(vault.load(), Ok(Some(saved)));
    let (file, ordinary) = (dir.join(format!("accounts/google-{home}.bin")), dir.join("ordinary"));
    std::fs::write(&ordinary, "x").unwrap();
    assert!(!std::fs::read(&file).unwrap().windows(14).any(|w| w == b"made-up-secret"), "it must be encrypted");
    let (secret, open) = crate::write_scope::as_agent(|| (std::fs::read(&file).map_err(|e| e.kind()), std::fs::read(&ordinary).is_ok()));
    assert_eq!(secret, Err(std::io::ErrorKind::PermissionDenied), "an agent could read it");
    assert!(open, "the check must tell the two files apart");
    // one connection's file is no use as another's
    let second = vault::Vault::new(Provider::Google, &work).unwrap();
    std::fs::copy(&file, dir.join(format!("accounts/google-{work}.bin"))).unwrap();
    assert!(second.load().is_err());
    second.clear().unwrap();
    let ended = Saved { refresh: None, ..kept(Provider::Google, "2") };
    second.save(&ended).unwrap();
    assert_eq!(vault::Vault::list().unwrap().len(), 2);
    vault.clear().unwrap();
    assert_eq!((vault.load(), second.load()), (Ok(None), Ok(Some(ended))));
    assert_eq!(vault::Vault::list(), Ok(vec![(Provider::Google, work)]));
    // A restarted app can distinguish provider acceptance from an interrupted send,
    // and its agents can't read the outcome file. It isn't listed as an account.
    let mark = url_text(&sha256(b"synthetic email"));
    let journal = widgets::record(&mark).unwrap();
    journal.write(b"pending").unwrap();
    let state = |want: &[u8]| {
        let saved = journal.read().unwrap().unwrap();
        assert_eq!(saved.as_slice(), want);
        change::Changes::default().restore(&mark, Some(&saved)).unwrap()
    };
    assert_eq!(state(b"pending"), change::State::Unknown);
    journal.write(b"applied").unwrap();
    assert_eq!(state(b"applied"), change::State::Applied);
    let file = dir.join(format!("accounts/send-{mark}.bin"));
    assert_eq!(crate::write_scope::as_agent(|| std::fs::read(file).map_err(|e| e.kind())), Err(std::io::ErrorKind::PermissionDenied));
    assert_eq!(vault::Vault::list().unwrap().len(), 1);
    match before { Some(v) => std::env::set_var("LUNA_ISOLATED_PROFILE", v), None => std::env::remove_var("LUNA_ISOLATED_PROFILE") }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Makes a key in this computer's security chip and removes it: only when asked for.
#[cfg(windows)]
#[test]
#[ignore = "uses the security chip"]
fn the_chip_signs_and_keeps_its_key() {
    use proof::Signer;
    let name = format!("Luna test {}", std::process::id());
    let chip = proof::Chip::open(&name).unwrap();
    let hash = sha256(b"hello");
    let signature = chip.sign(&hash).unwrap();
    let again = proof::Chip::open(&name).unwrap();
    let (same, good) = (again.public() == chip.public(), again.signed(&hash, &signature) && !again.signed(&sha256(b"other"), &signature));
    drop(again);
    chip.delete();
    assert!(same && good);
}
