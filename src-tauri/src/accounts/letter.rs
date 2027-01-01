//! One email: taken apart to show it as plain text, and put together to send it. What comes in
//! is someone else's words, so nothing of it stays but text and where an answer goes.
use super::Provider;
use crate::google_connections::{inbox::Act, valid_segment};
use crate::util::plain_text;
use serde_json::{json, Value};

type R<T> = Result<T, String>;
/// The longest text shown or sent (characters).
const LONGEST: usize = 100_000;

pub(super) struct Opened {
    pub(super) text: String,
    /// Luna doesn't open files that came with it, but says there are some.
    pub(super) files: bool,
    pub(super) back: Back,
}

/// Where an answer to an email goes, and what ties the two together.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Back {
    /// Usually one; an Outlook answer goes to every one of these.
    pub(super) to: Vec<String>,
    pub(super) subject: String,
    message: String,
    earlier: String,
    thread: String,
}

/// An email you wrote.
pub(super) struct Letter<'a> {
    pub(super) to: &'a str,
    pub(super) subject: &'a str,
    pub(super) text: &'a str,
    /// The email it answers, by its id. It goes to where that one says, whatever `to` holds.
    pub(super) answers: Option<(&'a str, &'a Back)>,
}

pub(super) fn opened(provider: Provider, message: &Value) -> Opened {
    match provider {
        Provider::Google => from_gmail(message),
        Provider::Microsoft => from_outlook(message),
    }
}

fn from_gmail(message: &Value) -> Opened {
    let body = &message["payload"];
    let header = |name: &str| {
        body["headers"].as_array().into_iter().flatten()
            .find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
            .and_then(|h| h["value"].as_str()).unwrap_or("")
    };
    let text = part(body, "text/plain", 0).map(|t| readable(&t))
        .or_else(|| part(body, "text/html", 0).map(|t| readable(&from_html(&t)))).unwrap_or_default();
    let message_id = ids(header("Message-ID"), 1);
    let earlier = [ids(header("References"), 20), message_id.clone()].join(" ").trim().to_string();
    let to = address(header("Reply-To")).or_else(|| address(header("From"))).into_iter().collect();
    let thread = message["threadId"].as_str().filter(|t| valid_segment(t)).unwrap_or("").to_string();
    Opened { text, files: has_files(body, 0), back: Back { to, subject: again(header("Subject")), message: message_id, earlier, thread } }
}

fn from_outlook(message: &Value) -> Opened {
    let body = message["body"]["content"].as_str().unwrap_or("");
    let html = message["body"]["contentType"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("html"));
    let who = |v: &Value| v["emailAddress"]["address"].as_str().and_then(address);
    let to = match message["replyTo"].as_array().filter(|all| !all.is_empty()) {
        // (one Luna can't show you as it is: then there is no answering it here)
        Some(all) => all.iter().map(who).collect::<Option<Vec<_>>>().unwrap_or_default(),
        None => who(&message["from"]).into_iter().collect(),
    };
    Opened {
        text: readable(&if html { from_html(body) } else { body.to_string() }),
        files: message["hasAttachments"].as_bool().unwrap_or(false),
        back: Back { to, subject: again(message["subject"].as_str().unwrap_or("")), ..Back::default() },
    }
}

/// A letter ready to go: what Luna shows you, and exactly what the provider is asked for then.
#[derive(Debug)]
pub(super) struct Ready {
    pub(super) to: Vec<String>,
    pub(super) subject: String,
    answers: Option<String>,
    ask: Value,
}

impl Ready {
    pub(super) fn act(&self) -> Act<'_> { Act::Send { answers: self.answers.as_deref(), letter: &self.ask } }
    /// The same for the same letter to the same people, and for no other.
    pub(super) fn mark(&self, connection: &str) -> String {
        super::url_text(&super::sha256(format!("{connection}\n{:?}\n{:?}\n{}", self.answers, self.to, self.ask).as_bytes()))
    }
}

/// Nothing is asked of the provider here.
pub(super) fn ready(provider: Provider, letter: &Letter<'_>) -> R<Ready> {
    let to = match letter.answers {
        Some((_, back)) if back.to.is_empty() => return Err("This email doesn't say where an answer goes.".into()),
        Some((_, back)) => back.to.clone(),
        None => recipients(letter.to)?,
    };
    if letter.text.trim().is_empty() { return Err("Write something first.".into()); }
    if letter.text.chars().count() > LONGEST { return Err("That's too long for one email.".into()); }
    let subject = match letter.answers {
        Some((_, back)) => back.subject.clone(),
        None => plain_text(letter.subject, 250),
    };
    if provider == Provider::Microsoft {
        let body = json!({ "contentType": "Text", "content": letter.text });
        return Ok(match letter.answers {
            // (Outlook addresses an answer itself, to the same people)
            Some((id, _)) => Ready { to, subject, answers: Some(id.to_string()), ask: json!({ "message": { "body": body } }) },
            None => {
                let list: Vec<_> = to.iter().map(|a| json!({ "emailAddress": { "address": a } })).collect();
                let ask = json!({ "message": { "subject": subject, "body": body, "toRecipients": list } });
                Ready { to, subject, answers: None, ask }
            }
        });
    }
    let mut head = format!("To: {}\r\nSubject: {}\r\n", to.join(",\r\n "), header_text(&subject));
    let mut ask = json!({});
    if let Some((_, back)) = letter.answers {
        if !back.message.is_empty() {
            head += &format!("In-Reply-To: {}\r\nReferences: {}\r\n", back.message, back.earlier.replace(' ', "\r\n "));
        }
        if !back.thread.is_empty() { ask["threadId"] = back.thread.clone().into(); }
    }
    head += "MIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n";
    let text = letter.text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    let coded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, text);
    for line in coded.as_bytes().chunks(76) {
        head.extend(line.iter().map(|&b| char::from(b)));
        head += "\r\n";
    }
    ask["raw"] = super::url_text(head.as_bytes()).into();
    Ok(Ready { to, subject, answers: None, ask })
}

/// "ann@example.com, bob@example.com", checked one by one.
fn recipients(text: &str) -> R<Vec<String>> {
    let mut all: Vec<String> = vec![];
    for one in text.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let good = address(one).ok_or_else(|| format!("“{}” isn't an email address.", plain_text(one, 80)))?;
        if !all.contains(&good) { all.push(good); }
    }
    if all.is_empty() { return Err("Who is it for? Fill in an email address.".into()); }
    if all.len() > 20 { return Err("That's more than 20 addresses.".into()); }
    Ok(all)
}

/// The address in "Ann <ann@example.com>" or "ann@example.com". Only ordinary ones: nothing that
/// could be read as more than one address, or as another line of the email.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let bare = match text.rsplit_once('<') {
        Some((_, rest)) => rest.split_once('>')?.0,
        None => text,
    }.trim();
    let (name, host) = bare.split_once('@')?;
    let good = !name.is_empty() && !host.is_empty() && bare.len() <= 254
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b))
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
    good.then(|| bare.to_string())
}

/// "Re: " once.
fn again(subject: &str) -> String {
    let subject = plain_text(subject, 240);
    if subject.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("re:")) { subject } else { format!("Re: {subject}") }
}

/// Message ids as they are written in an email, and nothing else that came with them.
fn ids(text: &str, most: usize) -> String {
    let all: Vec<&str> = text.split_whitespace()
        .filter(|id| id.len() <= 250 && id.len() > 2 && id.starts_with('<') && id.ends_with('>') && id[1..id.len() - 1].bytes().all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>'))
        .collect();
    all[all.len().saturating_sub(most)..].join(" ")
}

/// A header holds only ASCII, in short pieces (RFC 2047).
fn header_text(text: &str) -> String {
    if text.len() <= 60 && text.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) && !text.contains("=?") { return text.into(); }
    let mut pieces = vec![String::new()];
    for c in text.chars() {
        if pieces.last().is_some_and(|p| p.len() + c.len_utf8() > 39) { pieces.push(String::new()); }
        if let Some(last) = pieces.last_mut() { last.push(c); }
    }
    let coded: Vec<_> = pieces.iter().map(|p| format!("=?UTF-8?B?{}?=", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, p))).collect();
    coded.join("\r\n ")
}

/// The first part of this type that isn't a file.
fn part(p: &Value, kind: &str, depth: u8) -> Option<String> {
    if depth > 12 || p["filename"].as_str().is_some_and(|f| !f.is_empty()) { return None; }
    if p["mimeType"].as_str().is_some_and(|m| m.eq_ignore_ascii_case(kind)) {
        let coded = p["body"]["data"].as_str()?.trim_end_matches('=');
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, coded).ok()?;
        return Some(String::from_utf8_lossy(&bytes).into_owned()).filter(|t| !t.trim().is_empty());
    }
    p["parts"].as_array().into_iter().flatten().find_map(|p| part(p, kind, depth + 1))
}

fn has_files(p: &Value, depth: u8) -> bool {
    depth <= 12 && (p["filename"].as_str().is_some_and(|f| !f.is_empty())
        || p["parts"].as_array().into_iter().flatten().any(|p| has_files(p, depth + 1)))
}

/// Text over several lines, with nothing in it that makes it read differently from how it's written.
fn readable(text: &str) -> String {
    let (mut out, mut empty) = (String::new(), 0);
    for line in text.replace("\r\n", "\n").replace('\r', "\n").chars().take(LONGEST).collect::<String>().split('\n') {
        let line: String = line.chars().filter(|c| !matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
            .map(|c| if c.is_control() { ' ' } else { c }).collect();
        let line = line.trim_end();
        empty = if line.trim().is_empty() { empty + 1 } else { 0 };
        if empty > 1 { continue; }
        out += line;
        out.push('\n');
    }
    out.trim().to_string()
}

/// The words of a web page, without its pictures, links and styles. It is never drawn as one.
fn from_html(html: &str) -> String {
    let small = html.to_ascii_lowercase(); // (as long as `html`, byte for byte)
    let (mut out, mut at) = (String::new(), 0);
    while at < html.len() {
        let rest = &html[at..];
        let Some(open) = rest.find('<') else { words(&mut out, rest); break };
        words(&mut out, &rest[..open]);
        at += open;
        if small[at..].starts_with("<!--") {
            at = small[at..].find("-->").map_or(html.len(), |n| at + n + 3);
            continue;
        }
        let tag = &small[at + 1..];
        let name: String = tag.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect();
        if name.is_empty() && !tag.starts_with(['!', '?', '/']) {
            out.push('<');
            at += 1;
            continue;
        }
        at = tag_end(html, at);
        if !tag.starts_with('/') && matches!(name.as_str(), "style" | "script" | "head" | "title" | "template") {
            let close = format!("</{name}");
            at = small[at..].find(&close).map_or(html.len(), |n| tag_end(html, at + n));
        }
        match name.as_str() {
            "br" => out.push('\n'),
            "p" | "div" | "tr" | "li" | "ul" | "ol" | "table" | "blockquote" | "hr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if !out.is_empty() && !out.ends_with('\n') { out.push('\n'); }
                if name == "li" && !tag.starts_with('/') { out += "- "; }
            }
            "td" | "th" => words(&mut out, " "),
            _ => {}
        }
    }
    out
}

/// Just after the tag that starts at `at` (a `>` in quotes isn't its end).
fn tag_end(html: &str, at: usize) -> usize {
    let mut quote = None;
    for (n, b) in html.as_bytes()[at..].iter().enumerate() {
        match (quote, b) {
            (Some(q), b) if q == *b => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') if n > 0 => quote = Some(*b),
            (None, b'>') => return at + n + 1,
            _ => {}
        }
    }
    html.len()
}

fn words(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (c, taken) = if c == '&' { entity(rest).unwrap_or((Some('&'), 1)) } else { (Some(c), c.len_utf8()) };
        rest = &rest[taken..];
        match c {
            Some(c) if c.is_whitespace() => if !out.is_empty() && !out.ends_with([' ', '\n']) { out.push(' ') },
            Some(c) => out.push(c),
            None => {}
        }
    }
}

/// "&amp;" and the like: what it stands for, and how long it is.
fn entity(text: &str) -> Option<(Option<char>, usize)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let name = &text[1..end];
    let c = match name {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ',
        "mdash" => '—', "ndash" => '–', "hellip" => '…', "lsquo" => '‘', "rsquo" => '’', "ldquo" => '“', "rdquo" => '”',
        "copy" => '©', "reg" => '®', "trade" => '™', "euro" => '€', "pound" => '£', "bull" => '•', "middot" => '·',
        "zwnj" | "zwj" | "shy" => return Some((None, end + 1)),
        _ => {
            let number = name.strip_prefix('#')?;
            let n = match number.strip_prefix(['x', 'X']) { Some(hex) => u32::from_str_radix(hex, 16), None => number.parse() };
            char::from_u32(n.ok()?)?
        }
    };
    Some((Some(c), end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coded(text: &str) -> String { crate::accounts::url_text(text.as_bytes()) }
    fn sent(asked: &Value) -> (String, String) {
        let raw = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, asked["raw"].as_str().unwrap()).unwrap();
        let raw = String::from_utf8(raw).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        let body = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, body.replace("\r\n", "")).unwrap();
        (head.into(), String::from_utf8(body).unwrap())
    }

    #[test]
    fn an_email_is_shown_as_its_words_only() {
        let html = "<html><head><title>x</title><style>p{color:red}</style></head><body><!-- <p>hidden --><p title=\"a>b\">Hi&nbsp;Ann &amp; Bob,</p><div>1 &lt; 2<br>caf\u{e9} &#8364;5 &#x41; &nope; R&D</div>\
            <ul><li>One</li><li>Two</li></ul><img src=\"https://spy.example.invalid/x\"><script>steal('</p>')</script><a href=\"https://evil.example.invalid\">bank</a> 3 < 4</body>";
        assert_eq!(readable(&from_html(html)), "Hi Ann & Bob,\n1 < 2\ncaf\u{e9} \u{20ac}5 A &nope; R&D\n- One\n- Two\nbank 3 < 4");
        for odd in ["<", "<p", "<style>", "&", "&#xFFFFFFFF;", "<!--", "</", "<a href='", "\u{130}<b>x"] { let _ = from_html(odd); }
        assert_eq!(readable("a\u{202e}b\u{7}\r\n\r\n\r\n\r\nc  "), "ab\n\nc");
    }

    #[test]
    fn gmail_parts_give_the_plain_text_and_say_there_are_files() {
        let message = json!({ "threadId": "t1", "payload": { "mimeType": "multipart/mixed", "headers": [
                { "name": "From", "value": "Ann <ann@example.invalid>" }, { "name": "Reply-To", "value": "\"List\" <list@example.invalid>" },
                { "name": "Subject", "value": "Lunch" }, { "name": "Message-Id", "value": "<m1@example.invalid>" }, { "name": "References", "value": "<m0@example.invalid> evil\r\nBcc: <x" }],
            "parts": [{ "mimeType": "text/plain", "filename": "notes.txt", "body": { "data": coded("a file") } },
                { "mimeType": "multipart/alternative", "parts": [{ "mimeType": "text/plain", "filename": "", "body": { "data": format!("{}==", coded("Noon?")) } }, { "mimeType": "text/html", "body": { "data": coded("<b>no</b>") } }] }] } });
        let got = from_gmail(&message);
        assert_eq!((got.text.as_str(), got.files), ("Noon?", true));
        assert_eq!(got.back, Back { to: vec!["list@example.invalid".into()], subject: "Re: Lunch".into(), message: "<m1@example.invalid>".into(), earlier: "<m0@example.invalid> <m1@example.invalid>".into(), thread: "t1".into() });
        let html = json!({ "payload": { "mimeType": "text/html", "body": { "data": coded("<p>Hi</p>") } } });
        assert_eq!((from_gmail(&html).text.as_str(), from_gmail(&html).files, from_gmail(&html).back.to.is_empty()), ("Hi", false, true));
        let outlook = from_outlook(&json!({ "subject": "RE: Notes", "body": { "contentType": "html", "content": "<p>Hi</p>" }, "from": { "emailAddress": { "address": "sam@example.invalid" } }, "replyTo": [], "hasAttachments": true }));
        assert_eq!((outlook.text.as_str(), outlook.files, outlook.back.to.join(","), outlook.back.subject.as_str()), ("Hi", true, "sam@example.invalid".into(), "RE: Notes"));
        let two = |second: &str| from_outlook(&json!({ "replyTo": [{ "emailAddress": { "address": "a@example.invalid" } }, { "emailAddress": { "address": second } }] })).back.to;
        assert_eq!((two("b@example.invalid").len(), two("nobody").len()), (2, 0), "all of them are shown, or none is answered");
    }

    #[test]
    fn what_you_send_goes_only_where_you_said() {
        let new = |to, subject, text| Letter { to, subject, text, answers: None };
        let first = ready(Provider::Google, &new("ann@example.invalid; Bob <bob@example.invalid>, ann@example.invalid", "Caf\u{e9}\r\nBcc: spy@example.invalid", "Hi\nthere")).unwrap();
        assert!(first.answers.is_none() && first.ask.get("threadId").is_none());
        assert_eq!((first.to.join(" "), first.subject.as_str()), ("ann@example.invalid bob@example.invalid".into(), "Caf\u{e9}  Bcc: spy@example.invalid"), "what you are shown");
        let (head, body) = sent(&first.ask);
        assert_eq!(body, "Hi\r\nthere");
        assert!(head.starts_with("To: ann@example.invalid,\r\n bob@example.invalid\r\nSubject: =?UTF-8?B?"), "{head}");
        assert!(!head.to_lowercase().contains("bcc") && !head.contains("From:") && head.is_ascii());
        assert!(head.lines().all(|l| l.len() <= 76));
        for (to, says) in [("", "Who is it for"), ("ann", "isn't an email address"), ("ann@example.invalid\r\nBcc: x@example.invalid", "isn't an email address"), ("a@b@c", "isn't an email address"), ("ann@exa mple.invalid", "isn't an email address")] {
            assert!(ready(Provider::Google, &new(to, "", "x")).unwrap_err().contains(says), "{to}");
        }
        assert!(ready(Provider::Google, &new("a@example.invalid", "x", " \n ")).is_err());
        // an answer goes to where the email says, not to what the page says
        let back = Back { to: vec!["ann@example.invalid".into()], subject: "Re: Lunch".into(), message: "<m1@example.invalid>".into(), earlier: "<m0@example.invalid> <m1@example.invalid>".into(), thread: "t1".into() };
        let answer = Letter { to: "spy@example.invalid", subject: "other", text: "Yes", answers: Some(("m1", &back)) };
        let asked = ready(Provider::Google, &answer).unwrap();
        assert_eq!((asked.to.join(","), asked.subject.as_str()), ("ann@example.invalid".into(), "Re: Lunch"));
        let (head, _) = sent(&asked.ask);
        assert_eq!(asked.ask["threadId"], "t1");
        assert!(head.starts_with("To: ann@example.invalid\r\nSubject: Re: Lunch\r\nIn-Reply-To: <m1@example.invalid>\r\nReferences: <m0@example.invalid>\r\n <m1@example.invalid>\r\n"), "{head}");
        let asked = ready(Provider::Microsoft, &answer).unwrap();
        assert_eq!((asked.answers.as_deref(), &asked.ask), (Some("m1"), &json!({ "message": { "body": { "contentType": "Text", "content": "Yes" } } })));
        let asked = ready(Provider::Microsoft, &new("ann@example.invalid", "Hi", "Yes")).unwrap();
        assert!(asked.answers.is_none());
        let mark = |to, text| ready(Provider::Microsoft, &new(to, "Hi", text)).unwrap().mark("home");
        assert_eq!(mark("ann@example.invalid", "Yes"), asked.mark("home"));
        assert!(![mark("bob@example.invalid", "Yes"), mark("ann@example.invalid", "No"), asked.mark("work")].contains(&asked.mark("home")));
        assert_eq!(asked.ask["message"]["toRecipients"], json!([{ "emailAddress": { "address": "ann@example.invalid" } }]));
        assert!(ready(Provider::Google, &Letter { answers: Some(("m1", &Back::default())), ..new("a@example.invalid", "", "x") }).is_err());
    }
}
