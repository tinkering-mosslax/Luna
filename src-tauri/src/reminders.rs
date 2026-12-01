#![cfg_attr(not(windows), allow(dead_code))]
//! Reminders: the to-dos on your lists that have a time, and Luna minding them for you,
//! whether the list is open or not.
//!
//! A time is written in the to-do itself, in words you and the agents can read and write:
//!
//!   - [ ] Renew passport (by 2026-12-05 17:00)    that day, at that time
//!   - [ ] Send the invoice (by 2026-12-05)        some time that day
//!   - [ ] Drink water (by 15:00)                  today (in an everyday tab: every day)
//!
//! Luna reads the lists of every bubble whose kind says it keeps a checklist (`"reminders":
//! "checklist"` in its kind.json), and as a time comes near she:
//!
//! - an hour before, says so ("Renew passport is due at 5pm.");
//! - ten minutes before, leaps at your pointer and swats at it, ears back, and says how
//!   long is left;
//! - when it's time, does so again, and shows "Due" over her head until it's done.
//!
//! Her "Due" bubble, or Luna herself while she's frantic, opens the list it's on.

use chrono::{Duration as Span, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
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

/// The to-dos still to do in a Markdown checklist that have a time.
pub fn deadlines(list: &str, today: NaiveDate) -> Vec<Due> {
    list.lines()
        .filter_map(|line| {
            let rest = line.trim_start();
            let rest = rest.strip_prefix("- [ ] ").or_else(|| rest.strip_prefix("* [ ] ")).or_else(|| rest.strip_prefix("+ [ ] "))?;
            let (text, by) = split_by(rest)?;
            let (at, all_day) = parse_by(by, today)?;
            Some(Due { text: text.to_string(), at, all_day })
        })
        .collect()
}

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

// ---------- when to say what ----------

/// How near a to-do's time is, in the steps Luna minds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Soon,
    Hurry,
    Now,
}

/// What Luna does about one.
#[derive(Debug, PartialEq)]
pub enum Nudge {
    Say(String),
    /// Leap at the pointer and swat at it, saying this.
    Frantic(String),
}

/// How far ahead she says something's coming, and starts to hurry you.
const SOON: i64 = 60;
const HURRY: i64 = 10;
/// Long past its time (Luna wasn't running, say): no more fuss, just "Due".
const STALE: i64 = 30;
/// A whole day's to-do: she mentions it at this hour that morning.
const MORNING: u32 = 9;

/// What Luna has already said about each to-do, so she says each thing once.
#[derive(Default)]
pub struct Minder {
    told: HashMap<String, Stage>,
}

impl Minder {
    /// What to do now about these to-dos (each with its bubble), and what's due: the bubble
    /// and the words for her "Due" bubble.
    pub fn check(&mut self, list: &[(usize, Due)], now: NaiveDateTime) -> (Vec<Nudge>, Option<(usize, String)>) {
        let mut nudges = vec![];
        let mut due: Option<(NaiveDateTime, usize, String)> = None;
        let mut seen = vec![];
        for (bubble, d) in list {
            let key = format!("{bubble}|{}|{}", d.text, d.at);
            seen.push(key.clone());
            let Some(stage) = stage_of(d, now) else { continue };
            if stage >= Stage::Hurry && due.as_ref().map(|x| d.at < x.0).unwrap_or(true) {
                let words = if now >= d.at {
                    if d.all_day { format!("{} was due {}", d.text, d.at.format("%a %-d %b")) } else { format!("{} was due at {}", d.text, clock(d.at)) }
                } else {
                    format!("{}, due at {}", d.text, clock(d.at))
                };
                due = Some((d.at, *bubble, words));
            }
            if self.told.get(&key).is_some_and(|t| *t >= stage) {
                continue;
            }
            self.told.insert(key, stage);
            let late = now - d.at;
            match stage {
                Stage::Soon if d.all_day => nudges.push(Nudge::Say(format!("{} is due today.", d.text))),
                Stage::Soon => nudges.push(Nudge::Say(format!("{} is due at {}.", d.text, clock(d.at)))),
                Stage::Hurry => {
                    let left = ((d.at - now).num_seconds() + 59) / 60;
                    nudges.push(Nudge::Frantic(format!("{left} min left: {}!", d.text)));
                }
                // a whole day's, or long past (she wasn't running): "Due" says it
                Stage::Now if d.all_day || late.num_minutes() >= STALE => {}
                Stage::Now => nudges.push(Nudge::Frantic(format!("{} is due now!", d.text))),
            }
        }
        // done or gone: forgotten
        self.told.retain(|k, _| seen.contains(k));
        (nudges, due.map(|(_, b, w)| (b, w)))
    }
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
    let shortcuts = app.state::<crate::SharedAgent>().inner.lock().map(|g| g.cfg.shortcuts.clone()).unwrap_or_default();
    let now = chrono::Local::now().naive_local();
    let list: Vec<(usize, Due)> = shortcuts
        .iter()
        .enumerate()
        .filter(|(_, sc)| crate::kinds::find(&sc.kind).is_some_and(|k| k.reminders == "checklist"))
        .flat_map(|(k, sc)| {
            let text = crate::kinds::kept(std::path::Path::new(sc.target.trim().trim_matches('"'))).map(|f| f.text).unwrap_or_default();
            deadlines(&text, now.date()).into_iter().map(move |d| (k, d))
        })
        .collect();
    let (nudges, due) = MINDER.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Minder::default).check(&list, now);
    *DUE.lock().unwrap_or_else(|e| e.into_inner()) = due.as_ref().map(|d| d.0);
    n.set_due(due.map(|d| d.1));
    // (never in your face while you're presenting or in a full-screen app; her chat being
    // open calms her by itself)
    let calm = crate::util::quiet_mode();
    for nudge in nudges {
        let words = match nudge {
            Nudge::Say(w) => w,
            Nudge::Frantic(w) => {
                if !calm {
                    n.frantic(9.0);
                }
                w
            }
        };
        let d = Duration::from_millis((2500 + words.len() as u64 * 60).min(7000));
        n.say(words, d);
    }
}

#[cfg(not(windows))]
pub fn check(_: &AppHandle) {}

/// Her "Due" bubble (or Luna, frantic) clicked: the list it's on.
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
        let list = "## Daily (every day)\n- [ ] Drink water (by 15:00)\n- [x] Stretch (by 08:00)\n## Work\n- [ ] Renew passport (by 2026-12-05 17:00)\n- [ ] Send the invoice (by 2026-12-04)\n- [ ] No time here\n- [ ] Not a time (by then)\nnotes (by 2026-12-09 10:00)\n";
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
    fn luna_mentions_it_hurries_you_then_says_its_due_each_once() {
        let mut m = Minder::default();
        let list = vec![(2, Due { text: "Renew passport".into(), at: at("2026-12-05 17:00"), all_day: false })];
        let step = |m: &mut Minder, t: &str| m.check(&list, at(t));
        assert_eq!(step(&mut m, "2026-12-05 15:30"), (vec![], None), "not yet");
        assert_eq!(step(&mut m, "2026-12-05 16:05").0, vec![Nudge::Say("Renew passport is due at 5pm.".into())]);
        assert_eq!(step(&mut m, "2026-12-05 16:20").0, vec![], "once");
        let (n, due) = step(&mut m, "2026-12-05 16:52");
        assert_eq!(n, vec![Nudge::Frantic("8 min left: Renew passport!".into())]);
        assert_eq!(due, Some((2, "Renew passport, due at 5pm".into())), "and \"Due\" over her head");
        assert_eq!(step(&mut m, "2026-12-05 16:55").0, vec![]);
        let (n, due) = step(&mut m, "2026-12-05 17:00");
        assert_eq!(n, vec![Nudge::Frantic("Renew passport is due now!".into())]);
        assert_eq!(due, Some((2, "Renew passport was due at 5pm".into())));
        // ticked off: nothing more, and nothing due
        assert_eq!(m.check(&[], at("2026-12-05 17:01")), (vec![], None));
    }

    #[test]
    fn long_past_or_a_whole_day_no_frantic_fuss() {
        // Luna started long after its time: just "Due"
        let mut m = Minder::default();
        let late = vec![(0, Due { text: "Call the bank".into(), at: at("2026-12-05 09:00"), all_day: false })];
        let (n, due) = m.check(&late, at("2026-12-05 13:00"));
        assert!(n.is_empty() && due.is_some());
        // a whole day's: mentioned that morning, "Due" once the day is over
        let mut m = Minder::default();
        let day = vec![(1, Due { text: "Send the invoice".into(), at: at("2026-12-04 00:00"), all_day: true })];
        assert_eq!(m.check(&day, at("2026-12-04 07:00")), (vec![], None));
        assert_eq!(m.check(&day, at("2026-12-04 09:10")).0, vec![Nudge::Say("Send the invoice is due today.".into())]);
        let (n, due) = m.check(&day, at("2026-12-05 08:00"));
        assert!(n.is_empty());
        assert_eq!(due, Some((1, "Send the invoice was due Fri 4 Dec".into())));
        // a new time for it: minded afresh
        let moved = vec![(1, Due { text: "Send the invoice".into(), at: at("2026-12-05 12:00"), all_day: false })];
        assert_eq!(m.check(&moved, at("2026-12-05 11:30")).0, vec![Nudge::Say("Send the invoice is due at 12pm.".into())]);
    }
}
