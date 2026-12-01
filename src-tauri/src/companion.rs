//! Turns what's happening (time of day, you coming back, agent updates, long sessions)
//! into things Luna says. Pure decisions live in `talk.rs`; this module watches events.

use crate::talk::{show_for, Moment, Talk};
use chrono::{Datelike, Local, Timelike};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Which kinds of lines are switched on (from Settings).
#[derive(Clone, Copy, Debug)]
pub struct Prefs {
    pub greetings: bool,
    pub agent: bool,
    pub wellbeing: bool,
}

pub type SayFn = Box<dyn Fn(String, Duration) + Send + Sync>;
pub type PrefsFn = Box<dyn Fn() -> Prefs + Send + Sync>;
pub type IdleFn = Box<dyn Fn() -> f64 + Send + Sync>;
pub type QuietFn = Box<dyn Fn() -> bool + Send + Sync>;
/// Hands Luna the things she might say when you rest the pointer on her.
pub type HoverFn = Box<dyn Fn(Vec<String>) + Send + Sync>;
/// A happy hop.
pub type HopFn = Box<dyn Fn() + Send + Sync>;

struct State {
    talk: Talk,
    busy: bool,
    waiting: bool,
    chat_open: bool,
    agent: String,
    /// When you started this stretch of activity (reset after being away).
    active_since: Instant,
    away_since: Option<Instant>,
    last_day: u32,
    last_stretch: Option<Instant>,
    last_water: Option<Instant>,
    /// The agent's latest reply (id, text), for a one-line preview when it's done.
    reply: Option<(String, String)>,
    /// When the agent started its current task.
    busy_since: Option<Instant>,
    /// Tasks finished today (and which day that count is for).
    done_today: u32,
    done_day: u32,
    /// The agent finished something while you were away.
    done_while_away: bool,
    /// The day she last gave her evening recap.
    recap_day: u32,
    /// When you last came back after a while away (she says hello on hover for a bit).
    back_at: Option<Instant>,
    /// When she last piped up on her own (about every 8 minutes, never back to back).
    last_ambient: Instant,
}

pub struct Companion {
    st: Mutex<State>,
    say: SayFn,
    prefs: PrefsFn,
    idle: IdleFn,
    quiet: QuietFn,
    hover: HoverFn,
    hop: HopFn,
}

/// What Luna might say when you rest the pointer on her: her own little lines, chosen for
/// the moment (time of day, how long you've been at it, what you've done together, what's
/// left on your lists).
pub fn hover_lines(hour: u32, active_min: u64, done_today: u32, agent: &str, just_back: bool, lists: &[crate::reminders::Left]) -> Vec<String> {
    let mut v: Vec<String> = vec!["Mrrp?".into(), "*purr*".into(), "I'm right here.".into()];
    let agent = if agent.is_empty() { "your agent" } else { agent };
    match hour {
        5..=10 => v.extend(["Morning! Coffee first?".into(), "Fresh day, fresh ideas.".into()]),
        11..=13 => v.extend(["Lunch soon?".into(), "How's it going?".into()]),
        14..=17 => v.extend(["How's it going?".into(), "Want me to ask ".to_string() + agent + " something?"]),
        18..=22 => v.extend(["Good evening.".into(), "Winding down?".into()]),
        _ => v.extend(["It's getting late…".into(), "Still up? Me too.".into()]),
    }
    if active_min >= 45 {
        let (h, m) = (active_min / 60, active_min % 60);
        let t = if h == 0 { format!("{m} min") } else if m == 0 { format!("{h}h") } else { format!("{h}h {m}m") };
        v.push(format!("You've been at it for {t}."));
    }
    match done_today {
        0 => {}
        1 => v.push("We finished one thing today.".into()),
        n => v.push(format!("We finished {n} things today.")),
    }
    // your lists: today's first (a tab that repeats every day), else what's left on it; its
    // name only when there's more than one list
    for l in lists {
        let on = if lists.len() > 1 { format!(" on {}", l.name) } else { String::new() };
        let count = |n: u32| if n == 1 { "One".to_string() } else { n.to_string() };
        if l.today > 0 {
            v.push(format!("{} left for today{on}.", count(l.today)));
        } else if l.all > 0 {
            v.push(format!("{} left on {}.", count(l.all), l.name));
        }
    }
    if just_back {
        // the moment you return, she's simply glad to see you
        v = vec!["Welcome back!".into(), "Oh, you're back!".into()];
    }
    v
}

/// "3 min", "1h 5m": how long a task took.
fn took(d: Duration) -> String {
    let m = (d.as_secs() + 30) / 60;
    if m < 60 {
        format!("{} min", m.max(1))
    } else {
        format!("{}h {}m", m / 60, m % 60)
    }
}

fn now_local() -> (u32, u32, u32) {
    let t = Local::now();
    (t.hour(), t.weekday().num_days_from_monday(), t.ordinal())
}

impl Companion {
    pub fn new(say: SayFn, prefs: PrefsFn, idle: IdleFn, quiet: QuietFn, hover: HoverFn, hop: HopFn) -> Arc<Companion> {
        let now = Instant::now();
        let (_, _, day) = now_local();
        let seed = now.elapsed().as_nanos() as u64 ^ (std::process::id() as u64) << 20 ^ 0xA5A5_5A5A_1234_5678;
        let c = Arc::new(Companion {
            st: Mutex::new(State {
                talk: Talk::new(seed),
                busy: false,
                waiting: false,
                chat_open: false,
                agent: String::new(),
                active_since: now,
                away_since: None,
                last_day: day,
                last_stretch: None,
                last_water: None,
                reply: None,
                busy_since: None,
                done_today: 0,
                done_day: day,
                done_while_away: false,
                recap_day: 0,
                back_at: None,
                last_ambient: now,
            }),
            say,
            prefs,
            idle,
            quiet,
            hover,
            hop,
        });
        c.refresh_hover();
        // Say hello shortly after start, then check in every 20 seconds.
        let weak = Arc::downgrade(&c);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2500));
            if let Some(c) = weak.upgrade() {
                c.speak(Moment::Startup);
            }
            loop {
                std::thread::sleep(Duration::from_secs(20));
                let Some(c) = weak.upgrade() else { break };
                c.tick();
            }
        });
        c
    }

    fn allowed(&self, m: Moment) -> bool {
        let p = (self.prefs)();
        match m {
            Moment::Startup | Moment::Returned | Moment::NewDay | Moment::Chatter => p.greetings,
            Moment::PickedUp | Moment::Startled | Moment::Purr | Moment::Landed | Moment::Pounced | Moment::Woken => p.greetings,
            Moment::AgentDone | Moment::AgentNeedsYou | Moment::AgentError => p.agent,
            Moment::Stretch | Moment::Water | Moment::LateNight => p.wellbeing,
        }
    }

    /// Say something for this moment, if it's switched on and not too soon.
    pub fn speak(&self, m: Moment) {
        if !self.allowed(m) || (self.quiet)() {
            return;
        }
        let (hour, weekday, _) = now_local();
        let line = {
            let mut st = match self.st.lock() {
                Ok(s) => s,
                Err(_) => return,
            };
            let agent = st.agent.clone();
            st.talk.line(m, hour, weekday, &agent, Instant::now())
        };
        if let Some(l) = line {
            let d = show_for(&l);
            (self.say)(l, d);
        }
    }

    /// Things Luna does herself (picked up, startled…) — not every time, or it gets old.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn moment(&self, m: Moment) {
        let chance = match m {
            Moment::Startled => 1.0,
            Moment::Purr => 0.7,
            Moment::PickedUp => 0.55,
            Moment::Landed => 0.2,
            Moment::Pounced => 0.6,
            _ => 1.0,
        };
        let go = self.st.lock().map(|mut s| s.talk.chance(chance)).unwrap_or(false);
        if go {
            self.speak(m);
        }
    }

    pub fn set_chat_open(&self, open: bool) {
        if let Ok(mut s) = self.st.lock() {
            s.chat_open = open;
        }
    }

    /// Recompute what she might say on hover.
    fn refresh_hover(&self) {
        let (hour, _, _) = now_local();
        let lines = {
            let Ok(s) = self.st.lock() else { return };
            let active = Instant::now().duration_since(s.active_since).as_secs() / 60;
            let just_back = s.back_at.map(|t| t.elapsed() < Duration::from_secs(120)).unwrap_or(false);
            hover_lines(hour, active, s.done_today, &s.agent, just_back, &crate::reminders::lists())
        };
        (self.hover)(lines);
    }

    /// Agent events from the chat ("status" / "item" / "reset").
    ///
    /// This is called while the agent holds its own lock, so anything slow — or anything
    /// that needs the agent (like reading settings) — happens on another thread.
    pub fn on_chat_event(self: &Arc<Self>, payload: &Value) {
        let mut to_say = None;
        let mut preview: Option<String> = None;
        let mut celebrate = false;
        {
            let Ok(mut s) = self.st.lock() else { return };
            match payload["kind"].as_str() {
                Some("status") => {
                    if let Some(a) = payload["agentName"].as_str() {
                        s.agent = a.to_string();
                    }
                    let busy = payload["busy"].as_bool().unwrap_or(false);
                    let waiting = payload["waitingForYou"].as_bool().unwrap_or(false);
                    if busy && !s.busy {
                        s.busy_since = Some(Instant::now());
                    }
                    if s.busy && !busy && !waiting {
                        // a task finished: count it, and notice if it was a long one
                        let (_, _, day) = now_local();
                        if s.done_day != day {
                            s.done_day = day;
                            s.done_today = 0;
                        }
                        s.done_today += 1;
                        if s.away_since.is_some() {
                            s.done_while_away = true;
                        }
                        let long = s.busy_since.take().map(|t| t.elapsed()).filter(|d| *d >= Duration::from_secs(90));
                        if long.is_some() {
                            celebrate = true;
                        }
                        if !s.chat_open {
                            to_say = Some(Moment::AgentDone);
                            preview = s.reply.as_ref().and_then(|(_, t)| reply_preview(t)).map(|p| match long {
                                Some(d) => format!("{} ({}): {p}", s.agent, took(d)),
                                None => format!("{}: {p}", s.agent),
                            });
                            if preview.is_none() {
                                if let Some(d) = long {
                                    preview = Some(format!("Done! That one took {}.", took(d)));
                                }
                            }
                        }
                    }
                    if !s.chat_open && waiting && !s.waiting {
                        to_say = Some(Moment::AgentNeedsYou);
                    }
                    s.busy = busy;
                    s.waiting = waiting;
                }
                Some("item") => {
                    match payload["item"]["role"].as_str() {
                        Some("assistant") => {
                            let id = payload["item"]["id"].as_str().unwrap_or("").to_string();
                            s.reply = Some((id, payload["item"]["text"].as_str().unwrap_or("").to_string()));
                        }
                        Some("user") => s.reply = None,
                        _ => {}
                    }
                    if payload["item"]["role"] == "error" && !s.chat_open {
                        to_say = Some(Moment::AgentError);
                        s.busy = false; // the "done" line would be wrong now
                    }
                }
                Some("delta") => {
                    let id = payload["id"].as_str().unwrap_or("");
                    if let Some((rid, text)) = s.reply.as_mut() {
                        if rid == id && text.len() < 4000 {
                            text.push_str(payload["text"].as_str().unwrap_or(""));
                        }
                    }
                }
                Some("reset") => {
                    s.reply = None;
                    s.busy = payload["snapshot"]["busy"].as_bool().unwrap_or(false);
                    if let Some(a) = payload["snapshot"]["agentName"].as_str() {
                        s.agent = a.to_string();
                    }
                }
                _ => {}
            }
        }
        if celebrate {
            (self.hop)();
        }
        self.refresh_hover();
        if let Some(m) = to_say {
            let me = self.clone();
            std::thread::spawn(move || match preview {
                // the gist of the reply, so you know whether it's worth opening the chat
                Some(p) if me.allowed(m) && !(me.quiet)() => {
                    let d = show_for(&p).max(Duration::from_secs(6));
                    (me.say)(p, d);
                }
                _ => me.speak(m),
            });
        }
    }

    /// The gist of the latest reply (its first sentence, plain), if there is one.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn reply_gist(&self) -> Option<String> {
        self.st.lock().ok()?.reply.as_ref().and_then(|(_, t)| reply_preview(t))
    }

    /// Every 20 seconds: are you away, back, working long, up late?
    fn tick(&self) {
        let idle = (self.idle)();
        let now = Instant::now();
        let (hour, _, day) = now_local();
        let mut to_say = None;
        let mut news: Option<String> = None;
        let mut ambient: Option<String> = None;
        {
            let Ok(mut s) = self.st.lock() else { return };
            if idle > 600.0 {
                if s.away_since.is_none() {
                    s.away_since = Some(now - Duration::from_secs_f64(idle));
                }
                return;
            }
            if let Some(away) = s.away_since.take() {
                // You're back.
                s.active_since = now;
                s.last_stretch = None;
                s.last_water = None;
                s.back_at = Some(now);
                if std::mem::take(&mut s.done_while_away) && s.talk.chance(1.0) {
                    let who = if s.agent.is_empty() { "Your agent".to_string() } else { s.agent.clone() };
                    news = Some(format!("Welcome back! {who} finished while you were away."));
                } else if day != s.last_day && hour >= 5 {
                    to_say = Some(Moment::NewDay);
                } else if now.duration_since(away) > Duration::from_secs(15 * 60) {
                    to_say = Some(Moment::Returned);
                }
            } else if day != s.last_day && hour >= 5 && idle < 60.0 {
                to_say = Some(Moment::NewDay);
            }
            s.last_day = if hour >= 5 { day } else { s.last_day };
            if to_say.is_none() && idle < 120.0 {
                let active = now.duration_since(s.active_since);
                let since = |t: Option<Instant>| t.map(|t| now.duration_since(t)).unwrap_or(active);
                if !(4..23).contains(&hour) && active > Duration::from_secs(20 * 60) {
                    to_say = Some(Moment::LateNight);
                } else if active > Duration::from_secs(90 * 60) && since(s.last_stretch) > Duration::from_secs(90 * 60) {
                    s.last_stretch = Some(now);
                    to_say = Some(Moment::Stretch);
                } else if active > Duration::from_secs(120 * 60) && since(s.last_water) > Duration::from_secs(120 * 60) {
                    s.last_water = Some(now);
                    to_say = Some(Moment::Water);
                } else if (19..=22).contains(&hour) && s.done_today >= 2 && s.recap_day != day && s.done_day == day {
                    // once an evening: what you got done together
                    s.recap_day = day;
                    news = Some(format!("Nice work today: {} things done together.", s.done_today));
                } else if !s.chat_open
                    && now.duration_since(s.last_ambient) > Duration::from_secs(210)
                    && (now.duration_since(s.last_ambient) > Duration::from_secs(9 * 60) || s.talk.chance(20.0 / (6.0 * 60.0)))
                {
                    // now and then she says something on her own (about every 6 minutes):
                    // the same kind of thing she says when you rest the pointer on her
                    s.last_ambient = now;
                    let active = now.duration_since(s.active_since).as_secs() / 60;
                    let mut lines = hover_lines(hour, active, s.done_today, &s.agent, false, &crate::reminders::lists());
                    lines.extend(["*stretches*".to_string(), "*yawns*".into(), "Need anything?".into()]);
                    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_micros()).unwrap_or(0);
                    let n = seed as usize % lines.len();
                    ambient = Some(lines[n].clone());
                }
            }
        }
        self.refresh_hover();
        if let Some(text) = ambient {
            if self.allowed(Moment::Chatter) && !(self.quiet)() {
                (self.hop)();
                let d = show_for(&text).max(Duration::from_millis(3500));
                (self.say)(text, d);
            }
            return;
        }
        if let Some(text) = news {
            if self.allowed(Moment::AgentDone) && !(self.quiet)() {
                let d = show_for(&text).max(Duration::from_secs(5));
                (self.say)(text, d);
            }
        } else if let Some(m) = to_say {
            self.speak(m);
        }
    }
}

/// The first sentence of a reply, as plain text, short enough for Luna's speech bubble.
/// Code and markdown are left out; None if there's nothing readable to say.
pub fn reply_preview(text: &str) -> Option<String> {
    let mut prose = String::new();
    let mut in_code = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || t.is_empty() || t.starts_with('|') {
            continue;
        }
        let t = t.trim_start_matches(|c: char| c == '#' || c == '>' || c == '-' || c == '*' || c == '•' || c.is_whitespace());
        let clean: String = t.chars().filter(|c| !matches!(c, '`' | '*' | '_')).collect();
        if clean.trim().is_empty() {
            continue;
        }
        prose = clean.trim().to_string();
        break;
    }
    if prose.is_empty() {
        return None;
    }
    // first sentence
    let mut end = prose.len();
    for (i, c) in prose.char_indices() {
        if matches!(c, '.' | '!' | '?') && prose[i + 1..].starts_with(' ') {
            end = i + 1;
            break;
        }
    }
    let mut out = prose[..end].to_string();
    const MAX: usize = 70;
    if out.chars().count() > MAX {
        let cut: String = out.chars().take(MAX).collect();
        let cut = match cut.rfind(' ') {
            Some(i) if i > 30 => cut[..i].to_string(),
            _ => cut,
        };
        out = format!("{}…", cut.trim_end_matches([',', ';', ':', ' ']));
    }
    Some(out)
}

#[cfg(test)]
mod preview_tests {
    use super::reply_preview;

    #[test]
    fn previews_the_first_sentence_without_markdown_or_code() {
        assert_eq!(reply_preview("**Done.** I fixed the build.").as_deref(), Some("Done."));
        assert_eq!(
            reply_preview("```rust\nfn main() {}\n```\nThe linker needs `WebView2Loader.dll` next to the exe. Then rebuild.").as_deref(),
            Some("The linker needs WebView2Loader.dll next to the exe.")
        );
        assert_eq!(reply_preview("## Summary\n- Added tests").as_deref(), Some("Summary"));
        assert_eq!(reply_preview("```\nonly code\n```"), None);
        let long = reply_preview("I looked through every file in the project and the problem is that the configuration loader reads the wrong path").unwrap();
        assert!(long.ends_with('…') && long.chars().count() <= 71, "{long}");
    }
}

#[cfg(test)]
mod hover_tests {
    use super::{hover_lines, took};
    use std::time::Duration;

    #[test]
    fn hover_lines_are_hers_and_fit_the_moment() {
        let morning = hover_lines(8, 10, 0, "Pi", false, &[]);
        assert!(morning.iter().any(|l| l.contains("Morning")));
        assert!(!morning.iter().any(|l| l.starts_with("Chat with")), "not an ad for the agent");
        let late = hover_lines(1, 130, 3, "Pi", false, &[]);
        assert!(late.iter().any(|l| l.contains("late") || l.contains("Still up")));
        assert!(late.iter().any(|l| l == "You've been at it for 2h 10m."));
        assert!(late.iter().any(|l| l == "We finished 3 things today."));
        assert_eq!(hover_lines(14, 0, 0, "Pi", true, &[]), vec!["Welcome back!".to_string(), "Oh, you're back!".to_string()]);
        // what's left on your lists: today's first, the list's name when there are several
        let list = |name: &str, all, today| crate::reminders::Left { name: name.into(), all, today };
        assert!(hover_lines(14, 0, 0, "Pi", false, &[list("To-do list", 4, 3)]).contains(&"3 left for today.".to_string()));
        let two = hover_lines(14, 0, 0, "Pi", false, &[list("To-do list", 1, 1), list("Groceries", 5, 0)]);
        assert!(two.contains(&"One left for today on To-do list.".to_string()) && two.contains(&"5 left on Groceries.".to_string()), "{two:?}");
        assert_eq!(took(Duration::from_secs(200)), "3 min");
        assert_eq!(took(Duration::from_secs(3900)), "1h 5m");
    }
}
