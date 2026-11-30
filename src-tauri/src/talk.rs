//! What Luna says, and when.
//!
//! Everything here is hand-written lines picked by context (time of day, weekday,
//! what just happened) plus a few rules so she never nags:
//! - at most one wellbeing nudge per 45 minutes, and each kind on its own timer;
//! - no line repeats until most of its set has been used;
//! - nothing at all while a full-screen app or presentation is running (checked by the caller).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[cfg_attr(not(windows), allow(dead_code))] // some are reported by the native cat only
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Moment {
    /// Luna just started (usually right after sign-in).
    Startup,
    /// You came back after being away for a while.
    Returned,
    /// First activity on a new day while Luna kept running overnight.
    NewDay,
    AgentDone,
    AgentNeedsYou,
    AgentError,
    Stretch,
    Water,
    LateNight,
    /// Rare, gentle cat chatter while you're around.
    Chatter,
    PickedUp,
    Startled,
    Purr,
    Landed,
    /// She pounced on the wiggling pointer.
    Pounced,
    /// You woke her from a nap.
    Woken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayPart {
    EarlyMorning, // 5–8
    Morning,      // 8–12
    Midday,       // 12–14
    Afternoon,    // 14–17
    Evening,      // 17–21
    Night,        // 21–24
    SmallHours,   // 0–5
}

pub fn day_part(hour: u32) -> DayPart {
    match hour {
        5..=7 => DayPart::EarlyMorning,
        8..=11 => DayPart::Morning,
        12..=13 => DayPart::Midday,
        14..=16 => DayPart::Afternoon,
        17..=20 => DayPart::Evening,
        21..=23 => DayPart::Night,
        _ => DayPart::SmallHours,
    }
}

/// weekday: 0 = Monday … 6 = Sunday
fn lines(m: Moment, part: DayPart, weekday: u32) -> Vec<&'static str> {
    use DayPart::*;
    use Moment::*;
    let mut v: Vec<&'static str> = match (m, part) {
        (Startup | NewDay, EarlyMorning) => vec![
            "Up early! Good morning",
            "Morning! The sun's barely up.",
            "Good morning~ early bird today.",
            "*yawns* Morning already?",
        ],
        (Startup | NewDay, Morning) => vec![
            "Good morning!",
            "Morning! Ready when you are.",
            "Good morning~ let's have a nice day.",
            "Mrrp! Good morning.",
            "Morning! I saved you a sunny spot.",
        ],
        (Startup | NewDay, Midday) => vec![
            "Good afternoon! Had lunch yet?",
            "Hi! It's lunchtime-ish",
            "Afternoon! Don't skip lunch.",
        ],
        (Startup | NewDay, Afternoon) => vec![
            "Good afternoon!",
            "Hi there! Afternoon already.",
            "Afternoon~ I'm here if you need me.",
        ],
        (Startup | NewDay, Evening) => vec![
            "Good evening!",
            "Evening! How was your day?",
            "Hi! Cosy evening mode",
        ],
        (Startup | NewDay, Night) => vec![
            "Good evening~ it's getting late.",
            "Night owl session? I'm here.",
            "Hi! Don't stay up too late",
        ],
        (Startup | NewDay, SmallHours) => vec![
            "Still up?",
            "It's really late… hi though.",
            "Midnight coding? I'll keep you company.",
        ],
        (Returned, EarlyMorning | Morning) => vec!["Welcome back!", "Oh, you're back! Morning~", "Hi again!"],
        (Returned, Midday) => vec!["Welcome back! Good lunch?", "Back already? Hi!", "Hi again~"],
        (Returned, Afternoon | Evening) => vec!["Welcome back!", "There you are!", "Hi again~ missed you.", "Oh! Hi!"],
        (Returned, Night | SmallHours) => vec!["Welcome back~ it's late!", "Oh, you're back. Hi"],
        (AgentDone, _) => vec![
            "{agent} finished!",
            "Done! {agent} has an answer for you.",
            "{agent}'s reply is ready~",
            "All done! Come see.",
        ],
        (AgentNeedsYou, _) => vec![
            "{agent} needs your OK.",
            "Psst… {agent} is waiting for you.",
            "{agent} wants to ask you something.",
        ],
        (AgentError, _) => vec!["Uh oh, {agent} hit a snag.", "Hmm, something went wrong.", "{agent} got stuck. Take a look?"],
        (Stretch, _) => vec![
            "Time for a stretch?",
            "You've been at it a while. Stretch with me?",
            "*stretches* Your turn!",
            "Shoulders down, deep breath~",
        ],
        (Water, _) => vec!["Sip of water?", "Remember to drink some water~", "Hydration check!"],
        (LateNight, _) => vec![
            "It's late… maybe wrap up soon?",
            "Sleep is good for brains too~",
            "Past bedtime! Just saying",
        ],
        (Chatter, EarlyMorning | Morning) => vec!["*purrs*", "Mrrp.", "Nice morning~", "*watches the cursor*"],
        (Chatter, _) => vec!["*purrs*", "Mrrp.", "*tail swish*", "Just keeping you company~", "*watches the cursor*", "Meow."],
        (PickedUp, _) => vec!["Hey!", "Wheee~", "Where are we going?", "Mrrrp?!"],
        (Startled, _) => vec!["Whoa!", "Hey, my perch!", "Eep!", "Mrow!"],
        (Purr, _) => vec!["*purrs*", "*purrrr*", "Mrrp~"],
        (Landed, _) => vec!["Nailed it.", "*lands gracefully*", "Ta-da!"],
        (Pounced, _) => vec!["Got it!", "*pounce*", "Mine!", "Almost had it."],
        (Woken, Night | SmallHours) => vec!["Mrrp… it's late.", "*yawns* Still up?"],
        (Woken, _) => vec!["Mrrp… I was napping.", "*yawns* Hi.", "Oh! Hello."],
    };
    // A few day-specific extras.
    if matches!(m, Startup | NewDay) && matches!(part, EarlyMorning | Morning) {
        match weekday {
            0 => v.push("Happy Monday! Let's ease in."),
            4 => v.push("It's Friday! Almost there~"),
            5 | 6 => v.push("Weekend morning~ no rush."),
            _ => {}
        }
    }
    v
}

pub struct Talk {
    rng: u64,
    recent: HashMap<Moment, VecDeque<&'static str>>,
    last: HashMap<Moment, Instant>,
    last_nudge: Option<Instant>,
}

impl Talk {
    pub fn new(seed: u64) -> Talk {
        Talk { rng: seed | 1, recent: HashMap::new(), last: HashMap::new(), last_nudge: None }
    }

    fn rand(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.rand() < p
    }

    /// How long since this kind of line was said.
    pub fn since(&self, m: Moment, now: Instant) -> Option<Duration> {
        self.last.get(&m).map(|t| now.saturating_duration_since(*t))
    }

    /// Pick a line for the moment. `agent` replaces {agent}. Returns None when it's
    /// too soon to say this kind of thing again.
    pub fn line(&mut self, m: Moment, hour: u32, weekday: u32, agent: &str, now: Instant) -> Option<String> {
        let min_gap = match m {
            Moment::Stretch | Moment::Water | Moment::LateNight => Duration::from_secs(45 * 60),
            Moment::Chatter => Duration::from_secs(25 * 60),
            Moment::PickedUp | Moment::Landed | Moment::Purr => Duration::from_secs(90),
            Moment::Startled => Duration::from_secs(20),
            _ => Duration::ZERO,
        };
        if let Some(d) = self.since(m, now) {
            if d < min_gap {
                return None;
            }
        }
        if matches!(m, Moment::Stretch | Moment::Water | Moment::LateNight) {
            if let Some(t) = self.last_nudge {
                if now.saturating_duration_since(t) < Duration::from_secs(45 * 60) {
                    return None;
                }
            }
            self.last_nudge = Some(now);
        }
        let options = lines(m, day_part(hour), weekday);
        let recent = self.recent.entry(m).or_default().clone();
        let fresh: Vec<&'static str> = options.iter().copied().filter(|l| !recent.contains(l)).collect();
        let pool = if fresh.is_empty() { options.clone() } else { fresh };
        let pick = pool[((self.rand() * pool.len() as f64) as usize).min(pool.len() - 1)];
        let rec = self.recent.entry(m).or_default();
        rec.push_back(pick);
        while rec.len() > options.len().saturating_sub(1).max(1) {
            rec.pop_front();
        }
        self.last.insert(m, now);
        let name = if agent.is_empty() { "Your agent" } else { agent };
        Some(pick.replace("{agent}", name))
    }
}

/// How long a line stays on screen: long enough to read, never lingering.
pub fn show_for(text: &str) -> Duration {
    let words = text.split_whitespace().count() as u64;
    Duration::from_millis((1800 + words * 320).clamp(2500, 7000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greetings_follow_the_time_of_day() {
        let mut t = Talk::new(5);
        let now = Instant::now();
        let morning = t.line(Moment::Startup, 9, 2, "", now).unwrap();
        assert!(lines(Moment::Startup, DayPart::Morning, 2).iter().any(|l| *l == morning));
        let late = t.line(Moment::Startup, 1, 2, "", now).unwrap();
        assert!(lines(Moment::Startup, DayPart::SmallHours, 2).iter().any(|l| *l == late));
    }

    #[test]
    fn agent_name_is_filled_in() {
        let mut t = Talk::new(9);
        for k in 0..10 {
            let l = t.line(Moment::AgentNeedsYou, 10, 0, "Claude", Instant::now() + Duration::from_secs(k)).unwrap();
            assert!(!l.contains("{agent}"));
        }
    }

    #[test]
    fn nudges_never_nag() {
        let mut t = Talk::new(3);
        let t0 = Instant::now();
        assert!(t.line(Moment::Stretch, 15, 1, "", t0).is_some());
        // a different nudge right after is held back (shared 45-minute gap)
        assert!(t.line(Moment::Water, 15, 1, "", t0 + Duration::from_secs(60)).is_none());
        assert!(t.line(Moment::Water, 15, 1, "", t0 + Duration::from_secs(46 * 60)).is_some());
    }

    #[test]
    fn lines_do_not_repeat_back_to_back() {
        let mut t = Talk::new(11);
        let mut prev = String::new();
        for k in 0..30 {
            let l = t.line(Moment::AgentDone, 10, 0, "Pi", Instant::now() + Duration::from_secs(k)).unwrap();
            assert_ne!(l, prev);
            prev = l;
        }
    }
}
