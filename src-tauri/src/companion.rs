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
}

pub struct Companion {
    st: Mutex<State>,
    say: SayFn,
    prefs: PrefsFn,
    idle: IdleFn,
    quiet: QuietFn,
}

fn now_local() -> (u32, u32, u32) {
    let t = Local::now();
    (t.hour(), t.weekday().num_days_from_monday(), t.ordinal())
}

fn agent_name(id: &str) -> String {
    match id {
        "pi" => "Pi".into(),
        "claude" => "Claude".into(),
        _ => String::new(),
    }
}

impl Companion {
    pub fn new(say: SayFn, prefs: PrefsFn, idle: IdleFn, quiet: QuietFn) -> Arc<Companion> {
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
            }),
            say,
            prefs,
            idle,
            quiet,
        });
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
            Moment::PickedUp | Moment::Startled | Moment::Purr | Moment::Landed => p.greetings,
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
    pub fn moment(&self, m: Moment) {
        let chance = match m {
            Moment::Startled => 1.0,
            Moment::Purr => 0.7,
            Moment::PickedUp => 0.45,
            Moment::Landed => 0.12,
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

    /// Agent events from the chat ("status" / "item" / "reset").
    ///
    /// This is called while the agent holds its own lock, so anything slow — or anything
    /// that needs the agent (like reading settings) — happens on another thread.
    pub fn on_chat_event(self: &Arc<Self>, payload: &Value) {
        let mut to_say = None;
        {
            let Ok(mut s) = self.st.lock() else { return };
            match payload["kind"].as_str() {
                Some("status") => {
                    if let Some(a) = payload["selection"]["agent"].as_str() {
                        s.agent = agent_name(a);
                    }
                    let busy = payload["busy"].as_bool().unwrap_or(false);
                    let waiting = payload["waitingForYou"].as_bool().unwrap_or(false);
                    if !s.chat_open {
                        if waiting && !s.waiting {
                            to_say = Some(Moment::AgentNeedsYou);
                        } else if s.busy && !busy && !waiting {
                            to_say = Some(Moment::AgentDone);
                        }
                    }
                    s.busy = busy;
                    s.waiting = waiting;
                }
                Some("item") => {
                    if payload["item"]["role"] == "error" && !s.chat_open {
                        to_say = Some(Moment::AgentError);
                        s.busy = false; // the "done" line would be wrong now
                    }
                }
                Some("reset") => {
                    s.busy = payload["snapshot"]["busy"].as_bool().unwrap_or(false);
                    if let Some(a) = payload["snapshot"]["selection"]["agent"].as_str() {
                        s.agent = agent_name(a);
                    }
                }
                _ => {}
            }
        }
        if let Some(m) = to_say {
            let me = self.clone();
            std::thread::spawn(move || me.speak(m));
        }
    }

    /// Every 20 seconds: are you away, back, working long, up late?
    fn tick(&self) {
        let idle = (self.idle)();
        let now = Instant::now();
        let (hour, _, day) = now_local();
        let mut to_say = None;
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
                if day != s.last_day && hour >= 5 {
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
                if (hour >= 23 || hour < 4) && active > Duration::from_secs(20 * 60) {
                    to_say = Some(Moment::LateNight);
                } else if active > Duration::from_secs(90 * 60) && since(s.last_stretch) > Duration::from_secs(90 * 60) {
                    s.last_stretch = Some(now);
                    to_say = Some(Moment::Stretch);
                } else if active > Duration::from_secs(120 * 60) && since(s.last_water) > Duration::from_secs(120 * 60) {
                    s.last_water = Some(now);
                    to_say = Some(Moment::Water);
                } else if s.talk.chance(0.02) {
                    to_say = Some(Moment::Chatter);
                }
            }
        }
        if let Some(m) = to_say {
            self.speak(m);
        }
    }
}
