//! One email: taken apart to show it as plain text, and put together to send it. What comes in
//! is someone else's words, so nothing of it stays but text and where an answer goes.
use super::{files::{self, Attached}, Provider};
use crate::google_connections::{inbox::{Act, Kind}, valid_segment};
use crate::util::plain_text;
use serde_json::{json, Value};

type R<T> = Result<T, String>;
/// The longest text shown or sent (characters).
const LONGEST: usize = 100_000;

pub(super) struct Opened {
    pub(super) text: String,
    /// Files that came with it. Luna shows their names, and saves one when you say so.
    pub(super) files: Vec<File>,
    /// There are files that Luna doesn't know yet (Outlook says them apart).
    pub(super) more_files: bool,
    pub(super) back: Back,
    /// Who wrote it, when and to whom, for passing it on.
    about: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct File {
    pub(super) name: String,
    pub(super) size: u64,
    /// What the provider calls it, or the file itself when it came along (a small one).
    pub(super) id: String,
    pub(super) data: Option<Vec<u8>>,
}

/// Where an answer to an email goes, and what ties the two together.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Back {
    /// Usually one; an Outlook answer goes to every one of these.
    pub(super) to: Vec<String>,
    /// Everyone else it went to. None: one of them can't be shown as it is, so there's no
    /// answering them all here.
    pub(super) others: Option<Vec<String>>,
    pub(super) subject: String,
    forward: String,
    message: String,
    earlier: String,
    thread: String,
}

/// An email you wrote.
#[derive(Default)]
pub(super) struct Letter<'a> {
    pub(super) to: &'a str,
    pub(super) cc: &'a str,
    pub(super) bcc: &'a str,
    pub(super) subject: &'a str,
    pub(super) text: &'a str,
    /// The email it's about, by its id. An answer goes to where that one says, whatever `to` holds.
    pub(super) about: Option<(Kind, &'a str, &'a Opened)>,
    pub(super) files: Vec<Attached>,
}

/// `me`: your own address, so you don't answer yourself.
pub(super) fn opened(provider: Provider, message: &Value, me: &str) -> Opened {
    match provider {
        Provider::Google => from_gmail(message, me),
        Provider::Microsoft => from_outlook(message, me),
    }
}

/// Everyone in `lists` who isn't you or in `to`, once.
fn others(lists: &[Vec<String>], to: &[String], me: &str) -> Option<Vec<String>> {
    let mut all: Vec<String> = vec![];
    for one in lists.iter().flatten() {
        let one = address(one)?;
        if !one.eq_ignore_ascii_case(me) && !to.iter().chain(&all).any(|a| a.eq_ignore_ascii_case(&one)) { all.push(one); }
    }
    Some(all)
}

/// The people in a header, apart. (A name in quotes can hold a comma.)
fn people(header: &str) -> Vec<String> {
    let (mut all, mut one, mut quoted, mut escaped) = (vec![], String::new(), false, false);
    for c in header.chars() {
        if c == ',' && !quoted { all.push(std::mem::take(&mut one)); continue; }
        if c == '"' && !escaped { quoted = !quoted; }
        escaped = c == '\\' && !escaped;
        one.push(c);
    }
    all.push(one);
    all.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

fn about(from: &str, date: &str, subject: &str, to: &str) -> String {
    let line = |name: &str, text: &str| format!("{name}: {}\n", plain_text(text, 500));
    [line("From", from), line("Date", date), line("Subject", subject), line("To", to)].concat()
}

/// "Fwd: " once.
fn on(subject: &str) -> String {
    let subject = plain_text(subject, 240);
    if ["fwd:", "fw:"].iter().any(|f| subject.get(..f.len()).is_some_and(|s| s.eq_ignore_ascii_case(f))) { subject } else { format!("Fwd: {subject}") }
}

fn from_gmail(message: &Value, me: &str) -> Opened {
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
    let to: Vec<String> = address(header("Reply-To")).or_else(|| address(header("From"))).into_iter().collect();
    let others = others(&[people(header("To")), people(header("Cc"))], &to, me);
    let mut files = vec![];
    gmail_files(body, 0, &mut files);
    let thread = message["threadId"].as_str().filter(|t| valid_segment(t)).unwrap_or("").to_string();
    Opened {
        text, files, more_files: false, about: about(header("From"), header("Date"), header("Subject"), header("To")),
        back: Back { to, others, subject: again(header("Subject")), forward: on(header("Subject")), message: message_id, earlier, thread },
    }
}

fn from_outlook(message: &Value, me: &str) -> Opened {
    let body = message["body"]["content"].as_str().unwrap_or("");
    let html = message["body"]["contentType"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("html"));
    let who = |v: &Value| v["emailAddress"]["address"].as_str().and_then(address);
    let to = match message["replyTo"].as_array().filter(|all| !all.is_empty()) {
        // (one Luna can't show you as it is: then there is no answering it here)
        Some(all) => all.iter().map(who).collect::<Option<Vec<_>>>().unwrap_or_default(),
        None => who(&message["from"]).into_iter().collect(),
    };
    let list = |name: &str| message[name].as_array().into_iter().flatten().map(|v| v["emailAddress"]["address"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    let (sent_to, subject) = (list("toRecipients"), message["subject"].as_str().unwrap_or(""));
    Opened {
        text: readable(&if html { from_html(body) } else { body.to_string() }),
        files: vec![],
        more_files: message["hasAttachments"].as_bool().unwrap_or(false),
        about: about(message["from"]["emailAddress"]["address"].as_str().unwrap_or(""), message["receivedDateTime"].as_str().unwrap_or(""), subject, &sent_to.join(", ")),
        back: Back { others: others(&[sent_to, list("ccRecipients")], &to, me), to, subject: again(subject), forward: on(subject), ..Back::default() },
    }
}

/// Outlook's answer about the files of one email. (Other emails and links in it aren't files.)
pub(super) fn outlook_files(answer: &Value) -> Vec<File> {
    answer["value"].as_array().into_iter().flatten().take(50)
        .filter(|f| f["@odata.type"].as_str().is_none_or(|t| t.ends_with("fileAttachment")) && f["isInline"] != true)
        .filter_map(|f| Some(File { name: files::safe_name(f["name"].as_str()?), size: f["size"].as_u64().unwrap_or(0), id: f["id"].as_str().filter(|id| valid_segment(id))?.into(), data: None }))
        .collect()
}

/// A file as the provider hands it over.
pub(super) fn contents(provider: Provider, answer: &Value) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
    match provider {
        Provider::Google => URL_SAFE_NO_PAD.decode(answer["data"].as_str()?.trim_end_matches('=')).ok(),
        Provider::Microsoft => STANDARD.decode(answer["contentBytes"].as_str()?).ok(),
    }
}

/// A letter ready to go: what Luna shows you, and exactly what the provider is asked for then.
#[derive(Debug)]
pub(super) struct Ready {
    pub(super) to: Vec<String>,
    pub(super) cc: Vec<String>,
    pub(super) bcc: Vec<String>,
    pub(super) subject: String,
    about: Option<(Kind, String)>,
    ask: Value,
}

impl Ready {
    pub(super) fn act(&self) -> Act<'_> { Act::Send { answers: self.about.as_ref().map(|(kind, id)| (*kind, id.as_str())), letter: &self.ask } }
    /// The same for the same letter to the same people, and for no other.
    pub(super) fn mark(&self, connection: &str) -> String {
        super::url_text(&super::sha256(format!("{connection}\n{:?}\n{:?}\n{:?}\n{:?}\n{}", self.about, self.to, self.cc, self.bcc, self.ask).as_bytes()))
    }
}

fn base64_lines(out: &mut String, bytes: &[u8]) {
    let coded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    for line in coded.as_bytes().chunks(76) {
        out.extend(line.iter().map(|&b| char::from(b)));
        *out += "\r\n";
    }
}

/// Nothing is asked of the provider here. The files of an email you pass on are in `files` with
/// Gmail; Outlook takes them along itself.
pub(super) fn ready(provider: Provider, letter: &Letter<'_>) -> R<Ready> {
    let back = letter.about.as_ref().map(|(kind, _, opened)| (*kind, *opened));
    let (to, mut cc) = match back {
        Some((Kind::Reply | Kind::ReplyAll, opened)) if opened.back.to.is_empty() => return Err("This email doesn't say where an answer goes.".into()),
        Some((Kind::Reply, opened)) => (opened.back.to.clone(), vec![]),
        Some((Kind::ReplyAll, opened)) => (opened.back.to.clone(), opened.back.others.clone().ok_or("Luna can't show everyone this email went to, so she can't answer them all.")?),
        _ => (recipients(letter.to)?, vec![]),
    };
    let new = |text: &str, all: &[&[String]]| -> R<Vec<String>> {
        if text.trim().is_empty() { return Ok(vec![]); }
        Ok(recipients(text)?.into_iter().filter(|a| !all.iter().any(|some| some.contains(a))).collect())
    };
    cc.extend(new(letter.cc, &[&to, &cc])?);
    let bcc = new(letter.bcc, &[&to, &cc])?;
    if to.len() + cc.len() + bcc.len() > 50 { return Err("That's more than 50 addresses.".into()); }
    let forward = matches!(back, Some((Kind::Forward, _)));
    if letter.text.trim().is_empty() && !forward && letter.files.is_empty() { return Err("Write something first.".into()); }
    if letter.text.chars().count() > LONGEST { return Err("That's too long for one email.".into()); }
    files::fit(provider, &letter.files)?;
    let subject = match back {
        Some((Kind::Forward, opened)) => opened.back.forward.clone(),
        Some((_, opened)) => opened.back.subject.clone(),
        None => plain_text(letter.subject, 250),
    };
    if provider == Provider::Microsoft {
        let list = |all: &[String]| all.iter().map(|a| json!({ "emailAddress": { "address": a } })).collect::<Vec<_>>();
        let mut message = json!({});
        // (an answer's other people are added by Outlook itself: the same ones as shown)
        let more_cc: Vec<_> = match back { Some((Kind::ReplyAll, opened)) => cc.iter().filter(|a| !opened.back.others.iter().flatten().any(|o| o == *a)).cloned().collect(), _ => cc.clone() };
        if matches!(back, None | Some((Kind::Forward, _))) { message["toRecipients"] = list(&to).into(); }
        if !more_cc.is_empty() {
            // (said at all, it takes the place of what Outlook would have filled in)
            message["ccRecipients"] = list(if matches!(back, Some((Kind::ReplyAll, _))) { &cc } else { &more_cc }).into();
        }
        if !bcc.is_empty() { message["bccRecipients"] = list(&bcc).into(); }
        if back.is_none() { message["subject"] = subject.clone().into(); }
        if !letter.files.is_empty() {
            message["attachments"] = letter.files.iter().map(|f| json!({ "@odata.type": "#microsoft.graph.fileAttachment", "name": f.name, "contentType": files::kind(&f.name),
                "contentBytes": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, f.bytes.as_slice()) })).collect::<Vec<_>>().into();
        }
        let mut ask = json!({});
        // (what you pass on stays below your words only when they're a comment)
        if forward { ask["comment"] = letter.text.into(); } else { message["body"] = json!({ "contentType": "Text", "content": letter.text }); }
        ask["message"] = message;
        return Ok(Ready { to, cc, bcc, subject, about: letter.about.as_ref().map(|(kind, id, _)| (*kind, id.to_string())), ask });
    }
    let mut mail = format!("To: {}\r\n", to.join(",\r\n "));
    for (name, all) in [("Cc", &cc), ("Bcc", &bcc)] {
        if !all.is_empty() { mail += &format!("{name}: {}\r\n", all.join(",\r\n ")); }
    }
    mail += &format!("Subject: {}\r\n", header_text(&subject));
    let mut ask = json!({});
    if let Some((Kind::Reply | Kind::ReplyAll, opened)) = back {
        let back = &opened.back;
        if !back.message.is_empty() {
            mail += &format!("In-Reply-To: {}\r\nReferences: {}\r\n", back.message, back.earlier.replace(' ', "\r\n "));
        }
        if !back.thread.is_empty() { ask["threadId"] = back.thread.clone().into(); }
    }
    let text = match back {
        Some((Kind::Forward, opened)) => format!("{}\n\n---------- Forwarded message ----------\n{}\n{}", letter.text, opened.about, opened.text),
        _ => letter.text.to_string(),
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    const WORDS: &str = "Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n";
    mail += "MIME-Version: 1.0\r\n";
    if letter.files.is_empty() {
        mail += WORDS;
        base64_lines(&mut mail, text.as_bytes());
    } else {
        // (everything between is base64, which can't hold this line; the same letter gets the same one)
        const LINE: &str = "=_luna_part_=";
        mail += &format!("Content-Type: multipart/mixed; boundary=\"{LINE}\"\r\n\r\n--{LINE}\r\n{WORDS}");
        base64_lines(&mut mail, text.as_bytes());
        for file in &letter.files {
            let (plain, coded) = file_name(&file.name);
            mail += &format!("--{LINE}\r\nContent-Type: {}\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment;\r\n filename=\"{plain}\";\r\n filename*=UTF-8''{coded}\r\n\r\n", files::kind(&file.name));
            base64_lines(&mut mail, &file.bytes);
        }
        mail += &format!("--{LINE}--\r\n");
    }
    ask["raw"] = super::url_text(mail.as_bytes()).into();
    Ok(Ready { to, cc, bcc, subject, about: None, ask })
}

/// A file's name for old and for new mail programs (RFC 6266).
fn file_name(name: &str) -> (String, String) {
    let plain = name.chars().map(|c| if c == ' ' || (c.is_ascii_graphic() && !"\"\\".contains(c)) { c } else { '_' }).collect();
    let mut coded = String::new();
    for c in name.chars() {
        // (a line of an email is at most 998 long)
        if coded.len() > 900 { break; }
        for b in c.to_string().bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { coded.push(char::from(b)); } else { coded += &format!("%{b:02X}"); }
        }
    }
    (plain, coded)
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

fn gmail_files(p: &Value, depth: u8, all: &mut Vec<File>) {
    if depth > 12 || all.len() >= 50 { return; }
    if let Some(name) = p["filename"].as_str().filter(|f| !f.is_empty()) {
        let (id, data) = (p["body"]["attachmentId"].as_str().filter(|id| valid_segment(id)), contents(Provider::Google, &p["body"]));
        if id.is_some() || data.is_some() {
            all.push(File { name: files::safe_name(name), size: p["body"]["size"].as_u64().unwrap_or(0), id: id.unwrap_or("").into(), data });
        }
    }
    for p in p["parts"].as_array().into_iter().flatten() { gmail_files(p, depth + 1, all); }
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

/// Someone's notes, which may be written as a web page.
pub(crate) fn words_of(text: &str) -> String {
    let html = text.split('<').skip(1).any(|t| t.trim_start_matches('/').starts_with(|c: char| c.is_ascii_alphabetic()) && t.contains('>'));
    readable(&if html { from_html(text) } else { text.to_string() })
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
        assert_eq!((words_of("a < b\nc > d"), words_of("Hi<br>there &amp; <b>all</b>")), ("a < b\nc > d".into(), "Hi\nthere & all".into()));
        assert_eq!(readable("a\u{202e}b\u{7}\r\n\r\n\r\n\r\nc  "), "ab\n\nc");
    }

    #[test]
    fn gmail_parts_give_the_plain_text_and_say_there_are_files() {
        let message = json!({ "threadId": "t1", "payload": { "mimeType": "multipart/mixed", "headers": [
                { "name": "From", "value": "Ann <ann@example.invalid>" }, { "name": "Reply-To", "value": "\"List\" <list@example.invalid>" },
                { "name": "To", "value": "Me <ME@example.invalid>, \"Doe, Bo\" <bo@example.invalid>" }, { "name": "Cc", "value": "list@example.invalid, cy@example.invalid" },
                { "name": "Subject", "value": "Lunch" }, { "name": "Message-Id", "value": "<m1@example.invalid>" }, { "name": "References", "value": "<m0@example.invalid> evil\r\nBcc: <x" }],
            "parts": [{ "mimeType": "text/plain", "filename": "notes.txt", "body": { "data": coded("a file") } },
                { "mimeType": "multipart/alternative", "parts": [{ "mimeType": "text/plain", "filename": "", "body": { "data": format!("{}==", coded("Noon?")) } }, { "mimeType": "text/html", "body": { "data": coded("<b>no</b>") } }] }] } });
        let got = from_gmail(&message, "me@example.invalid");
        assert_eq!((got.text.as_str(), got.files.as_slice()), ("Noon?", &[File { name: "notes.txt".into(), size: 0, id: String::new(), data: Some(b"a file".to_vec()) }][..]));
        assert_eq!(got.back, Back { to: vec!["list@example.invalid".into()], others: Some(vec!["bo@example.invalid".into(), "cy@example.invalid".into()]), subject: "Re: Lunch".into(), forward: "Fwd: Lunch".into(), message: "<m1@example.invalid>".into(), earlier: "<m0@example.invalid> <m1@example.invalid>".into(), thread: "t1".into() });
        let html = json!({ "payload": { "mimeType": "text/html", "body": { "data": coded("<p>Hi</p>") } } });
        let html = from_gmail(&html, "");
        assert_eq!((html.text.as_str(), html.files.len(), html.back.to.is_empty()), ("Hi", 0, true));
        let odd = json!({ "payload": { "headers": [{ "name": "From", "value": "a@example.invalid" }, { "name": "To", "value": "undisclosed" }] } });
        assert!(from_gmail(&odd, "").back.others.is_none(), "someone it can't show: no answering them all");
        let outlook = from_outlook(&json!({ "subject": "RE: Notes", "body": { "contentType": "html", "content": "<p>Hi</p>" }, "from": { "emailAddress": { "address": "sam@example.invalid" } }, "replyTo": [], "hasAttachments": true }), "");
        assert_eq!((outlook.text.as_str(), outlook.more_files, outlook.back.to.join(","), outlook.back.subject.as_str()), ("Hi", true, "sam@example.invalid".into(), "RE: Notes"));
        let two = |second: &str| from_outlook(&json!({ "replyTo": [{ "emailAddress": { "address": "a@example.invalid" } }, { "emailAddress": { "address": second } }] }), "").back.to;
        let files = outlook_files(&json!({ "value": [{ "@odata.type": "#microsoft.graph.fileAttachment", "id": "f1", "name": "a/b.pdf", "size": 9 }, { "@odata.type": "#microsoft.graph.itemAttachment", "id": "f2", "name": "x" }, { "id": "f3", "name": "logo.png", "isInline": true }] }));
        assert_eq!(files, [File { name: "a_b.pdf".into(), size: 9, id: "f1".into(), data: None }]);
        assert_eq!((two("b@example.invalid").len(), two("nobody").len()), (2, 0), "all of them are shown, or none is answered");
    }

    #[test]
    fn what_you_send_goes_only_where_you_said() {
        let new = |to, subject, text| Letter { to, subject, text, ..Letter::default() };
        let first = ready(Provider::Google, &new("ann@example.invalid; Bob <bob@example.invalid>, ann@example.invalid", "Caf\u{e9}\r\nBcc: spy@example.invalid", "Hi\nthere")).unwrap();
        assert!(first.about.is_none() && first.ask.get("threadId").is_none());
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
        let back = Back { to: vec!["ann@example.invalid".into()], others: Some(vec!["bo@example.invalid".into()]), subject: "Re: Lunch".into(), forward: "Fwd: Lunch".into(), message: "<m1@example.invalid>".into(), earlier: "<m0@example.invalid> <m1@example.invalid>".into(), thread: "t1".into() };
        let opened = Opened { text: "Noon?".into(), files: vec![], more_files: false, back, about: "From: Ann\n".into() };
        let about = |kind| Letter { to: "spy@example.invalid", subject: "other", text: "Yes", about: Some((kind, "m1", &opened)), ..Letter::default() };
        let answer = about(Kind::Reply);
        let asked = ready(Provider::Google, &answer).unwrap();
        assert_eq!((asked.to.join(","), asked.subject.as_str()), ("ann@example.invalid".into(), "Re: Lunch"));
        let (head, _) = sent(&asked.ask);
        assert_eq!(asked.ask["threadId"], "t1");
        assert!(head.starts_with("To: ann@example.invalid\r\nSubject: Re: Lunch\r\nIn-Reply-To: <m1@example.invalid>\r\nReferences: <m0@example.invalid>\r\n <m1@example.invalid>\r\n"), "{head}");
        let asked = ready(Provider::Microsoft, &answer).unwrap();
        assert_eq!((asked.about.as_ref(), &asked.ask), (Some(&(Kind::Reply, "m1".to_string())), &json!({ "message": { "body": { "contentType": "Text", "content": "Yes" } } })));
        // to everyone: shown by Luna, and the same people at both providers
        let all = ready(Provider::Google, &Letter { bcc: "bo@example.invalid, cy@example.invalid", ..about(Kind::ReplyAll) }).unwrap();
        assert_eq!((all.to.join(","), all.cc.join(","), all.bcc.join(",")), ("ann@example.invalid".into(), "bo@example.invalid".into(), "cy@example.invalid".into()), "nobody twice");
        let (head, _) = sent(&all.ask);
        assert!(head.contains("\r\nCc: bo@example.invalid\r\nBcc: cy@example.invalid\r\n") && all.ask["threadId"] == "t1", "{head}");
        let all = ready(Provider::Microsoft, &about(Kind::ReplyAll)).unwrap();
        assert_eq!((all.cc.join(","), all.ask["message"].get("ccRecipients")), ("bo@example.invalid".into(), None));
        // passed on to whom you say, with what it said
        let on = ready(Provider::Google, &Letter { text: "", ..about(Kind::Forward) }).unwrap();
        let (head, body) = sent(&on.ask);
        assert!(head.starts_with("To: spy@example.invalid\r\nSubject: Fwd: Lunch\r\n") && !head.contains("In-Reply-To") && on.ask.get("threadId").is_none(), "{head}");
        assert!(body.ends_with("---------- Forwarded message ----------\r\nFrom: Ann\r\n\r\nNoon?"), "{body}");
        let on = ready(Provider::Microsoft, &about(Kind::Forward)).unwrap();
        assert_eq!((on.about.as_ref().map(|a| a.0), &on.ask), (Some(Kind::Forward), &json!({ "comment": "Yes", "message": { "toRecipients": [{ "emailAddress": { "address": "spy@example.invalid" } }] } })));
        // files go along, under their own name
        let file = Attached { name: "caf\u{e9} \"1\".txt".into(), bytes: std::sync::Arc::new(b"--=_luna_part_=--".to_vec()) };
        let with = ready(Provider::Google, &Letter { files: vec![file.clone()], ..new("a@example.invalid", "x", "") }).unwrap();
        let raw = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, with.ask["raw"].as_str().unwrap()).unwrap();
        let raw = String::from_utf8(raw).unwrap();
        assert!(raw.is_ascii() && raw.matches("--=_luna_part_=").count() == 3 && raw.contains("filename=\"caf_ _1_.txt\";\r\n filename*=UTF-8''caf%C3%A9%20%221%22.txt\r\n"), "{raw}");
        let with = ready(Provider::Microsoft, &Letter { files: vec![file], ..new("a@example.invalid", "x", "") }).unwrap();
        assert_eq!(with.ask["message"]["attachments"][0]["contentBytes"], "LS09X2x1bmFfcGFydF89LS0=");
        let asked = ready(Provider::Microsoft, &new("ann@example.invalid", "Hi", "Yes")).unwrap();
        assert!(asked.about.is_none());
        let mark = |to, text| ready(Provider::Microsoft, &new(to, "Hi", text)).unwrap().mark("home");
        assert_eq!(mark("ann@example.invalid", "Yes"), asked.mark("home"));
        assert!(![mark("bob@example.invalid", "Yes"), mark("ann@example.invalid", "No"), asked.mark("work")].contains(&asked.mark("home")));
        assert_eq!(asked.ask["message"]["toRecipients"], json!([{ "emailAddress": { "address": "ann@example.invalid" } }]));
        let nobody = Opened { back: Back::default(), ..opened };
        assert!(ready(Provider::Google, &Letter { about: Some((Kind::Reply, "m1", &nobody)), ..new("a@example.invalid", "", "x") }).is_err());
    }
}
