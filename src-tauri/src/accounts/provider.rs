//! Google and Microsoft: their sign-in addresses, what Luna asks each for, and nothing else.
//! Reads of your mail go through mail.rs.
use super::{proof, sha256, url_text, Account, Secret};
use super::permissions::{known, May};
use std::io::Read;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Provider {
    Google,
    Microsoft,
}

const GOOGLE_ADDRESS: &str = "https://www.googleapis.com/auth/userinfo.email";
const GRAPH: &str = "https://graph.microsoft.com/";

impl Provider {
    pub(crate) const ALL: [Self; 2] = [Self::Google, Self::Microsoft];
    pub(crate) fn id(self) -> &'static str {
        match self { Self::Google => "google", Self::Microsoft => "microsoft" }
    }
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
    pub(crate) fn name(self) -> &'static str {
        match self { Self::Google => "Google", Self::Microsoft => "Microsoft" }
    }
    /// To know who you are, and to stay signed in. Asked for always.
    fn who(self) -> &'static [&'static str] {
        match self {
            Self::Google => &["openid", GOOGLE_ADDRESS],
            Self::Microsoft => &["openid", "profile", "email", "offline_access"],
        }
    }
    /// Put before its own rights when asking for them.
    fn root(self) -> &'static str {
        match self { Self::Google => "", Self::Microsoft => GRAPH }
    }
    /// What Luna asks for: who you are, and the least that covers what you allow (permissions.rs).
    pub(super) fn scopes(self, may: May) -> String {
        let mut all: Vec<String> = self.who().iter().map(|s| s.to_string()).collect();
        all.extend(may.rights(self).iter().map(|right| format!("{}{right}", self.root())));
        all.join(" ")
    }
    /// What a sign-in with these rights could be used for. Luna does only what you allow of it.
    /// None: there is something in it Luna never asks for, or it doesn't say who you are.
    pub(super) fn holds(self, given: &[String]) -> Option<May> {
        let given: Vec<&str> = given.iter().map(|s| s.strip_prefix(self.root()).unwrap_or(s)).collect();
        // Microsoft lists only some of these, and may add the right to read your own name.
        let who = self == Self::Microsoft || self.who().iter().all(|s| given.contains(s));
        let extra = |s: &str| self == Self::Microsoft && s == "User.Read";
        (who && given.iter().all(|s| self.who().contains(s) || known(self, s) || extra(s))).then(|| May::from_rights(self, &given))
    }
    pub(super) fn covers(self, given: &[String], may: May) -> bool {
        self.holds(given).is_some_and(|all| may.within(all))
    }
    /// Is this what Luna just asked for? Less means something was unticked; more would be access
    /// nobody agreed to here. (Microsoft always lists what you agreed to before as well.)
    pub(super) fn accepts(self, given: &[String], may: May) -> bool {
        let asked = self.scopes(may);
        self.covers(given, may) && (self == Self::Microsoft || given.iter().all(|s| asked.split(' ').any(|a| a == s)))
    }
    /// Can Luna end a sign-in at the provider itself? Microsoft leaves that to your account page.
    fn ends_sign_ins(self) -> bool { self == Self::Google }
    /// How this computer is written in the address to come back to (as each one registers it).
    pub(super) fn this_computer(self) -> &'static str {
        match self { Self::Google => "127.0.0.1", Self::Microsoft => "localhost" }
    }
}

/// Which app is asking: Luna, as registered with the provider. A desktop app's "client secret" is
/// no secret to Google either, but it still stays out of logs. Microsoft gives desktop apps none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Client {
    pub(super) id: String,
    pub(super) secret: Option<Secret>,
}

impl Client {
    /// From the file Google offers when you make a "Desktop app" client.
    pub(super) fn from_google_file(text: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "That isn't a setup file from Google.")?;
        if v["web"].is_object() {
            return Err("That setup file is for a website. In Google, choose Desktop app instead.".into());
        }
        let text = |k: &str| v["installed"][k].as_str().filter(|s| !s.is_empty() && s.len() <= 300 && s.bytes().all(|b| b.is_ascii_graphic()));
        let id = text("client_id").filter(|id| id.ends_with(".apps.googleusercontent.com")).ok_or("That isn't a setup file from Google.")?;
        Ok(Self { id: id.into(), secret: text("client_secret").map(|s| Secret(s.into())) })
    }
    /// The Application (client) ID on the app's page at Microsoft.
    pub(super) fn from_microsoft_id(text: &str) -> Result<Self, String> {
        let id = text.trim().to_ascii_lowercase();
        let parts: Vec<_> = id.split('-').map(str::len).collect();
        if parts != [8, 4, 4, 4, 12] || !id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()) {
            return Err("That isn't an Application (client) ID. It looks like 12345678-1234-1234-1234-123456789abc.".into());
        }
        Ok(Self { id, secret: None })
    }
}

/// One visit to the browser.
pub(super) struct Asks<'a> {
    pub(super) may: May,
    /// The account it's for. None: you choose one there.
    pub(super) again: Option<&'a Account>,
    /// You're signed in, and allow something more.
    pub(super) more: bool,
}

pub(super) struct Endpoints {
    provider: Provider,
    consent: String,
    token: String,
    revoke: String,
}

pub(super) struct Tokens {
    pub(super) access: Secret,
    pub(super) lasts: Duration,
    pub(super) refresh: Option<Secret>,
    pub(super) scopes: Vec<String>,
    pub(super) account: Option<Account>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// The saved sign-in isn't taken any more.
    SignInEnded,
    /// The provider's own short name for what was wrong.
    Because(String),
    Unreachable,
    Unclear,
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SignInEnded => f.write_str("This sign-in has ended. Sign in again."),
            Self::Because(why) => write!(f, "The sign-in was refused ({why})."),
            Self::Unreachable => f.write_str("Couldn't reach the sign-in page. Check your internet connection."),
            Self::Unclear => f.write_str("The answer to the sign-in wasn't what Luna expected."),
        }
    }
}

impl Endpoints {
    pub(super) fn real(provider: Provider) -> Self {
        let (consent, token, revoke) = match provider {
            Provider::Google => ("https://accounts.google.com/o/oauth2/v2/auth", "https://oauth2.googleapis.com/token", "https://oauth2.googleapis.com/revoke"),
            Provider::Microsoft => ("https://login.microsoftonline.com/common/oauth2/v2.0/authorize", "https://login.microsoftonline.com/common/oauth2/v2.0/token", ""),
        };
        Self { provider, consent: consent.into(), token: token.into(), revoke: revoke.into() }
    }
    #[cfg(test)]
    pub(super) fn fake(provider: Provider, at: &str) -> Self {
        Self { provider, consent: format!("{at}/consent"), token: format!("{at}/token"), revoke: format!("{at}/revoke") }
    }

    pub(super) fn consent_page(&self, client: &Client, redirect: &str, state: &str, verifier: &Secret, asks: Asks<'_>) -> String {
        let mut url = tauri::Url::parse(&self.consent).expect("a fixed address");
        url.query_pairs_mut()
            .append_pair("client_id", &client.id)
            .append_pair("redirect_uri", redirect)
            .append_pair("response_type", "code")
            .append_pair("scope", &self.provider.scopes(asks.may))
            .append_pair("state", state)
            .append_pair("code_challenge", &url_text(&sha256(verifier.0.as_bytes())))
            .append_pair("code_challenge_method", "S256");
        // A new connection always asks which account; an existing one suggests its own.
        let prompt = match (self.provider, asks.again) {
            (Provider::Google, None) => "select_account consent",
            (Provider::Google, Some(_)) => "consent",
            (Provider::Microsoft, None) => "select_account",
            (Provider::Microsoft, Some(_)) if asks.more => "consent",
            (Provider::Microsoft, Some(_)) => "login",
        };
        url.query_pairs_mut().append_pair("prompt", prompt);
        if let Some(a) = asks.again { url.query_pairs_mut().append_pair("login_hint", &a.email); }
        match self.provider {
            // (no include_granted_scopes: this sign-in never carries another's access)
            Provider::Google => { url.query_pairs_mut().append_pair("access_type", "offline"); }
            Provider::Microsoft => { url.query_pairs_mut().append_pair("response_mode", "query"); }
        }
        url.into()
    }

    pub(super) fn exchange(&self, client: &Client, signer: Option<&dyn proof::Signer>, code: &Secret, verifier: &Secret, redirect: &str) -> Result<Tokens, Refused> {
        let id = url_text(&sha256(code.0.as_bytes()));
        self.tokens(client, signer, Some(id), &[("grant_type", "authorization_code"), ("code", &code.0), ("code_verifier", &verifier.0), ("redirect_uri", redirect)])
    }

    pub(super) fn refresh(&self, client: &Client, signer: Option<&dyn proof::Signer>, refresh: &Secret) -> Result<Tokens, Refused> {
        self.tokens(client, signer, None, &[("grant_type", "refresh_token"), ("refresh_token", &refresh.0)])
    }

    /// Ok(false): this provider has no such thing, so it still lists Luna on your account page.
    pub(super) fn revoke(&self, token: &Secret) -> Result<bool, Refused> {
        if !self.provider.ends_sign_ins() { return Ok(false); }
        match post(&self.revoke, None, &[("token", &token.0)])? {
            (200, ..) => Ok(true),
            (_, _, body) => Err(why(&body)),
        }
    }

    /// `proof_id`: what the proof must be named after; None: anything unique.
    fn tokens(&self, client: &Client, signer: Option<&dyn proof::Signer>, proof_id: Option<String>, ask: &[(&str, &str)]) -> Result<Tokens, Refused> {
        let mut form = vec![("client_id", client.id.as_str())];
        form.extend(client.secret.as_ref().map(|s| ("client_secret", s.0.as_str())));
        form.extend_from_slice(ask);
        let mut nonce: Option<String> = None;
        loop {
            let proof = match signer {
                Some(s) => {
                    let id = match &proof_id { Some(id) => id.clone(), None => super::random().map_err(|_| Refused::Unclear)? };
                    Some(proof::make(s, &self.token, &id, nonce.as_deref()).map_err(|_| Refused::Because("no proof from this computer".into()))?)
                }
                None => None,
            };
            let (status, fresh, body) = post(&self.token, proof.as_deref(), &form)?;
            if status == 200 {
                return self.read(&body, &client.id).ok_or(Refused::Unclear);
            }
            let why = why(&body);
            // Google hands out a number to put in the proof, once
            if signer.is_some() && nonce.is_none() && fresh.is_some() && why == Refused::Because("use_dpop_nonce".into()) {
                nonce = fresh;
                continue;
            }
            return Err(why);
        }
    }

    fn read(&self, body: &serde_json::Value, client: &str) -> Option<Tokens> {
        let text = |k: &str| body[k].as_str().filter(|s| !s.is_empty() && s.len() <= 16 * 1024 && s.bytes().all(|b| b.is_ascii_graphic()));
        if !body["token_type"].as_str()?.eq_ignore_ascii_case("bearer") {
            return None;
        }
        Some(Tokens {
            access: Secret(text("access_token")?.into()),
            lasts: Duration::from_secs(body["expires_in"].as_u64()?.min(24 * 3600)),
            refresh: text("refresh_token").map(|s| Secret(s.into())),
            scopes: body["scope"].as_str()?.split_whitespace().map(str::to_string).collect(),
            account: body["id_token"].as_str().and_then(|t| self.whose(t, client)),
        })
    }

    /// Whose sign-in it is. It came straight from the provider over HTTPS, so its signature
    /// needn't be checked (OpenID Connect Core 3.1.3.7); who made it, and for Luna, still is.
    fn whose(&self, token: &str, client: &str) -> Option<Account> {
        let middle = token.split('.').nth(1)?;
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, middle).ok()?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty() && s.len() <= 320 && !s.chars().any(|c| c.is_control() || c.is_whitespace()));
        if text("aud")? != client { return None; }
        let from = text("iss")?;
        match self.provider {
            Provider::Google => matches!(from, "https://accounts.google.com" | "accounts.google.com")
                .then(|| Some(Account { id: text("sub")?.into(), email: text("email")?.into() }))?,
            // (a person's number is only their own within their organization, `tid`)
            Provider::Microsoft => {
                let tenant = text("tid")?;
                (from == format!("https://login.microsoftonline.com/{tenant}/v2.0"))
                    .then(|| Some(Account { id: format!("{tenant}.{}", text("sub")?), email: text("preferred_username").or(text("email"))?.into() }))?
            }
        }
    }
}

/// Only the provider's short code: its longer text could repeat what was sent.
fn why(body: &serde_json::Value) -> Refused {
    match body["error"].as_str() {
        Some("invalid_grant" | "interaction_required") => Refused::SignInEnded,
        Some(e) if e.len() <= 40 && e.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') => Refused::Because(e.into()),
        _ => Refused::Unclear,
    }
}

type Reply = (u16, Option<String>, serde_json::Value);

fn post(url: &str, proof: Option<&str>, form: &[(&str, &str)]) -> Result<Reply, Refused> {
    let agent = ureq::AgentBuilder::new().try_proxy_from_env(!cfg!(test)).redirects(0).timeout(Duration::from_secs(15)).build();
    let mut request = agent.post(url);
    if let Some(proof) = proof {
        request = request.set("DPoP", proof);
    }
    let response = match request.send_form(form) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(Refused::Unreachable), // (its text can hold the address asked for)
    };
    let (status, nonce) = (response.status(), response.header("DPoP-Nonce").map(str::to_string));
    let mut body = Vec::new();
    response.into_reader().take(64 * 1024).read_to_end(&mut body).map_err(|_| Refused::Unreachable)?;
    Ok((status, nonce, serde_json::from_slice(&body).unwrap_or_default()))
}
