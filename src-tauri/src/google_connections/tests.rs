use super::*;
use crate::accounts::permissions::{Can, May};
use inbox::{Act, Folder, Kind, Mail, Mark, View};
use serde_json::json;
use std::sync::Mutex;

fn see() -> May { May::of(&[Can::MailSee]) }
type Answer = Result<Option<Value>, String>;

/// Several, as if each were asked for alone.
fn each(get: &dyn Fn(&Url) -> Answer, urls: &[Url]) -> Result<Vec<Option<Value>>, String> { urls.iter().map(get).collect() }

fn read_as(provider: Provider, get: impl Fn(&Url) -> Answer + Sync) -> Result<Vec<Mail>, String> {
    let readers = inbox::Readers::default();
    readers.connected(provider, "home", see(), &[("inbox".into(), see())]);
    readers.read(provider, "home", "inbox", &View::default(), &[], &get, &|urls: &[Url]| each(&get, urls))
}

fn message(from: &str, subject: &str, at: &str) -> Value {
    json!({ "id": "x", "internalDate": at, "snippet": "FAKE_TEXT", "payload": { "body": { "data": "FAKE_TEXT" }, "headers": [
        { "name": "from", "value": from }, { "name": "Subject", "value": subject }, { "name": "To", "value": "FAKE_TO" }] } })
}

#[test]
fn an_inbox_gives_only_who_what_and_when_newest_first() {
    let asked = Mutex::new(vec![]);
    let mail = read_as(Provider::Google, |url| {
        asked.lock().unwrap().push(url.clone());
        Ok(match url.path_segments().unwrap().next_back().unwrap() {
            "messages" if url.query_pairs().any(|(_, v)| v == "UNREAD") => Some(json!({ "messages": [{ "id": "new" }] })),
            "messages" if url.query_pairs().any(|(_, v)| v == "STARRED") => Some(json!({ "messages": [{ "id": "old" }] })),
            "messages" => Some(json!({ "messages": [{ "id": "old" }, { "id": "../../settings" }, { "id": "gone" }, { "id": "odd" }, { "id": "new" }, {}] })),
            "old" => Some(message("Ann <ann@example.invalid>", "Lunch\r\nBcc: x", "1000")),
            "new" => Some(message("\u{202e}Bob", "<b>Hi</b>", "2000")),
            "odd" => Some(json!({ "internalDate": 5 })),
            _ => None,
        })
    }).unwrap();
    let one = |id: &str, from: &str, subject: &str, at| Mail { id: id.into(), from: from.into(), to: "FAKE_TO".into(), subject: subject.into(), at, unread: id == "new", starred: id == "old" };
    assert_eq!(mail, [one("new", "Bob", "<b>Hi</b>", 2000), one("old", "Ann <ann@example.invalid>", "Lunch  Bcc: x", 1000)]);
    let asked = asked.into_inner().unwrap();
    let (lists, each): (Vec<_>, Vec<_>) = asked.iter().partition(|u| u.path().ends_with("/messages"));
    assert_eq!((lists.len(), each.len()), (3, 4), "an odd id is never asked for");
    for url in each {
        let query: Vec<_> = url.query_pairs().into_owned().collect();
        assert!(query.contains(&("format".into(), "metadata".into())));
        assert!(query.iter().all(|(_, v)| !v.contains("snippet") && !v.contains("body")));
    }
    // a full inbox: only so many are asked for
    let count = std::sync::atomic::AtomicUsize::new(0);
    let many = read_as(Provider::Google, |url| {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(if url.path().ends_with("/messages") { json!({ "messages": vec![json!({ "id": "m" }); 40] }) } else { message("a", "b", "1") }))
    }).unwrap();
    assert_eq!((many.len(), count.into_inner()), (25, 28));
}

#[test]
fn outlook_gives_the_same_things_in_one_request() {
    let asked = Mutex::new(vec![]);
    let mail = read_as(Provider::Microsoft, |url| {
        asked.lock().unwrap().push(url.clone());
        Ok(Some(json!({ "value": [
            { "subject": "Old", "receivedDateTime": "2026-12-30T01:00:00Z", "from": { "emailAddress": { "name": "Ann \"A\" <x>", "address": "ann@example.invalid" } }, "isRead": false, "flag": { "flagStatus": "flagged" }, "toRecipients": [{ "emailAddress": { "address": "a@example.invalid" } }, { "emailAddress": { "address": "b@example.invalid" } }], "bodyPreview": "FAKE_TEXT" },
            { "subject": "New\r\nline", "receivedDateTime": "2026-12-31T01:00:00Z", "from": { "emailAddress": { "name": "bob@example.invalid", "address": "bob@example.invalid" } } },
            { "receivedDateTime": "2026-12-29T01:00:00Z" }, { "subject": "No date" }] })))
    }).unwrap();
    let shown: Vec<_> = mail.iter().map(|m| (m.from.as_str(), m.subject.as_str())).collect();
    assert_eq!(shown, [("bob@example.invalid", "New  line"), ("Ann  A   x <ann@example.invalid>", "Old"), ("", "")]);
    assert_eq!(mail[0].at - mail[1].at, 24 * 3600 * 1000);
    assert_eq!((mail[1].unread, mail[1].starred, mail[1].to.as_str(), mail[0].unread), (true, true, "a@example.invalid, b@example.invalid", false));
    let asked = asked.into_inner().unwrap();
    assert_eq!(asked.len(), 1);
    let query: std::collections::BTreeMap<_, _> = asked[0].query_pairs().into_owned().collect();
    assert_eq!((query["$select"].as_str(), query["$orderby"].as_str()), ("id,subject,from,toRecipients,receivedDateTime,isRead,flag", "receivedDateTime desc"));
}

#[test]
fn each_reader_is_allowed_and_stopped_alone() {
    let readers = inbox::Readers::default();
    let one = |url: &Url| -> Answer { Ok(Some(if url.path().ends_with("/messages") { json!({ "messages": [{ "id": "m" }] }) } else { message("a", "b", "1") })) };
    let may = |subject: &str, who: &str| readers.read(Provider::Google, subject, who, &View::default(), &[], &one, &|urls: &[Url]| each(&one, urls)).is_ok();
    readers.connected(Provider::Google, "home", see(), &[("luna".into(), see()), ("widget".into(), see())]);
    readers.connected(Provider::Google, "work", see(), &[("luna".into(), see())]);
    assert!(may("home", "luna") && may("home", "widget") && may("work", "luna"));
    assert!(!may("work", "widget") && !may("other", "luna"));
    // the same person's number at the other provider is someone else
    assert!(readers.read(Provider::Microsoft, "home", "luna", &View::default(), &[], &one, &|urls: &[Url]| each(&one, urls)).is_err());
    readers.stop(Provider::Google, "home", "widget");
    assert!(readers.allow(Provider::Google, "work", "widget", see()) && !readers.allow(Provider::Google, "other", "widget", see()));
    assert!(!may("home", "widget") && may("home", "luna") && may("work", "widget"));
    // signed in again: only who is named now
    readers.connected(Provider::Google, "work", see(), &[("luna".into(), see())]);
    assert!(!may("work", "widget"));
    readers.disconnected(Provider::Google, "work");
    assert!(!may("work", "luna") && may("home", "luna"));
}

#[test]
fn each_thing_needs_its_own_permission_for_the_account_and_for_the_widget() {
    use Can::*;
    let all = May::of(&[MailSee, MailOpen, MailSend, MailDelete]);
    let letter = json!({ "raw": "x" });
    for provider in Provider::ALL {
        let readers = inbox::Readers::default();
        // "all" may do whatever the account allows, "list" only see it
        let set = |may: May| readers.connected(provider, "home", may, &[("all".into(), all), ("list".into(), see())]);
        let asked = Mutex::new(vec![]);
        let act = |who: &str, act: Act<'_>| readers.act(provider, "home", who, act, &|_, url, body| {
            asked.lock().unwrap().push((url.path().to_string(), body.cloned()));
            Ok(Some(json!({ "ok": true })))
        }).is_ok();
        let can = |who: &str| [readers.may(provider, "home", who), act(who, Act::Open("m")), act(who, Act::Send { answers: None, letter: &letter }), act(who, Act::Delete("m"))];
        set(May::default());
        assert_eq!((can("all"), can("list")), ([false; 4], [false; 4]));
        for (some, is) in [(&[MailSee][..], [true, false, false, false]), (&[MailSee, MailOpen][..], [true, true, false, false]),
            (&[MailSend][..], [false, false, true, false]), (&[MailSee, MailDelete][..], [true, false, false, true]), (&[MailSee, MailOpen, MailSend, MailDelete][..], [true; 4])] {
            let may = May::of(some);
            set(may);
            assert_eq!(can("all"), is, "{may:?}");
            assert_eq!(can("list"), [is[0], false, false, false], "{may:?}");
        }
        // the widget's own part counts, whatever the account allows
        readers.connected(provider, "home", all, &[("all".into(), May::of(&[MailSend]))]);
        assert_eq!((can("all"), can("list")), ([false, false, true, false], [false; 4]));
        set(all);
        asked.lock().unwrap().clear();
        assert!(can("all") == [true; 4]);
        let paths: Vec<_> = asked.lock().unwrap().iter().map(|(p, b)| (p.clone(), b.is_some())).collect();
        let of = |a: &str, b: &str, c: &str| vec![(a.to_string(), false), (b.to_string(), true), (c.to_string(), true)];
        assert_eq!(paths, if provider == Provider::Microsoft { of("/v1.0/me/messages/m", "/v1.0/me/sendMail", "/v1.0/me/messages/m/move") }
            else { of("/gmail/v1/users/me/messages/m", "/gmail/v1/users/me/messages/send", "/gmail/v1/users/me/messages/m/trash") });
        // an id that would lead elsewhere is never asked for
        asked.lock().unwrap().clear();
        assert!(!act("all", Act::Open("../settings")) && !act("all", Act::Delete("m/x")) && asked.lock().unwrap().is_empty());
        // turned off while the provider answers: the email isn't handed over
        let late = readers.act(provider, "home", "all", Act::Open("m"), &|_, _, _| { set(see()); Ok(Some(json!({}))) });
        assert!(late.is_err());
    }
}

#[test]
fn an_inbox_asks_for_each_email_once_however_many_it_has() {
    let readers = inbox::Readers::default();
    readers.connected(Provider::Google, "home", see(), &[("inbox".into(), see())]);
    let asked = Mutex::new(vec![]);
    let list = |url: &Url| -> Answer { asked.lock().unwrap().push(1); assert!(url.path().ends_with("/messages"));
        Ok(Some(json!({ "messages": (0..30).map(|i| json!({ "id": format!("m{i}") })).collect::<Vec<_>>() }))) };
    let all = |urls: &[Url]| { asked.lock().unwrap().push(urls.len()); Ok(urls.iter().map(|_| Some(message("a", "b", "1"))).collect()) };
    let mail = readers.read(Provider::Google, "home", "inbox", &View::default(), &[], &list, &all).unwrap();
    assert_eq!(mail.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), (0..25).map(|i| format!("m{i}")).collect::<Vec<_>>(), "ties still follow provider order");
    assert_eq!(*asked.lock().unwrap(), [1, 1, 1, 25], "the list, beside which ones are unread and starred");
    // nothing in it: no more than that
    let empty = |_: &Url| -> Answer { Ok(Some(json!({}))) };
    assert!(readers.read(Provider::Google, "home", "inbox", &View::default(), &mail, &empty, &|_: &[Url]| panic!("asked")).unwrap().is_empty());

    // The 25 known IDs come from a new inbox request, but need no headers.
    let again = readers.read(Provider::Google, "home", "inbox", &View::default(), &mail, &list, &|_: &[Url]| panic!("asked for known mail")).unwrap();
    assert_eq!(again, mail);
    assert_eq!(*asked.lock().unwrap(), [1, 1, 1, 25, 1, 1, 1]);

    // Membership and ties follow the current list, not the old one. Ask only for the newcomer.
    let changed = |_: &Url| Ok(Some(json!({ "messages": [{ "id": "m2" }, { "id": "new" }, { "id": "m0" }] })));
    let only_new = |urls: &[Url]| {
        assert_eq!(urls.len(), 1);
        assert!(urls[0].path().ends_with("/new"));
        Ok(vec![Some(message("new", "new subject", "1"))])
    };
    let changed = readers.read(Provider::Google, "home", "inbox", &View::default(), &mail, &changed, &only_new).unwrap();
    assert_eq!([&changed[0].id, &changed[1].id, &changed[2].id], ["m2", "new", "m0"]);
    assert_eq!((&changed[0].subject, &changed[2].from), (&mail[2].subject, &mail[0].from));

    // A revoked widget can't get an old copy, even when no headers would be needed.
    readers.stop(Provider::Google, "home", "inbox");
    assert!(readers.read(Provider::Google, "home", "inbox", &View::default(), &mail,
        &|_: &Url| panic!("asked after revocation"), &|_: &[Url]| panic!("asked after revocation")).is_err());
}

#[test]
fn folders_and_searches_ask_for_the_right_emails() {
    let view = |folder: &str, search: Option<&str>, pages| View::read(Some(folder), search, pages).unwrap();
    let asks = |provider: Provider, may: May, view: &View| -> Vec<String> {
        let readers = inbox::Readers::default();
        readers.connected(provider, "home", may, &[("inbox".into(), may)]);
        let asked = Mutex::new(vec![]);
        let get = |url: &Url| -> Answer { asked.lock().unwrap().push(format!("{}?{}", url.path(), url.query_pairs().filter(|(k, _)| k != "fields" && k != "$select").map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"))); Ok(Some(json!({}))) };
        let _ = readers.read(provider, "home", "inbox", view, &[], &get, &|_: &[Url]| panic!("asked"));
        let mut asked = asked.into_inner().unwrap();
        asked.sort();
        asked
    };
    let gmail = |rest: &[&str]| -> Vec<String> { rest.iter().map(|r| format!("/gmail/v1/users/me/messages?{r}")).collect() };
    let (google, outlook) = (Provider::Google, Provider::Microsoft);
    assert_eq!(asks(google, see(), &view("unread", None, None)), gmail(&["labelIds=INBOX&labelIds=UNREAD&labelIds=STARRED&maxResults=25", "labelIds=INBOX&labelIds=UNREAD&maxResults=25", "labelIds=INBOX&labelIds=UNREAD&maxResults=25"]));
    assert_eq!(asks(google, see(), &view("archive", None, Some(3))), gmail(&["labelIds=STARRED&maxResults=75", "labelIds=UNREAD&maxResults=75", "maxResults=75"]));
    assert!(asks(google, see(), &view("trash", None, None)).iter().all(|a| a.contains("labelIds=TRASH") && a.contains("includeSpamTrash=true")));
    assert!(asks(google, see(), &view("id:Label_1", None, Some(900))).iter().all(|a| a.contains("labelIds=Label_1") && a.contains("maxResults=200")));
    assert_eq!(asks(outlook, see(), &view("id:AAMk=", None, None)), ["/v1.0/me/mailFolders/AAMk=/messages?$top=25&$orderby=receivedDateTime desc"]);
    assert_eq!(asks(outlook, see(), &view("starred", None, None)), ["/v1.0/me/messages?$top=25&$filter=receivedDateTime ge 1970-01-01T00:00:00Z and flag/flagStatus eq 'flagged'&$orderby=receivedDateTime desc"]);
    // a search needs the right to open emails: what it finds tells what's in them
    let (open, find) = (May::of(&[Can::MailSee, Can::MailOpen]), view("inbox", Some(" from:ann \"x\"\n"), None));
    assert!(asks(google, see(), &find).is_empty() && asks(outlook, see(), &find).is_empty());
    assert!(asks(google, open, &find).iter().all(|a| a.contains("q=from:ann \"x\"")));
    assert_eq!(asks(outlook, open, &find), ["/v1.0/me/mailFolders/inbox/messages?$top=25&$search=\"from:ann  x \""]);
    for odd in ["", "id:", "id:../x", "id:a/b", "INBOX", "everything"] { assert!(View::read(Some(odd), None, None).is_none(), "{odd}"); }
    assert_eq!(View::read(None, Some("  "), Some(0)), Some(View::default()));
    assert_eq!(view("sent", None, None).folder, Folder::Sent);
    // your own folders by name, without the provider's
    assert_eq!(inbox::named(google, &json!({ "labels": [{ "id": "INBOX", "name": "INBOX", "type": "system" }, { "id": "Label_1", "name": "Work\n", "type": "user" }, { "id": "a/b", "name": "x", "type": "user" }] })), [json!({ "id": "id:Label_1", "name": "Work" })]);
    assert_eq!(inbox::named(outlook, &json!({ "value": [{ "id": "a", "displayName": "Inbox" }, { "id": "b", "displayName": "Trips" }] })), [json!({ "id": "id:b", "name": "Trips" })]);
}

#[test]
fn sorting_mail_needs_its_own_permission_and_can_always_be_undone() {
    let all = May::of(&[Can::MailSee, Can::MailChange]);
    let mark = |what: Value| -> Mark { serde_json::from_value(what).unwrap() };
    for provider in Provider::ALL {
        let readers = inbox::Readers::default();
        readers.connected(provider, "home", all, &[("sorts".into(), all), ("list".into(), see())]);
        let act = |who: &str, mark: &Mark| {
            let asked = Mutex::new(None);
            let done = readers.act(provider, "home", who, Act::Mark { message: "m", mark }, &|method, url, body| { *asked.lock().unwrap() = Some((method, url.path().to_string(), body.cloned().unwrap_or_default())); Ok(None) });
            let asked = asked.into_inner().unwrap();
            assert_eq!(done.is_ok(), asked.is_some());
            asked
        };
        assert!(act("list", &Mark::Read).is_none() && act("sorts", &mark(json!({ "as": "move", "to": "../x" }))).is_none());
        let moved = mark(json!({ "as": "move", "to": "Label_1" }));
        if provider == Provider::Google {
            let path = "/gmail/v1/users/me/messages/m/modify".to_string();
            assert_eq!(act("sorts", &mark(json!({ "as": "read" }))).unwrap(), (Method::Post, path.clone(), json!({ "addLabelIds": [], "removeLabelIds": ["UNREAD"] })));
            assert_eq!(act("sorts", &Mark::Inbox).unwrap().2, json!({ "addLabelIds": ["INBOX"], "removeLabelIds": ["SPAM", "TRASH"] }));
            assert_eq!(act("sorts", &moved).unwrap().2, json!({ "addLabelIds": ["Label_1"], "removeLabelIds": ["INBOX"] }));
        } else {
            assert_eq!(act("sorts", &Mark::Star).unwrap(), (Method::Patch, "/v1.0/me/messages/m".into(), json!({ "flag": { "flagStatus": "flagged" } })));
            assert_eq!(act("sorts", &Mark::Archive).unwrap(), (Method::Post, "/v1.0/me/messages/m/move".into(), json!({ "destinationId": "archive" })));
            assert_eq!(act("sorts", &moved).unwrap().2, json!({ "destinationId": "Label_1" }));
        }
    }
    assert!(serde_json::from_value::<Mark>(json!({ "as": "gone" })).is_err());
    // an Outlook answer goes by the email it's about
    let (readers, send, letter) = (inbox::Readers::default(), May::of(&[Can::MailSend]), json!({}));
    readers.connected(Provider::Microsoft, "home", send, &[("w".into(), send)]);
    for (kind, last) in [(Kind::Reply, "reply"), (Kind::ReplyAll, "replyAll"), (Kind::Forward, "forward")] {
        let path = Mutex::new(String::new());
        readers.act(Provider::Microsoft, "home", "w", Act::Send { answers: Some((kind, "m")), letter: &letter }, &|_, url, _| { *path.lock().unwrap() = url.path().into(); Ok(None) }).unwrap();
        assert_eq!(path.into_inner().unwrap(), format!("/v1.0/me/messages/m/{last}"));
    }
    // files of an email need the right to open it
    for (may, can) in [(see(), false), (May::of(&[Can::MailSee, Can::MailOpen]), true)] {
        readers.connected(Provider::Google, "home", may, &[("w".into(), may)]);
        assert_eq!(readers.act(Provider::Google, "home", "w", Act::File { message: "m", file: "f" }, &|_, url, _| { assert_eq!(url.path(), "/gmail/v1/users/me/messages/m/attachments/f"); Ok(Some(json!({}))) }).is_ok(), can);
    }
}

#[test]
fn disconnecting_while_an_inbox_is_read_hands_nothing_over() {
    let home = key(Service::Mail, "home", "inbox", Resource::Inbox);
    let connect = |broker: &mut Broker| {
        assert!(broker.connect(home.account.clone(), &[Scope::GmailHeaders]) && broker.grant(home.clone(), &[Capability::View]));
    };
    // after the list; during the last message; and then connected again before it ends
    for (at, again) in [("messages", false), ("m", false), ("m", true)] {
        let broker = Mutex::new(Broker::default());
        connect(&mut *broker.lock().unwrap());
        let get = |url: &Url| -> Answer {
            let last = url.path_segments().unwrap().next_back().unwrap();
            if last == at {
                let mut broker = broker.lock().unwrap();
                broker.disconnect(&home.account);
                if again { connect(&mut *broker); }
            }
            Ok(Some(if last == "m" { message("a", "b", "1") } else { json!({ "messages": [{ "id": "m" }] }) }))
        };
        let result = inbox::read(&broker, &home, &View::default(), &[], &get, &|urls: &[Url]| each(&get, urls), |_, _| panic!("mail after a disconnect"));
        assert!(result.is_err());
    }
    // never allowed: Google isn't even asked
    let nobody = Mutex::new(Broker::default());
    assert!(inbox::read(&nobody, &home, &View::default(), &[], &|_: &Url| panic!("asked"), &|_: &[Url]| panic!("asked"), |_, _| panic!("given")).is_err());
}

fn events() -> May { May::of(&[Can::CalendarSee]) }

#[test]
fn tasks_only_read_the_lists_you_chose_and_drop_provider_details() {
    let tasks = task_lists::TaskLists::default();
    let see_tasks = May::of(&[Can::TasksSee]);
    let never = |_: &Url| -> Answer { panic!("asked without permission") };
    tasks.connected("home", see(), &[("widget".into(), see_tasks, vec!["old".into()])]);
    assert!(tasks.choices("home", "widget", &never).is_err());
    tasks.connected("home", see_tasks, &[("widget".into(), see_tasks, vec![])]);
    assert!(tasks.tasks("home", "widget", "old", &never).is_err());
    let picker = |url: &Url| -> Answer {
        assert_eq!(url.host_str(), Some("tasks.googleapis.com"));
        assert!(url.path().ends_with("/lists"));
        if url.query_pairs().any(|(k, v)| k == "pageToken" && v == "p&2") {
            return Ok(Some(json!({ "items": [{ "id": "chosen", "title": "Chosen" }] })));
        }
        Ok(Some(json!({ "items": [{ "id": "old", "title": "Old" }, { "id": "@default", "title": "Alias" }], "nextPageToken": "p&2" })))
    };
    let choices = tasks.choices("home", "widget", &picker).unwrap();
    assert_eq!(choices.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["old", "chosen"]);
    tasks.allow("home", "widget", see_tasks, &["old".into(), "chosen".into()]);
    assert!(tasks.may("home", "widget", "old") && tasks.may("home", "widget", "chosen"));
    tasks.allow("home", "widget", see_tasks, &["chosen".into()]);
    assert!(tasks.tasks("home", "widget", "old", &never).is_err());
    assert!(tasks.tasks("other", "widget", "chosen", &never).is_err());
    assert!(tasks.tasks("home", "other-widget", "chosen", &never).is_err());
    let view = tasks.tasks("home", "widget", "chosen", &|url: &Url| {
        assert_eq!(url.path(), "/tasks/v1/lists/chosen/tasks");
        assert!(url.query_pairs().any(|(k, v)| k == "fields" && v == "nextPageToken,items(id,title,status,due,notes,parent,position)"));
        Ok(Some(json!({ "items": [
            { "id": "t1", "title": "<b>Test</b>", "status": "needsAction", "due": "2030-04-15T00:00:00Z", "notes": "one\ntwo", "position": "01", "selfLink": "secret" },
            { "id": "t2", "title": "Complete", "status": "completed", "parent": "t1", "position": "00" },
            { "id": "t3", "title": "Deleted", "status": "needsAction", "deleted": true },
            { "title": "No id", "status": "needsAction" },
        ] })))
    }).unwrap();
    assert_eq!(serde_json::to_value(view.tasks).unwrap(), json!([
        { "id": "t1", "title": "<b>Test</b>", "notes": "one\ntwo", "due": "2030-04-15", "completed": false, "parent": null, "position": "01" },
        { "id": "t2", "title": "Complete", "notes": "", "due": null, "completed": true, "parent": "t1", "position": "00" },
    ]));
    assert!(tasks.tasks("home", "widget", "chosen", &|_: &Url| {
        tasks.stop("home", "widget");
        Ok(Some(json!({ "items": [{ "title": "Late", "status": "completed" }] })))
    }).is_err());
}
fn now() -> chrono::DateTime<chrono::Utc> { chrono::DateTime::parse_from_rfc3339("2026-04-01T10:00:00Z").unwrap().to_utc() }
fn chose(who: &str, calendar: Option<&str>) -> agenda::Part { (who.into(), events(), calendar.map(str::to_string).into_iter().collect()) }
fn soon() -> agenda::Span { agenda::Span::coming(now()) }

#[test]
fn a_widget_sees_only_the_calendar_you_chose_and_never_the_list() {
    let calendars = agenda::Calendars::default();
    let asked = Mutex::new(vec![]);
    let get = |url: &Url| -> Answer { asked.lock().unwrap().push(url.clone()); Ok(Some(json!({ "items": [] }))) };
    let sees = |subject: &str, who: &str, calendar: &str| {
        let could = calendars.may(subject, who, calendar);
        assert_eq!(calendars.agenda(subject, who, calendar, soon(), &get).is_ok(), could);
        could
    };
    calendars.connected("home", events(), &[chose("a", Some("one@example.invalid")), chose("b", Some("two")), chose("c", None), ("mail".into(), see(), vec!["one@example.invalid".into()])]);
    assert!(sees("home", "a", "one@example.invalid") && sees("home", "b", "two"));
    for (subject, who, calendar) in [("home", "a", "two"), ("home", "b", "one@example.invalid"), ("home", "c", "two"), ("home", "mail", "one@example.invalid"), ("work", "a", "one@example.invalid"), ("home", "a", "primary"), ("home", "a", "../one")] {
        assert!(!sees(subject, who, calendar), "{who} {calendar}");
    }
    // the list is for Luna, for a widget that may see a calendar at all
    assert!(calendars.choices("home", "c", &get).is_ok() && calendars.choices("home", "mail", &get).is_err());
    let list = Key { account: Account { provider: Provider::Google, service: Service::Calendar, subject: "x".into() }, widget: "w".into(), resource: Resource::Calendars };
    let mut broker = Broker::default();
    assert!(broker.connect(list.account.clone(), &[Scope::CalendarList, Scope::CalendarEvents]) && broker.grant(list.clone(), &[Capability::Choose, Capability::View]));
    assert!(broker.plan(&list, Caller::Widget("w"), Request::ReadCalendars { page: None }).is_none(), "a widget can't ask for it itself");
    // choosing another one ends the first; taking access away ends both
    calendars.allow("home", "a", events(), &["two".into(), "one@example.invalid".into()]);
    assert!(sees("home", "a", "two") && sees("home", "a", "one@example.invalid"), "several side by side");
    calendars.allow("home", "a", events(), &["two".into()]);
    assert!(sees("home", "a", "two") && !sees("home", "a", "one@example.invalid"));
    calendars.stop("home", "a");
    assert!(!sees("home", "a", "two") && sees("home", "b", "two") && calendars.choices("home", "a", &get).is_err());
    for bad in ["primary", "", "a/b", "a?b", "a#b", "..", "https://example.invalid"] {
        calendars.allow("home", "a", events(), &[bad.into()]);
        assert!(!sees("home", "a", bad), "{bad}");
    }
    // the account no longer allows it, or has gone
    calendars.connected("home", see(), &[chose("b", Some("two"))]);
    assert!(!sees("home", "b", "two"));
    calendars.connected("home", events(), &[chose("b", Some("two"))]);
    calendars.disconnected("home");
    assert!(!sees("home", "b", "two"));

    let asked = asked.into_inner().unwrap();
    let query = |url: &Url| url.query_pairs().into_owned().collect::<std::collections::BTreeMap<_, _>>();
    let first = asked.iter().find(|u| u.path().ends_with("/events")).unwrap();
    assert_eq!((first.host_str(), first.path()), (Some("www.googleapis.com"), "/calendar/v3/calendars/one@example.invalid/events"));
    let q = query(first);
    assert_eq!((q["timeMin"].as_str(), q["timeMax"].as_str(), q["singleEvents"].as_str(), q["orderBy"].as_str()), ("2026-04-01T10:00:00Z", "2026-05-01T10:00:00Z", "true", "startTime"));
    assert!(!q["fields"].contains("Link") && !q["fields"].contains("conference") && !q.contains_key("q"));
    let list = asked.iter().find(|u| u.path().ends_with("/calendarList")).unwrap();
    assert_eq!(query(list)["minAccessRole"], "owner");
}

#[test]
fn a_calendar_list_has_only_your_own_by_name_over_several_answers() {
    let calendars = agenda::Calendars::default();
    calendars.connected("home", events(), &[chose("w", None)]);
    let found = calendars.choices("home", "w", &|url: &Url| {
        let page = url.query_pairs().find(|(k, _)| k == "pageToken").map(|(_, v)| v.into_owned());
        Ok(Some(match page.as_deref() {
            None => json!({ "nextPageToken": "a&fields=x", "items": [
                { "id": "one@example.invalid", "summary": "Original", "summaryOverride": " Mine\n", "accessRole": "owner" },
                { "id": "shared", "summary": "Shared", "accessRole": "writer" }, { "id": "gone", "accessRole": "owner", "deleted": true },
                { "id": "primary", "accessRole": "owner" }, { "id": "a/b", "accessRole": "owner" }, { "accessRole": "owner" }] }),
            Some("a&fields=x") => json!({ "items": [{ "id": "two", "summary": "\u{202e}", "accessRole": "owner" }] }),
            other => panic!("{other:?}"),
        }))
    }).unwrap();
    let one = |id: &str, title: &str| agenda::Calendar { id: id.into(), title: title.into() };
    assert_eq!(found, [one("one@example.invalid", "Mine"), one("two", "Unnamed calendar")]);
}

#[test]
fn events_come_without_who_was_invited_and_are_bounded() {
    let calendars = agenda::Calendars::default();
    calendars.connected("home", events(), &[chose("w", Some("c"))]);
    let timed = |title: &str, a: &str, b: &str| json!({ "id": "e1", "summary": title, "start": { "dateTime": a }, "end": { "dateTime": b },
        "description": "Bring<br>boots", "location": "Pitch\n2", "attendees": [{ "self": true, "email": "FAKE_TEXT" }, { "email": "FAKE_TEXT" }], "htmlLink": "FAKE_TEXT", "organizer": { "self": true, "email": "FAKE_TEXT" } });
    let (a, b) = ("2026-04-02T10:00:00+02:00", "2026-04-02T11:00:00+02:00");
    let got = calendars.agenda("home", "w", "c", soon(), &|_: &Url| Ok(Some(json!({ "items": [
        timed("Coffee\n", a, b), { "id": "e2_1", "recurringEventId": "e2", "summary": "Trip", "start": { "date": "2026-04-03" }, "end": { "date": "2026-04-05" }, "organizer": { "email": "FAKE_TEXT" } },
        { "id": "e3", "eventType": "birthday", "start": { "dateTime": a }, "end": { "dateTime": a } },
        timed("Backwards", b, a), { "id": "x", "summary": "Mixed", "start": { "date": "2026-04-03" }, "end": { "dateTime": b } }, { "summary": "No id", "start": { "dateTime": a }, "end": { "dateTime": b } },
        { "id": "x", "summary": "Off", "status": "cancelled", "start": { "dateTime": a }, "end": { "dateTime": b } }, { "id": "x", "summary": "No time" }, timed("Odd", "tomorrow", b)] })))).unwrap();
    assert_eq!(serde_json::to_value(&got.events).unwrap(), json!([
        { "id": "e1", "title": "Coffee", "start": a, "end": b, "allDay": false, "location": "Pitch 2", "notes": "Bring\nboots", "yours": true, "guests": 1 },
        { "id": "e2_1", "title": "Trip", "start": "2026-04-03", "end": "2026-04-05", "allDay": true, "location": "", "notes": "", "yours": false, "guests": 0 },
        { "id": "e3", "title": "(No title)", "start": a, "end": a, "allDay": false, "location": "", "notes": "", "yours": false, "guests": 0 }]));
    assert_eq!((got.more, got.events[1].series.as_deref()), (false, Some("e2")));
    // other days, when they make sense
    assert_eq!(agenda::Span::read("2026-04-01T00:00:00+02:00", "2026-05-01T00:00:00+02:00").unwrap().from.to_rfc3339(), "2026-03-31T22:00:00+00:00");
    for (from, to) in [("", ""), ("2026-04-01", "2026-05-01"), ("2026-05-01T00:00:00Z", "2026-04-01T00:00:00Z"), ("2026-04-01T00:00:00Z", "2027-05-01T00:00:00Z")] {
        assert!(agenda::Span::read(from, to).is_none(), "{from}");
    }

    // Google goes on and on: Luna doesn't
    let (asked, empty) = (Mutex::new(0), Mutex::new(0));
    let many = calendars.agenda("home", "w", "c", soon(), &|_: &Url| { *asked.lock().unwrap() += 1; Ok(Some(json!({ "nextPageToken": "x", "items": vec![timed("x", a, b); 60] }))) }).unwrap();
    assert_eq!((many.events.len(), many.more, *asked.lock().unwrap()), (100, true, 2));
    let none = calendars.agenda("home", "w", "c", soon(), &|_: &Url| { *empty.lock().unwrap() += 1; Ok(Some(json!({ "nextPageToken": "x" }))) }).unwrap();
    assert!(none.events.is_empty() && none.more && *empty.lock().unwrap() == 5);
    assert!(calendars.agenda("home", "w", "c", soon(), &|_: &Url| Ok(None)).unwrap_err().contains("isn't there any more"));
}

#[test]
fn events_change_only_in_the_calendars_you_chose_and_only_as_you_allowed() {
    let calendars = agenda::Calendars::default();
    let (edit, all) = (May::of(&[Can::CalendarSee, Can::CalendarChange]), May::of(&[Can::CalendarSee, Can::CalendarChange, Can::CalendarDelete]));
    calendars.connected("home", all, &[("reads".into(), events(), vec!["a".into()]), ("edits".into(), edit, vec!["a".into(), "b@x.invalid".into()]), ("all".into(), all, vec!["a".into()])]);
    assert!(calendars.may("home", "reads", "a"), "the right to change them covers seeing them");
    let ask = |who: &str, calendar: &str, what: Value, confirmed: bool| {
        let mut asked = None;
        let change: events::Change = serde_json::from_value(what).unwrap();
        let done = calendars.change("home", who, calendar, &change, confirmed, "refused", |method, url, body| {
            asked = Some((method, url.path().to_string(), url.query().unwrap_or("").to_string(), body.cloned().unwrap_or_default()));
            Ok(())
        });
        assert_eq!(done.is_ok(), asked.is_some());
        asked
    };
    let add = |more: Value| {
        let mut fields = json!({ "title": "Derby", "start": "2030-04-15T19:30", "end": "2030-04-15T21:30", "zone": "Asia/Singapore" });
        for (k, v) in more.as_object().unwrap() { fields[k] = v.clone(); }
        json!({ "do": "create", "fields": fields })
    };
    let events = "/calendar/v3/calendars/a/events";
    assert_eq!(ask("edits", "a", add(json!({ "notes": "a\r\nb", "location": "Pitch 2", "repeat": { "every": "weekday", "times": 10 } })), false).unwrap(), (Method::Post, events.into(), "sendUpdates=none".into(),
        json!({ "summary": "Derby", "description": "a\nb", "location": "Pitch 2", "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=10"],
            "start": { "dateTime": "2030-04-15T19:30:00", "timeZone": "Asia/Singapore" }, "end": { "dateTime": "2030-04-15T21:30:00", "timeZone": "Asia/Singapore" } })));
    assert_eq!(ask("edits", "a", json!({ "do": "create", "fields": { "title": "Trip", "start": "2030-04-15", "end": "2030-04-17" } }), false).unwrap().3["start"], json!({ "date": "2030-04-15" }));
    // (from a time to all day: the time has to go)
    assert_eq!(ask("edits", "a", json!({ "do": "edit", "event": "e", "fields": { "start": "2030-04-15", "end": "2030-04-16" } }), false).unwrap(), (Method::Patch, format!("{events}/e"), "sendUpdates=none".into(),
        json!({ "start": { "date": "2030-04-15", "dateTime": null, "timeZone": null }, "end": { "date": "2030-04-16", "dateTime": null, "timeZone": null } })));
    assert_eq!(ask("edits", "a", json!({ "do": "edit", "event": "e", "all": true, "fields": { "location": "" } }), false).unwrap().3, json!({ "location": "" }));
    let moved = json!({ "do": "move", "event": "e", "to": "b@x.invalid" });
    assert_eq!(ask("edits", "a", moved.clone(), false).unwrap(), (Method::Post, format!("{events}/e/move"), "destination=b%40x.invalid&sendUpdates=none".into(), Value::Null));
    let delete = || json!({ "do": "delete", "event": "e" });
    assert_eq!(ask("all", "a", delete(), true).unwrap().0, Method::Delete);

    // not its part, not its calendar, or not asked about first
    assert!(ask("reads", "a", add(json!({})), true).is_none() && ask("edits", "a", delete(), true).is_none() && ask("all", "a", delete(), false).is_none());
    assert!(ask("all", "b@x.invalid", add(json!({})), true).is_none() && ask("all", "a", moved, true).is_none() && ask("edits", "primary", add(json!({})), false).is_none());
    // nothing that isn't an event
    for more in [json!({ "title": " " }), json!({ "title": "a\nb" }), json!({ "start": "2030-04-16T00:00" }), json!({ "start": "2030-04-15" }), json!({ "end": null }), json!({ "zone": null }), json!({ "zone": "x y" }), json!({ "repeat": { "every": "day", "times": 1 } })] {
        assert!(ask("edits", "a", add(more.clone()), false).is_none(), "{more}");
    }
    assert!(ask("edits", "a", json!({ "do": "edit", "event": "../b", "fields": { "title": "x" } }), false).is_none() && ask("edits", "a", json!({ "do": "edit", "event": "e", "fields": {} }), false).is_none());
    assert!(ask("edits", "a", json!({ "do": "edit", "event": "e", "all": true, "fields": { "start": "2030-04-15", "end": "2030-04-16" } }), false).is_none(), "a whole series doesn't move to one event's day");
    assert!(serde_json::from_value::<events::Change>(json!({ "do": "create", "fields": { "attendees": [] } })).is_err());
}

#[test]
fn a_calendar_taken_away_while_google_answers_hands_nothing_over() {
    for again in [false, true] {
        for page in [0, 1] {
            let calendars = agenda::Calendars::default();
            calendars.connected("home", events(), &[chose("w", Some("c"))]);
            let asked = Mutex::new(0);
            let got = calendars.agenda("home", "w", "c", soon(), &|_: &Url| {
                let mut n = asked.lock().unwrap();
                if *n == page {
                    calendars.stop("home", "w");
                    if again { calendars.allow("home", "w", events(), &["c".into()]); }
                }
                *n += 1;
                Ok(Some(if *n == 1 { json!({ "nextPageToken": "x", "items": [] }) } else { json!({ "items": [] }) }))
            });
            assert!(got.is_err() && *asked.lock().unwrap() == page + 1, "{again} {page}");
        }
    }
}

fn key(service: Service, account: &str, widget: &str, resource: Resource) -> Key {
    Key {
        account: Account {
            provider: Provider::Google,
            service,
            subject: account.into(),
        },
        widget: widget.into(),
        resource,
    }
}

#[test]
fn gmail_multiple_accounts_and_services_are_independent() {
    let mut broker = Broker::default();
    let personal = key(Service::Mail, "personal", "inbox", Resource::Inbox);
    let work = key(Service::Mail, "work", "work-inbox", Resource::Inbox);
    let tasks = key(
        Service::Tasks,
        "personal",
        "todo",
        Resource::TaskList("list-id".into()),
    );
    assert!(!broker.connect(
        personal.account.clone(),
        &[Scope::GmailHeaders, Scope::TasksRead]
    ));
    for (key, scope) in [
        (&personal, Scope::GmailHeaders),
        (&work, Scope::GmailHeaders),
        (&tasks, Scope::TasksRead),
    ] {
        assert!(broker.connect(key.account.clone(), &[scope]));
        assert!(broker.grant(key.clone(), &[Capability::View]));
    }
    let inbox = || Request::Gmail(gmail::Action::List(gmail::Inbox::Recent));
    assert!(broker
        .plan(&work, Caller::Widget("inbox"), inbox())
        .is_none());
    assert!(broker.plan(&personal, Caller::Untrusted, inbox()).is_none());
    assert!(broker
        .plan(&tasks, Caller::Widget("todo"), inbox())
        .is_none());
    let plan = broker
        .plan(&personal, Caller::Widget("inbox"), inbox())
        .unwrap();
    let sent = broker.dispatch(plan).unwrap();
    broker.disconnect(&personal.account);
    assert!(!broker.deliver(sent, (), |_, _| panic!("reply after disconnect")));
    assert!(broker
        .plan(&work, Caller::Widget("work-inbox"), inbox())
        .is_some());
    assert!(broker
        .plan(
            &tasks,
            Caller::Widget("todo"),
            Request::ReadTasks
        )
        .is_some());
}

#[test]
fn shared_reads_keep_providers_accounts_services_and_widgets_separate() {
    let mut broker = Broker::default();
    let personal = key(Service::Mail, "personal", "inbox", Resource::Inbox);
    // Deliberately reuse the subject and widget ID across providers.
    let mut outlook = personal.clone();
    outlook.account.provider = Provider::Microsoft;
    let mut work = outlook.clone();
    work.account.subject = "work".into();
    let mut todo = key(Service::Tasks, "personal", "todo", Resource::TaskList("chosen".into()));
    let google_todo = todo.clone();
    todo.account.provider = Provider::Microsoft;
    let inbox = Caller::Widget("inbox");
    let tasks = Caller::Widget("todo");
    assert!(!broker.connect(outlook.account.clone(), &[Scope::GmailHeaders]));
    assert!(!broker.connect(todo.account.clone(), &[Scope::MicrosoftMailBasic]));
    for (binding, scope) in [
        (&personal, Scope::GmailHeaders),
        (&outlook, Scope::MicrosoftMailBasic),
        (&work, Scope::MicrosoftMailBasic),
        (&google_todo, Scope::TasksRead),
        (&todo, Scope::MicrosoftTasksRead),
    ] {
        assert!(broker.connect(binding.account.clone(), &[scope]));
    }
    for binding in [&personal, &outlook, &google_todo, &todo] {
        assert!(broker.grant(binding.clone(), &[Capability::View]));
    }
    assert!(broker.plan(&work, inbox, Request::ReadInbox).is_none());
    assert!(broker.plan(&outlook, Caller::Untrusted, Request::ReadInbox).is_none());
    assert!(broker.plan(&outlook, tasks, Request::ReadInbox).is_none());
    assert!(broker.plan(&todo, tasks, Request::ReadInbox).is_none());
    assert!(broker.plan(&outlook, inbox, Request::Gmail(gmail::Action::List(gmail::Inbox::Recent))).is_none());
    let mut other_list = todo.clone();
    other_list.resource = Resource::TaskList("not-chosen".into());
    assert!(broker.plan(&other_list, tasks, Request::ReadTasks).is_none());

    for (binding, caller, request, host, path) in [
        (&personal, inbox, Request::ReadInbox, "gmail.googleapis.com", "/gmail/v1/users/me/messages"),
        (&outlook, inbox, Request::ReadInbox, "graph.microsoft.com", "/v1.0/me/mailFolders/inbox/messages"),
        (&google_todo, tasks, Request::ReadTasks, "tasks.googleapis.com", "/tasks/v1/lists/chosen/tasks"),
        (&todo, tasks, Request::ReadTasks, "graph.microsoft.com", "/v1.0/me/todo/lists/chosen/tasks"),
    ] {
        let plan = broker.plan(binding, caller, request).unwrap();
        assert_eq!(plan.route.url.host_str(), Some(host));
        assert_eq!(plan.route.url.path(), path);
        assert_eq!(plan.route.method, Method::Get);
        assert!(plan.route.body.is_none());
    }
    let planned = broker.plan(&outlook, inbox, Request::ReadInbox).unwrap();
    let sent = broker.dispatch(broker.plan(&outlook, inbox, Request::ReadInbox).unwrap()).unwrap();
    broker.revoke(&outlook);
    assert!(broker.dispatch(planned).is_none());
    assert!(broker.grant(outlook.clone(), &[Capability::View]));
    assert!(!broker.deliver(sent, (), |_, _| panic!("reply from old grant")));
    assert!(broker.grant(work.clone(), &[Capability::View]));
    let microsoft = broker.dispatch(broker.plan(&outlook, inbox, Request::ReadInbox).unwrap()).unwrap();
    broker.disconnect(&outlook.account);
    assert!(broker.connect(outlook.account.clone(), &[Scope::MicrosoftMailBasic]));
    assert!(!broker.deliver(microsoft, (), |_, _| panic!("reply from old connection")));
    assert!(broker.plan(&outlook, inbox, Request::ReadInbox).is_none());
    assert!(broker.plan(&work, inbox, Request::ReadInbox).is_some());
    assert!(broker.plan(&personal, inbox, Request::ReadInbox).is_some());
    assert!(broker.plan(&todo, tasks, Request::ReadTasks).is_some());
}

#[test]
fn fake_inbox_replies_reach_only_their_original_binding() {
    let mut broker = Broker::default();
    let home = key(Service::Mail, "home", "inbox", Resource::Inbox);
    let work = key(Service::Mail, "work", "inbox", Resource::Inbox);
    let other = key(Service::Mail, "home", "other-inbox", Resource::Inbox);
    for binding in [&home, &work] {
        assert!(broker.connect(binding.account.clone(), &[Scope::GmailHeaders]));
        assert!(broker.grant(binding.clone(), &[Capability::View]));
    }
    assert!(broker.plan(&other, Caller::Widget("other-inbox"), Request::ReadInbox).is_none());
    assert!(broker.plan(&home, Caller::Untrusted, Request::ReadInbox).is_none());
    assert!(broker.grant(other.clone(), &[Capability::View]));

    let send = |broker: &Broker, binding: &Key| {
        let plan = broker.plan(binding, Caller::Widget(&binding.widget), Request::ReadInbox).unwrap();
        broker.dispatch(plan).unwrap()
    };
    let old_grant = send(&broker, &home);
    let old_account = send(&broker, &other);
    let work_reply = send(&broker, &work);
    broker.revoke(&home);
    let mut received = Vec::new();
    let mut receive = |binding, subject| received.push((binding, subject));
    assert!(!broker.deliver(old_grant, "Fake: old home reply", &mut receive));
    assert!(broker.deliver(send(&broker, &other), "Fake: lunch", &mut receive));

    broker.disconnect(&home.account);
    assert!(broker.connect(home.account.clone(), &[Scope::GmailHeaders]));
    assert!(broker.grant(other.clone(), &[Capability::View]));
    assert!(!broker.deliver(old_account, "Fake: old shared reply", &mut receive));
    assert!(broker.deliver(work_reply, "Fake: work meeting", &mut receive));
    assert!(broker.deliver(send(&broker, &other), "Fake: library visit", &mut receive));
    assert_eq!(received, vec![
        (other.clone(), "Fake: lunch"),
        (work, "Fake: work meeting"),
        (other, "Fake: library visit"),
    ]);
}

#[test]
fn gmail_view_filters_are_gets_and_inbox_changes_require_matching_scope_and_confirmation() {
    use gmail::{Action, Inbox};
    let mut broker = Broker::default();
    let key = key(Service::Mail, "mail", "inbox", Resource::Inbox);
    assert!(broker.connect(key.account.clone(), &[Scope::GmailHeaders]));
    assert!(broker.grant(
        key.clone(),
        &[
            Capability::View,
            Capability::Modify,
            Capability::Filter,
            Capability::Content
        ]
    ));
    let plan = |broker: &Broker, caller, action| broker.plan(&key, caller, Request::Gmail(action));
    for (filter, expected) in [
        (Inbox::Unread, "UNREAD"),
        (Inbox::Important, "IMPORTANT"),
        (Inbox::Starred, "STARRED"),
    ] {
        let read = plan(&broker, Caller::Widget("inbox"), Action::List(filter)).unwrap();
        assert_eq!(read.route.method, Method::Get);
        assert_eq!(read.route.url.host_str(), Some("gmail.googleapis.com"));
        assert_eq!(read.route.url.path(), "/gmail/v1/users/me/messages");
        assert!(read
            .route
            .url
            .query_pairs()
            .any(|(k, v)| k == "labelIds" && v == expected));
        assert!(!read.route.url.query_pairs().any(|(k, _)| k == "q"));
        assert!(read.route.body.is_none());
    }
    let headers = plan(
        &broker,
        Caller::Widget("inbox"),
        Action::Headers("message-id"),
    )
    .unwrap();
    assert!(headers
        .route
        .url
        .query_pairs()
        .any(|(k, v)| k == "format" && v == "metadata"));
    let label = || Action::ApplyLabel {
        message: "message-id",
        label: "STARRED",
        apply: true,
    };
    let filter = || Action::CreateSenderFilter {
        sender: "boss@example.invalid",
        label: "Label_50",
    };
    assert!(plan(&broker, Caller::Confirmed("inbox"), label()).is_none());
    assert!(plan(&broker, Caller::Confirmed("inbox"), filter()).is_none());
    assert!(plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::PlainBody("message-id")
    )
    .is_none());

    assert!(broker.connect(
        key.account.clone(),
        &[Scope::GmailRead, Scope::GmailModify, Scope::GmailFilters]
    ));
    assert!(
        plan(&broker, Caller::Confirmed("inbox"), filter()).is_none(),
        "reconnecting does not restore widget grants"
    );
    assert!(broker.grant(
        key.clone(),
        &[
            Capability::View,
            Capability::Modify,
            Capability::Filter,
            Capability::Content
        ]
    ));
    assert!(plan(&broker, Caller::Widget("inbox"), label()).is_none());
    assert!(plan(
        &broker,
        Caller::Widget("inbox"),
        Action::PlainBody("message-id")
    )
    .is_none());
    let message = plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::PlainBody("message-id"),
    )
    .unwrap();
    assert!(message
        .route
        .url
        .query_pairs()
        .any(|(k, v)| k == "fields" && !v.contains("attachment")));
    let change = plan(&broker, Caller::Confirmed("inbox"), label()).unwrap();
    assert_eq!(change.route.method, Method::Post);
    assert_eq!(change.route.body.unwrap()["addLabelIds"][0], "STARRED");
    let make_filter = plan(&broker, Caller::Confirmed("inbox"), filter()).unwrap();
    assert_eq!(
        make_filter.route.url.path(),
        "/gmail/v1/users/me/settings/filters"
    );
    assert_eq!(
        make_filter.route.body.unwrap()["action"],
        serde_json::json!({"addLabelIds": ["Label_50"]})
    );
    assert!(plan(
        &broker,
        Caller::Confirmed("inbox"),
        Action::Headers("../settings/filters")
    )
    .is_none());
}

fn change(what: Value) -> tasks::Change { serde_json::from_value(what).unwrap() }

#[test]
fn tasks_change_only_in_the_lists_you_chose_and_only_as_you_allowed() {
    let lists = task_lists::TaskLists::default();
    let (see, edit, all) = (May::of(&[Can::TasksSee]), May::of(&[Can::TasksSee, Can::TasksChange]), May::of(&[Can::TasksSee, Can::TasksChange, Can::TasksDelete]));
    lists.connected("home", all, &[("reads".into(), see, vec!["a".into()]), ("edits".into(), edit, vec!["a".into(), "b".into()]), ("all".into(), all, vec!["a".into()])]);
    let ask = |who: &str, list: &str, what: Value, confirmed: bool| {
        let mut asked = None;
        let done = lists.change("home", who, list, &change(what), confirmed, "refused", |method, url, body| {
            asked = Some((method, url.path().to_string(), url.query().unwrap_or("").to_string(), body.cloned()));
            Ok(())
        });
        assert_eq!(done.is_ok(), asked.is_some());
        asked
    };
    let add = || json!({ "do": "create", "fields": { "title": "One", "notes": "a\r\nb", "due": "2030-04-15" }, "parent": "p", "previous": "q" });
    assert_eq!(ask("edits", "b", add(), false).unwrap(), (Method::Post, "/tasks/v1/lists/b/tasks".into(), "parent=p&previous=q".into(),
        Some(json!({ "title": "One", "notes": "a\nb", "due": "2030-04-15T00:00:00.000Z" }))));
    assert_eq!(ask("edits", "a", json!({ "do": "edit", "task": "t", "fields": { "due": "", "completed": true } }), false).unwrap(),
        (Method::Patch, "/tasks/v1/lists/a/tasks/t".into(), String::new(), Some(json!({ "due": null, "status": "completed" }))));
    assert_eq!(ask("edits", "a", json!({ "do": "move", "task": "t", "to": "b" }), false).unwrap(),
        (Method::Post, "/tasks/v1/lists/a/tasks/t/move".into(), "destinationTasklist=b".into(), None));
    assert_eq!(ask("edits", "", json!({ "do": "create-list", "title": "New" }), false).unwrap().1, "/tasks/v1/users/@me/lists");
    assert_eq!(ask("edits", "a", json!({ "do": "rename-list", "title": "New" }), false).unwrap().0, Method::Patch);
    let delete = || json!({ "do": "delete", "task": "t" });
    assert_eq!(ask("all", "a", delete(), true).unwrap(), (Method::Delete, "/tasks/v1/lists/a/tasks/t".into(), String::new(), None));
    assert_eq!(ask("all", "a", json!({ "do": "delete-list" }), true).unwrap().1, "/tasks/v1/users/@me/lists/a");

    // not its part, not its list, or not asked about first
    assert!(ask("reads", "a", add(), true).is_none() && ask("edits", "a", delete(), true).is_none());
    assert!(ask("all", "a", delete(), false).is_none() && ask("all", "a", json!({ "do": "delete-list" }), false).is_none());
    assert!(ask("all", "b", add(), true).is_none() && ask("all", "a", json!({ "do": "move", "task": "t", "to": "b" }), true).is_none());
    assert!(ask("edits", "@default", add(), false).is_none() && ask("nobody", "a", add(), true).is_none());
    // nothing that isn't a task
    for fields in [json!({}), json!({ "title": " " }), json!({ "title": "a\nb" }), json!({ "title": "a", "due": "2030-02-30" }), json!({ "title": "a", "due": "15 April" }), json!({ "title": "a", "notes": "\u{0}" }), json!({ "notes": "no title" })] {
        assert!(ask("edits", "a", json!({ "do": "create", "fields": fields }), false).is_none());
    }
    assert!(ask("edits", "a", json!({ "do": "edit", "task": "../b", "fields": { "title": "a" } }), false).is_none());
    assert!(serde_json::from_value::<tasks::Change>(json!({ "do": "edit", "task": "t", "fields": { "selfLink": "x" } })).is_err());
    // taken back
    lists.stop("home", "edits");
    assert!(ask("edits", "a", add(), false).is_none());
}

#[test]
fn drive_access_is_file_specific_and_revocation_is_per_grant() {
    use drive::Action;
    let mut broker = Broker::default();
    let file = key(
        Service::Drive,
        "drive",
        "project",
        Resource::PickedFile("approved-file".into()),
    );
    let second = Key {
        widget: "overview".into(),
        ..file.clone()
    };
    let other = Key {
        resource: Resource::PickedFile("other-file".into()),
        ..file.clone()
    };
    assert!(broker.connect(file.account.clone(), &[Scope::DriveFile]));
    assert!(broker.grant(
        file.clone(),
        &[Capability::View, Capability::Content, Capability::Modify]
    ));
    assert!(broker.grant(second.clone(), &[Capability::View]));
    let read = || Request::Drive(Action::Metadata);
    assert!(broker
        .plan(&other, Caller::Widget("project"), read())
        .is_none());
    let first = broker
        .plan(&file, Caller::Widget("project"), read())
        .unwrap();
    assert_eq!(
        first.route.url.as_str().split('?').next(),
        Some("https://www.googleapis.com/drive/v3/files/approved-file")
    );
    assert!(broker
        .plan(
            &file,
            Caller::Widget("project"),
            Request::Drive(Action::Download)
        )
        .is_none());
    for action in [
        Action::Download,
        Action::ExportText,
        Action::Rename { name: "New title" },
    ] {
        assert!(broker
            .plan(&file, Caller::Confirmed("project"), Request::Drive(action))
            .is_some());
    }
    broker.revoke(&file);
    assert!(broker.dispatch(first).is_none());
    assert!(broker
        .plan(&second, Caller::Widget("overview"), read())
        .is_some());
    assert_eq!(
        Scope::DriveFile.name(),
        "https://www.googleapis.com/auth/drive.file"
    );
    assert_eq!(
        Scope::GmailFilters.name(),
        "https://www.googleapis.com/auth/gmail.settings.basic"
    );
}
