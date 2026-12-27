#![cfg_attr(not(windows), allow(dead_code))]
//! Reminders: the to-dos on your lists that have a time, and Luna minding them for you,
//! whether the list is open or not.
//!
//! A time is written in the to-do itself, in words you and the agents can read and write:
//!
//!   - [ ] Renew passport (by 2026-12-05 17:00)    that day, at that time
//!   - [ ] Send the invoice (by 2026-12-05)        some time that day
//!   - [ ] Drink water (by 15:00)                  today
//!
//! Luna reads the lists of every bubble whose kind says it keeps a checklist (`"reminders":
//! "checklist"` in its kind.json), and as a time comes near she:
//!
//! - an hour before, says so ("Renew passport is due at 5pm.");
//! - ten minutes before, says how long is left, and starts leaping at your pointer and
//!   swatting at it, ears back; and she keeps at it, whatever you do, until it's ticked off
//!   (only her list open, or being held, gives you a moment's peace);
//! - when it's time, says so, and shows "Due" over her head until it's done.
//!
//! "Due" is the widget's to say, if it can: a kind with `bubble` and a background page you
//! allowed sets it itself (see widget_bubble.rs). Luna says it for any other checklist.
//!
//! Her "Due" bubble, or Luna herself while she's frantic, opens the list it's on.
//!
//! A to-do without a time has no moment to be minded at, so Luna minds the day instead:
//! the ones for today (those that repeat daily, or on a weekday, on one) she mentions once
//! in the morning ("Today: Stretch and Read."), and whatever is still left of them once in
//! the evening ("Still to do today: Read."). The rest she mentions now and then, with
//! what's left on your lists (see `lists` and companion.rs). Give one a day ("by friday")
//! and it's minded like any other: that morning, and "Due" once the day is over.
//!
//! A to-do can repeat, written before its time: (every day), (every weekday), (every
//! week) or (every month).
//!
//!   - [ ] Stretch (every day)
//!   - [ ] Drink water (every day) (by 15:00)      a time of day: each day it's back
//!   - [x] Water the plants (every week, done 2026-12-01)
//!   - [ ] Pay rent (every month) (by 2026-12-01)  a date moves on with it
//!
//! Ticked, it's done for now (Luna notes the day); it comes back, unticked, the next time
//! round: the next day, the next weekday, a week or a month on from that day, with any
//! date it has moved on to its next time. Luna does that herself (`today`), whether the
//! list is open or not, so the list, her reminders and the agents all agree.

use chrono::{Datelike, Duration as Span, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

/// A to-do with a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub text: String,
    pub at: NaiveDateTime,
    /// Only a day was given: some time that day.
    pub all_day: bool,
}

/// The to-dos still to do in a Markdown checklist that have a time (a weekday one only
/// on a weekday).
pub fn deadlines(list: &str, today: NaiveDate) -> Vec<Due> {
    list.lines()
        .filter_map(todo)
        .filter(|t| !t.done && !(t.repeat == Some(Repeat::Weekday) && !is_weekday(today)))
        .filter_map(|t| {
            let (at, all_day) = parse_by(t.by?, today)?;
            Some(Due { text: t.words.to_string(), at, all_day })
        })
        .collect()
}

/// What's left on one of your lists: its name, how many are still to do, and how many of
/// those are today's (a to-do that repeats daily, or on a weekday, or that's due today).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    pub name: String,
    pub all: u32,
    pub today: u32,
}

/// How many are still to do on a checklist (all of them, and today's).
pub fn left(name: &str, list: &str, today: NaiveDate) -> Left {
    let mut l = Left { name: name.to_string(), ..Default::default() };
    for t in list.lines().filter_map(todo).filter(|t| !t.done) {
        l.all += 1;
        let daily = matches!(t.repeat, Some(Repeat::Day)) || (t.repeat == Some(Repeat::Weekday) && is_weekday(today));
        let due_today = t.by.and_then(|b| parse_by(b, today)).is_some_and(|(at, _)| at.date() == today);
        l.today += (daily || due_today) as u32;
    }
    l
}

/// What's left on your lists now (as of Luna's last look), for her to mention.
pub fn lists() -> Vec<Left> {
    LISTS.lock().map(|l| l.clone()).unwrap_or_default()
}
static LISTS: Mutex<Vec<Left>> = Mutex::new(Vec::new());

/// "Renew passport (by 2026-12-05 17:00)" -> ("Renew passport", "2026-12-05 17:00").
pub fn split_by(todo: &str) -> Option<(&str, &str)> {
    let t = todo.trim_end();
    let open = t.rfind("(by ")?;
    let inner = t[open + 4..].strip_suffix(')')?;
    Some((t[..open].trim_end(), inner.trim()))
}

/// When "2026-12-05 17:00", "2026-12-05" or "17:00" is (and whether it's a whole day).
pub fn parse_by(by: &str, today: NaiveDate) -> Option<(NaiveDateTime, bool)> {
    let time = |s: &str| NaiveTime::parse_from_str(s, "%H:%M").ok();
    let date = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    match by.split_once(' ') {
        Some((d, t)) => Some((date(d)?.and_time(time(t)?), false)),
        None => match (date(by), time(by)) {
            (Some(d), _) => Some((d.and_hms_opt(0, 0, 0)?, true)),
            (_, Some(t)) => Some((today.and_time(t), false)),
            _ => None,
        },
    }
}

/// "5pm", "5:30pm".
pub fn clock(t: NaiveDateTime) -> String {
    let (pm, h) = t.hour12();
    let ampm = if pm { "pm" } else { "am" };
    if t.minute() == 0 {
        format!("{h}{ampm}")
    } else {
        format!("{h}:{:02}{ampm}", t.minute())
    }
}

// ---------- a to-do, and repeating ----------

/// How often a to-do comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Day,
    Weekday,
    Week,
    Month,
}

impl Repeat {
    const ALL: [(Repeat, &'static str); 4] = [(Repeat::Day, "every day"), (Repeat::Weekday, "every weekday"), (Repeat::Week, "every week"), (Repeat::Month, "every month")];

    fn of(words: &str) -> Option<Repeat> {
        Repeat::ALL.iter().find(|(_, w)| words.eq_ignore_ascii_case(w)).map(|(r, _)| *r)
    }
    fn words(self) -> &'static str {
        Repeat::ALL.iter().find(|(r, _)| *r == self).map(|(_, w)| *w).unwrap_or("every day")
    }
    /// The next time round after `day`: the next day, the next weekday, a week or a month on.
    pub fn after(self, day: NaiveDate) -> NaiveDate {
        self.nth(day, 1, None)
    }
    /// Its `n`th time round after `from`; a month on, on day `on_day` of it (its last day
    /// in a shorter month), or else on `from`'s day.
    fn nth(self, from: NaiveDate, n: u32, on_day: Option<u32>) -> NaiveDate {
        match self {
            Repeat::Day => from + Span::days(n as i64),
            Repeat::Weekday => (0..n).fold(from, |d, _| (1..=3).map(|k| d + Span::days(k)).find(|d| is_weekday(*d)).unwrap_or(d + Span::days(1))),
            Repeat::Week => from + Span::days(7 * n as i64),
            Repeat::Month => {
                let first = from.with_day(1).and_then(|f| f.checked_add_months(chrono::Months::new(n))).unwrap_or(from);
                let last = first.checked_add_months(chrono::Months::new(1)).map(|d| d - Span::days(1)).unwrap_or(first);
                first.with_day(on_day.unwrap_or(from.day()).min(last.day())).unwrap_or(last)
            }
        }
    }
}

fn is_weekday(d: NaiveDate) -> bool {
    d.weekday().num_days_from_monday() < 5
}

/// One to-do line, read: "  - [x] Water the plants (every week, done 2026-12-01) (by 18:00)".
#[derive(Clone, Debug, PartialEq)]
pub struct Todo<'a> {
    /// Its indent and bullet ("  - ").
    pub lead: &'a str,
    pub done: bool,
    pub words: &'a str,
    pub repeat: Option<Repeat>,
    /// The day it was last ticked, when it repeats.
    pub done_on: Option<NaiveDate>,
    /// A monthly one dated after the 28th: the day of the month it's on, kept in its words
    /// ("(every month on the 31st)"), so a shorter month in between doesn't move it for good.
    pub on_day: Option<u32>,
    pub by: Option<&'a str>,
}

/// "31" -> "31st".
fn ordinal(n: u32) -> String {
    let end = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// A line of a checklist as a to-do (None: it's something else, kept as it is).
pub fn todo(line: &str) -> Option<Todo<'_>> {
    let body = line.trim_start();
    let indent = line.len() - body.len();
    let bullet = ["- [", "* [", "+ ["].iter().find(|b| body.starts_with(**b))?;
    let rest = &body[bullet.len()..];
    let done = match rest.get(..2)? {
        " ]" => false,
        "x]" | "X]" => true,
        _ => return None,
    };
    let text = rest[2..].strip_prefix(' ').unwrap_or(&rest[2..]);
    let (mut words, by) = match split_by(text) {
        Some((w, b)) => (w, Some(b)),
        None => (text.trim_end(), None),
    };
    let (mut repeat, mut done_on, mut on_day) = (None, None, None);
    if let Some(open) = words.rfind(" (every ").filter(|_| words.ends_with(')')) {
        let inner = &words[open + 2..words.len() - 1];
        let (every, on) = match inner.split_once(", done ") {
            Some((e, d)) => (e, NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok()),
            None => (inner, None),
        };
        // "every month on the 31st"
        let (every, day) = match every.trim().split_once(" on the ") {
            Some((e, d)) => (e, d.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok().filter(|d| (1..=31).contains(d))),
            None => (every.trim(), None),
        };
        if let Some(r) = Repeat::of(every) {
            (repeat, done_on, words) = (Some(r), on, words[..open].trim_end());
            on_day = day.filter(|_| r == Repeat::Month);
        }
    }
    Some(Todo { lead: &line[..indent + 2], done, words, repeat, done_on, on_day, by })
}

impl Todo<'_> {
    /// Written back, in the same words.
    pub fn line(&self, by: Option<&str>) -> String {
        let mut s = format!("{}[{}] {}", self.lead, if self.done { 'x' } else { ' ' }, self.words);
        if let Some(r) = self.repeat {
            let on = self.on_day.map(|d| format!(" on the {}", ordinal(d))).unwrap_or_default();
            match self.done_on.filter(|_| self.done) {
                Some(d) => s += &format!(" ({}{on}, done {d})", r.words()),
                None => s += &format!(" ({}{on})", r.words()),
            }
        }
        if let Some(b) = by {
            s += &format!(" (by {b})");
        }
        s
    }
}

/// The list as it is today: a repeating to-do ticked without a day noted gets today's; one
/// whose next time round has come is unticked, ready again, with any date it has moved on
/// to its next time (the first one from today). None when nothing changed.
pub fn start_afresh(list: &str, today: NaiveDate) -> Option<String> {
    let (list, mut changed) = from_repeating_tabs(list);
    let lines: Vec<String> = list
        .lines()
        .map(|line| {
            let Some(mut t) = todo(line).filter(|t| t.repeat.is_some()) else { return line.to_string() };
            let r = t.repeat.unwrap_or(Repeat::Day);
            let mut by = t.by.map(String::from);
            match (t.done, t.done_on) {
                (true, None) => t.done_on = Some(today),
                (true, Some(d)) if today >= r.after(d) => {
                    t.done = false;
                    t.done_on = None;
                    // a date moves on with it, to its first time from today
                    if let Some((d, time)) = t.by.and_then(|b| b.split_once(' ').map(|(d, t)| (d, Some(t))).or(Some((b, None)))).and_then(|(d, time)| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|d| (d, time))) {
                        // (a month's date after the 28th keeps its day: noted in its words)
                        let on_day = t.on_day.or(Some(d.day()).filter(|&n| r == Repeat::Month && n > 28));
                        let (mut next, mut n) = (d, 0);
                        while next < today {
                            n += 1;
                            next = r.nth(d, n, on_day);
                        }
                        t.on_day = on_day;
                        by = Some(time.map(|t| format!("{next} {t}")).unwrap_or_else(|| next.to_string()));
                    }
                }
                (false, Some(_)) => t.done_on = None,
                _ => return line.to_string(),
            }
            changed = true;
            t.line(by.as_deref())
        })
        .collect();
    changed.then(|| lines.join("\n") + "\n")
}

/// Lists from before to-dos repeated on their own, when a whole tab did ("## Daily (every
/// day)", with a "<!-- reset … -->" note): the tab keeps its name, and each to-do in it
/// repeats instead.
fn from_repeating_tabs(list: &str) -> (String, bool) {
    let mut every: Option<Repeat> = None;
    let mut changed = false;
    let mut out = vec![];
    for line in list.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            let tab = [(Repeat::Day, " (every day)"), (Repeat::Week, " (every week)"), (Repeat::Month, " (every month)")].into_iter().find(|(_, end)| h.to_lowercase().ends_with(end));
            every = tab.map(|(r, _)| r);
            if let Some((_, end)) = tab {
                out.push(format!("## {}", &h[..h.len() - end.len()]));
                changed = true;
                continue;
            }
        } else if every.is_some() && line.trim().starts_with("<!-- reset ") {
            changed = true;
            continue;
        } else if let Some(mut t) = todo(line).filter(|t| t.repeat.is_none() && every.is_some()) {
            t.repeat = every;
            out.push(t.line(t.by));
            continue;
        }
        out.push(line.to_string());
    }
    (if changed { out.join("\n") + "\n" } else { list.to_string() }, changed)
}

/// A checklist's file as it is today (see `start_afresh`), saved when that changed it.
pub fn today(path: &std::path::Path) -> Result<crate::kinds::Kept, String> {
    let kept = crate::kinds::kept(path)?;
    match start_afresh(&kept.text, chrono::Local::now().date_naive()) {
        Some(text) => Ok(crate::kinds::Kept { stamp: crate::kinds::keep(path, &text)?, text }),
        None => Ok(kept),
    }
}

// ---------- when to say what ----------

/// How near a to-do's time is, in the steps Luna minds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Soon,
    Hurry,
    Now,
}

/// What Luna does about your to-dos now: what to say, what's due (the bubble it's on, and
/// the words for "Due"), and whether to be frantic (something with a time is
/// ten minutes off or past, and not done).
#[derive(Debug, Default, PartialEq)]
pub struct Minded {
    pub say: Vec<String>,
    pub due: Option<(usize, String)>,
    pub frantic: bool,
}

/// How far ahead she says something's coming, and starts to hurry you.
const SOON: i64 = 60;
const HURRY: i64 = 10;
/// Long past its time (Luna wasn't running, say): she doesn't announce it, "Due" says it.
const STALE: i64 = 30;
/// A whole day's to-do: she mentions it at this hour that morning.
const MORNING: u32 = 9;

/// What Luna has already said about each to-do, so she says each thing once.
#[derive(Default)]
pub struct Minder {
    told: HashMap<String, Stage>,
    /// The days she's already mentioned today's to-dos without a time: morning, evening.
    mentioned: [Option<NaiveDate>; 2],
}

impl Minder {
    /// What to do now about these to-dos (each with its bubble).
    pub fn check(&mut self, list: &[(usize, Due)], now: NaiveDateTime) -> Minded {
        let (mut say, mut frantic) = (vec![], false);
        let mut seen = vec![];
        for (bubble, d) in list {
            let key = format!("{bubble}|{}|{}", d.text, d.at);
            seen.push(key.clone());
            let Some(stage) = stage_of(d, now) else { continue };
            frantic |= !d.all_day && stage >= Stage::Hurry;
            if self.told.get(&key).is_some_and(|t| *t >= stage) {
                continue;
            }
            self.told.insert(key, stage);
            let late = now - d.at;
            match stage {
                Stage::Soon if d.all_day => say.push(format!("{} is due today.", d.text)),
                Stage::Soon => say.push(format!("{} is due at {}.", d.text, clock(d.at))),
                Stage::Hurry => {
                    let left = ((d.at - now).num_seconds() + 59) / 60;
                    say.push(format!("{left} min left: {}!", d.text));
                }
                // a whole day's, or long past (she wasn't running): "Due" says it
                Stage::Now if d.all_day || late.num_minutes() >= STALE => {}
                Stage::Now => say.push(format!("{} is due now!", d.text)),
            }
        }
        // done or gone: forgotten
        self.told.retain(|k, _| seen.contains(k));
        Minded { say, due: first_due(list, now), frantic }
    }
}

/// The to-do that has been due longest (or nearly is): the bubble it's on, and the words.
fn first_due(list: &[(usize, Due)], now: NaiveDateTime) -> Option<(usize, String)> {
    let (bubble, d) = list.iter().filter(|(_, d)| stage_of(d, now) >= Some(Stage::Hurry)).min_by_key(|(_, d)| d.at)?;
    Some((*bubble, if now < d.at {
        format!("{}, due at {}", d.text, clock(d.at))
    } else if d.all_day {
        format!("{} was due {}", d.text, d.at.format("%a %-d %b"))
    } else {
        format!("{} was due at {}", d.text, clock(d.at))
    }))
}

fn stage_of(d: &Due, now: NaiveDateTime) -> Option<Stage> {
    if d.all_day {
        let morning = d.at + Span::hours(MORNING as i64);
        let over = d.at + Span::days(1);
        return if now >= over {
            Some(Stage::Now)
        } else if now >= morning {
            Some(Stage::Soon)
        } else {
            None
        };
    }
    let to_go = (d.at - now).num_minutes();
    if now >= d.at {
        Some(Stage::Now)
    } else if to_go < HURRY {
        Some(Stage::Hurry)
    } else if to_go < SOON {
        Some(Stage::Soon)
    } else {
        None
    }
}

// ---------- the day's to-dos without a time ----------

/// When she mentions today's to-dos without a time: from this hour in the morning (until
/// noon: she doesn't bring up the morning's list in the afternoon), and from this hour in
/// the evening (until midnight).
const DAY_STARTS: u32 = 9;
const EVENING: u32 = 19;

/// Today's to-dos that have no time: the ones that repeat daily, or on a weekday, on one.
pub fn untimed_today(list: &str, today: NaiveDate) -> Vec<String> {
    list.lines()
        .filter_map(todo)
        .filter(|t| !t.done && t.by.is_none() && (t.repeat == Some(Repeat::Day) || (t.repeat == Some(Repeat::Weekday) && is_weekday(today))))
        .map(|t| t.words.to_string())
        .collect()
}

/// "Stretch", "Stretch and Read", "Stretch, Read and 2 more".
fn and_more(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

impl Minder {
    /// What she says about today's to-dos without a time (`left`), if it's time to: once in
    /// the morning, and once in the evening if any are still left.
    pub fn day(&mut self, left: &[String], now: NaiveDateTime) -> Option<String> {
        let (hour, today) = (now.hour(), now.date());
        let (part, words) = if (DAY_STARTS..12).contains(&hour) {
            (0, format!("Today: {}.", and_more(left)))
        } else if hour >= EVENING {
            (1, format!("Still to do today: {}.", and_more(left)))
        } else {
            return None;
        };
        if left.is_empty() || self.mentioned[part] == Some(today) {
            return None;
        }
        self.mentioned[part] = Some(today);
        Some(words)
    }
}

// ---------- minding them while Luna runs ----------

static MINDER: Mutex<Option<Minder>> = Mutex::new(None);
/// The bubble her "Due" bubble opens.
static DUE: Mutex<Option<usize>> = Mutex::new(None);

/// Check every so often (and right after a list changes: `check`).
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        check(&app);
        std::thread::sleep(Duration::from_secs(15));
    });
}

/// Read the lists, and say or do what's needed (once Luna is there to do it).
#[cfg(windows)]
pub fn check(app: &AppHandle) {
    use tauri::Manager;
    let Some(n) = crate::native_cat(app) else { return };
    let (shortcuts, running) = app.state::<crate::SharedAgent>().inner.lock()
        .map(|g| (g.cfg.shortcuts.clone(), g.cfg.widget_background.clone())).unwrap_or_default();
    // the lists whose own widget says "Due"
    let mut own = vec![];
    let now = chrono::Local::now().naive_local();
    // each list: its times, and how many are left on it (shown on her menu bubble)
    let mut list: Vec<(usize, Due)> = vec![];
    let mut counts = vec![0; shortcuts.len()];
    let mut lists = vec![];
    let mut for_today = vec![];
    for (k, sc) in shortcuts.iter().enumerate() {
        let Some(kind) = crate::kinds::find(&sc.kind).filter(|k| k.reminders == "checklist") else { continue };
        let text = today(std::path::Path::new(sc.target.trim().trim_matches('"'))).map(|f| f.text).unwrap_or_default();
        let l = left(if sc.name.is_empty() { &kind.name } else { &sc.name }, &text, now.date());
        if kind.bubble && running.contains(&kind.id) && crate::kinds::background_page(&kind).is_some() { own.push(k); }
        counts[k] = l.all;
        lists.push(l);
        for_today.extend(untimed_today(&text, now.date()));
        list.extend(deadlines(&text, now.date()).into_iter().map(|d| (k, d)));
    }
    n.set_left(counts);
    *LISTS.lock().unwrap_or_else(|e| e.into_inner()) = lists.into_iter().filter(|l| l.all > 0).collect();
    let minded = {
        let mut m = MINDER.lock().unwrap_or_else(|e| e.into_inner());
        let m = m.get_or_insert_with(Minder::default);
        let mut minded = m.check(&list, now);
        minded.say.extend(m.day(&for_today, now));
        minded
    };
    *DUE.lock().unwrap_or_else(|e| e.into_inner()) = minded.due.as_ref().map(|d| d.0);
    list.retain(|(k, _)| !own.contains(k));
    crate::widget_bubble::set_due(app, first_due(&list, now).map(|(k, mut words)| {
        if words.chars().count() > 120 { words = words.chars().take(119).chain(['…']).collect(); }
        ((shortcuts[k].kind.clone(), shortcuts[k].target.clone()), words)
    }));
    // frantic until it's done (checked again the moment a list changes: see widget_write)
    n.set_frantic(minded.frantic);
    for words in minded.say {
        let d = Duration::from_millis((2500 + words.len() as u64 * 60).min(7000));
        n.say(words, d);
    }
}

#[cfg(not(windows))]
pub fn check(_: &AppHandle) {}

/// Luna, frantic, was clicked: the list it's on.
pub fn open_due(app: &AppHandle) {
    let due = *DUE.lock().unwrap_or_else(|e| e.into_inner());
    let _ = crate::open_bubble(app, &due.map(|k| format!("widget:{k}")).unwrap_or_else(|| "chat".into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn a_time_is_read_from_the_to_do_itself() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let list = "## Daily\n- [ ] Drink water (every day) (by 15:00)\n- [x] Stretch (every day) (by 08:00)\n## Work\n- [ ] Renew passport (by 2026-12-05 17:00)\n- [ ] Send the invoice (by 2026-12-04)\n- [ ] No time here\n- [ ] Not a time (by then)\nnotes (by 2026-12-09 10:00)\n";
        assert_eq!(left("Mine", list, today), Left { name: "Mine".into(), all: 5, today: 1 }, "what's still to do, times or not; today's: due today, or daily");
        let d = deadlines(list, today);
        assert_eq!(
            d,
            vec![
                Due { text: "Drink water".into(), at: at("2026-12-01 15:00"), all_day: false },
                Due { text: "Renew passport".into(), at: at("2026-12-05 17:00"), all_day: false },
                Due { text: "Send the invoice".into(), at: at("2026-12-04 00:00"), all_day: true },
            ]
        );
        assert_eq!((clock(at("2026-12-01 17:00")), clock(at("2026-12-01 09:30")), clock(at("2026-12-01 00:05"))), ("5pm".into(), "9:30am".into(), "12:05am".into()));
    }

    #[test]
    fn a_repeating_to_do_comes_back_the_next_time_round() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap(); // the 1st is a Tuesday
        let list = "# Mine\n- [x] Stretch (every day)\n  - [ ] Drink water (every day) (by 15:00)\n- [x] Standup (every weekday, done 2026-12-04)\n- [x] Plants (every week, done 2026-11-28)\n- [x] Rent (every month, done 2026-10-30) (by 2026-11-25)\n- [x] Sent\nnotes (every day)\n";
        // first look: Stretch was ticked today; the week's and month's have come round
        let first = start_afresh(list, day(1)).unwrap();
        assert!(first.contains("- [x] Stretch (every day, done 2026-12-01)"), "{first}");
        assert!(first.contains("  - [ ] Drink water (every day) (by 15:00)") && first.contains("- [x] Standup (every weekday, done 2026-12-04)"));
        assert!(first.contains("- [x] Plants (every week, done 2026-11-28)"), "a week on is the 5th");
        assert!(first.contains("- [ ] Rent (every month) (by 2026-12-25)"), "back, with its date moved on: {first}");
        assert!(first.contains("- [x] Sent\nnotes (every day)"), "the rest as it was");
        assert_eq!(start_afresh(&first, day(1)), None, "and then nothing more that day");
        // the next day: Stretch is back
        assert!(start_afresh(&first, day(2)).unwrap().contains("- [ ] Stretch (every day)\n"));
        // done on a Friday: back on Monday, not at the weekend
        assert_eq!(Repeat::Weekday.after(day(4)), day(7));
        assert!(start_afresh(&first, day(6)).unwrap().contains("- [x] Standup (every weekday, done 2026-12-04)"));
        assert!(start_afresh(&first, day(7)).unwrap().contains("- [ ] Standup (every weekday)\n"));
        // unticked by hand: the day goes
        assert_eq!(start_afresh("- [ ] Plants (every week, done 2026-11-28)\n", day(1)).unwrap(), "- [ ] Plants (every week)\n");
        // a list from when a whole tab repeated: each of its to-dos repeats instead
        let old = start_afresh("## Daily (every day)\n<!-- reset 2026-12-01 -->\n- [ ] Stretch\n- [x] Read (by 21:00)\n## Work\n- [ ] Call\n", day(1)).unwrap();
        assert_eq!(old, "## Daily\n- [ ] Stretch (every day)\n- [x] Read (every day, done 2026-12-01) (by 21:00)\n## Work\n- [ ] Call\n");
        // a date on the 31st stays the 31st (not the 28th from February on)
        let on = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let rent = "- [x] Rent (every month, done 2027-01-20) (by 2027-01-31)\n";
        let feb = start_afresh(rent, on(2027, 2, 21)).unwrap();
        assert_eq!(feb, "- [ ] Rent (every month on the 31st) (by 2027-02-28)\n", "February: its last day, the 31st remembered");
        let ticked = feb.replace("- [ ]", "- [x]").replace("31st)", "31st, done 2027-02-25)");
        let mar = start_afresh(&ticked, on(2027, 3, 26)).unwrap();
        assert_eq!(mar, "- [ ] Rent (every month on the 31st) (by 2027-03-31)\n", "and back on the 31st in March");
        assert_eq!(todo("- [ ] Rent (every month on the 31st) (by 2027-03-31)").map(|t| (t.words, t.on_day)), Some(("Rent", Some(31))));
        // its words and time, read the same everywhere
        let t = todo("  - [x] Water the plants (every week, done 2026-12-01) (by 18:00)").unwrap();
        assert_eq!((t.words, t.repeat, t.done_on, t.by), ("Water the plants", Some(Repeat::Week), Some(day(1)), Some("18:00")));
    }

    #[test]
    fn todays_to_dos_without_a_time_are_mentioned_morning_and_evening() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(); // a Saturday
        let list = "- [ ] Stretch (every day)\n- [ ] Standup (every weekday)\n- [ ] Water (every day) (by 15:00)\n- [x] Read (every day, done 2026-12-05)\n- [ ] Call Sam\n";
        assert_eq!(untimed_today(list, day), vec!["Stretch".to_string()], "not the weekday one on a Saturday, nor timed, done or one-off ones");
        assert_eq!(untimed_today(list, day + Span::days(2)), vec!["Stretch".to_string(), "Standup".into()]);
        let mut m = Minder::default();
        let three: Vec<String> = ["Stretch", "Standup", "Read", "Plants"].map(String::from).to_vec();
        assert_eq!(m.day(&three, at("2026-12-07 08:00")), None, "not before the day starts");
        assert_eq!(m.day(&three, at("2026-12-07 09:05")).as_deref(), Some("Today: Stretch, Standup and 2 more."));
        assert_eq!(m.day(&three, at("2026-12-07 10:00")), None, "once");
        assert_eq!(m.day(&three[..1], at("2026-12-07 15:00")), None, "not in the afternoon");
        assert_eq!(m.day(&three[..2], at("2026-12-07 19:30")).as_deref(), Some("Still to do today: Stretch and Standup."));
        assert_eq!(m.day(&[], at("2026-12-08 19:30")), None, "nothing left: nothing to say");
        assert_eq!(m.day(&three[..1], at("2026-12-08 13:00")), None, "a morning missed isn't said in the afternoon");
    }

    #[test]
    fn luna_mentions_it_hurries_you_then_says_its_due_each_once() {
        let mut m = Minder::default();
        let list = vec![(2, Due { text: "Renew passport".into(), at: at("2026-12-05 17:00"), all_day: false })];
        let step = |m: &mut Minder, t: &str| m.check(&list, at(t));
        assert_eq!(step(&mut m, "2026-12-05 15:30"), Minded::default(), "not yet");
        assert_eq!(step(&mut m, "2026-12-05 16:05"), Minded { say: vec!["Renew passport is due at 5pm.".into()], ..Default::default() });
        assert_eq!(step(&mut m, "2026-12-05 16:20").say, Vec::<String>::new(), "once");
        let now = step(&mut m, "2026-12-05 16:52");
        assert_eq!(now.say, vec!["8 min left: Renew passport!".to_string()]);
        assert_eq!(now.due, Some((2, "Renew passport, due at 5pm".into())), "and \"Due\" over her head");
        assert!(now.frantic, "and frantic");
        let now = step(&mut m, "2026-12-05 16:55");
        assert!(now.say.is_empty() && now.frantic, "still frantic, without saying it again");
        let now = step(&mut m, "2026-12-05 17:00");
        assert_eq!(now.say, vec!["Renew passport is due now!".to_string()]);
        assert_eq!(now.due, Some((2, "Renew passport was due at 5pm".into())));
        assert!(step(&mut m, "2026-12-06 09:00").frantic, "and still, the next day, until it's done");
        // ticked off: nothing more, nothing due, calm
        assert_eq!(m.check(&[], at("2026-12-06 09:01")), Minded::default());
    }

    #[test]
    fn long_past_said_quietly_and_a_whole_day_no_frantic_fuss() {
        // Luna started long after its time: nothing announced, "Due", and frantic till it's done
        let mut m = Minder::default();
        let late = vec![(0, Due { text: "Call the bank".into(), at: at("2026-12-05 09:00"), all_day: false })];
        let now = m.check(&late, at("2026-12-05 13:00"));
        assert!(now.say.is_empty() && now.due.is_some() && now.frantic);
        // a whole day's: mentioned that morning, "Due" once the day is over
        let mut m = Minder::default();
        let day = vec![(1, Due { text: "Send the invoice".into(), at: at("2026-12-04 00:00"), all_day: true })];
        assert_eq!(m.check(&day, at("2026-12-04 07:00")), Minded::default());
        assert_eq!(m.check(&day, at("2026-12-04 09:10")).say, vec!["Send the invoice is due today.".to_string()]);
        let now = m.check(&day, at("2026-12-05 08:00"));
        assert!(now.say.is_empty() && !now.frantic, "no exact time: never frantic");
        assert_eq!(now.due, Some((1, "Send the invoice was due Fri 4 Dec".into())));
        // a new time for it: minded afresh
        let moved = vec![(1, Due { text: "Send the invoice".into(), at: at("2026-12-05 12:00"), all_day: false })];
        assert_eq!(m.check(&moved, at("2026-12-05 11:30")).say, vec!["Send the invoice is due at 12pm.".to_string()]);
    }
}
