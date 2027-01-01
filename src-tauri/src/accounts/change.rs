//! What becomes of something you asked for that can't be taken back: Idle → Sending → Applied,
//! Failed or Unknown. No network here. A confirmed send cannot be repeated; an unconfirmed
//! send requires the user to check first.
//! Luna's and not a widget's, as a widget can close halfway, or be wrong.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Attempt(u64);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum State {
    #[default]
    Idle,
    Sending(Attempt),
    Applied,
    Failed,
    /// The provider was asked and didn't answer.
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    Applied,
    Failed,
    Unknown,
}

#[derive(Default)]
pub(super) struct Changes {
    sequence: u64,
    all: BTreeMap<String, State>,
}

impl Changes {
    pub(super) fn state(&self, what: &str) -> State {
        self.all.get(what).copied().unwrap_or_default()
    }

    /// Read the journal only for a new entry in this process. "pending" on disk may mean Luna
    /// closed after dispatch but before the provider replied.
    pub(super) fn restore(&mut self, what: &str, record: Option<&[u8]>) -> Result<State, String> {
        if self.state(what) != State::Idle { return Ok(self.state(what)); }
        let state = match record {
            None => State::Idle,
            Some(b"applied") => State::Applied,
            Some(b"pending") => State::Unknown,
            Some(b"failed") => State::Failed,
            Some(_) => return Err("Luna can’t verify the previous send. Check Sent before sending outside Luna.".into()),
        };
        if state != State::Idle { self.all.insert(what.into(), state); }
        Ok(state)
    }

    /// `checked`: the user checked an unconfirmed send and asked to try again.
    pub(super) fn begin(&mut self, what: &str, checked: bool) -> Result<Attempt, State> {
        match self.state(what) {
            State::Idle | State::Failed => {}
            State::Unknown if checked => {}
            state => return Err(state),
        }
        self.sequence = self.sequence.checked_add(1).expect("change counter exhausted");
        let attempt = Attempt(self.sequence);
        self.all.insert(what.into(), State::Sending(attempt));
        Ok(attempt)
    }

    /// False: it wasn't this attempt that was waited for.
    pub(super) fn finished(&mut self, what: &str, attempt: Attempt, outcome: Outcome) -> bool {
        if self.state(what) != State::Sending(attempt) { return false; }
        self.all.insert(what.into(), match outcome {
            Outcome::Applied => State::Applied,
            Outcome::Failed => State::Failed,
            Outcome::Unknown => State::Unknown,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_blocks_confirmed_and_requires_a_check_after_interruption() {
        let mut all = Changes::default();
        assert_eq!(all.restore("sent", Some(b"applied")).unwrap(), State::Applied);
        assert_eq!(all.begin("sent", true), Err(State::Applied));
        assert_eq!(all.restore("interrupted", Some(b"pending")).unwrap(), State::Unknown);
        assert_eq!(all.begin("interrupted", false), Err(State::Unknown));
        let attempt = all.begin("interrupted", true).unwrap();
        assert_eq!(all.restore("interrupted", Some(b"pending")).unwrap(), State::Sending(attempt));
        assert!(all.restore("damaged", Some(b"")).is_err());
    }

    #[test]
    fn a_letter_goes_out_once() {
        let mut all = Changes::default();
        let first = all.begin("a", false).unwrap();
        assert_eq!(all.begin("a", true), Err(State::Sending(first)), "not twice at the same time");
        assert!(all.begin("b", false).is_ok(), "each is on its own");
        assert!(all.finished("a", first, Outcome::Failed));
        assert!(!all.finished("a", first, Outcome::Applied), "a late answer changes nothing");
        let second = all.begin("a", false).unwrap();
        assert!(!all.finished("a", first, Outcome::Applied));
        assert!(all.finished("a", second, Outcome::Unknown));
        assert_eq!(all.begin("a", false), Err(State::Unknown));
        let third = all.begin("a", true).unwrap();
        assert!(all.finished("a", third, Outcome::Applied));
        assert_eq!(all.begin("a", false), Err(State::Applied));
        assert_eq!(all.begin("a", true), Err(State::Applied), "checking cannot override a confirmed send");
    }
}
