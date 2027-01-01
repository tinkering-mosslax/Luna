//! A connection's lifecycle, the same for every provider. No URLs, tokens, vault or network
//! calls here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Attempt(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Session(Attempt);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Disconnected,
    AwaitingConsent(Attempt),
    Exchanging(Attempt),
    Connected(Session),
    Refreshing {
        session: Session,
        attempt: Attempt,
    },
    ReconnectRequired,
    Disconnecting(Attempt),
}

/// Allowing more, beside a connection that stays in use meanwhile. Only a full yes replaces its
/// session; anything else leaves it as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Widening {
    #[default]
    No,
    AwaitingConsent(Attempt),
    Exchanging(Attempt),
}

#[derive(Clone, Copy)]
pub(crate) enum Consent {
    /// Only the native OAuth service may supply this after validating the callback.
    Verified,
    Denied,
    #[cfg_attr(not(test), allow(dead_code))]
    Unmatched,
}

#[derive(Clone, Copy)]
pub(crate) enum EffectResult {
    Ok,
    /// Credentials were lost, expired, or could not be stored securely.
    Unusable,
}

#[derive(Default)]
pub(crate) struct Connection {
    state: State,
    widening: Widening,
    sequence: u64,
}

impl Connection {
    fn next(&mut self) -> Attempt {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("connection counter exhausted");
        Attempt(self.sequence)
    }

    pub(crate) fn state(&self) -> State {
        self.state
    }

    pub(crate) fn widening(&self) -> Widening {
        self.widening
    }

    /// Only while there is a session to add to, and once at a time.
    pub(crate) fn widen(&mut self) -> Option<Attempt> {
        if self.widening != Widening::No { return None; }
        self.current_session()?;
        let attempt = self.next();
        self.widening = Widening::AwaitingConsent(attempt);
        Some(attempt)
    }

    /// Returns true only when a token exchange should start.
    pub(crate) fn widen_consent(&mut self, attempt: Attempt, result: Consent) -> bool {
        if self.widening != Widening::AwaitingConsent(attempt) { return false; }
        match result {
            Consent::Verified => {
                self.widening = Widening::Exchanging(attempt);
                true
            }
            Consent::Denied => {
                self.widening = Widening::No;
                false
            }
            Consent::Unmatched => false,
        }
    }

    /// Returns true only when the wider sign-in is the one in use now. A refresh of the one
    /// before it that is still under way then no longer counts.
    pub(crate) fn widen_finished(&mut self, attempt: Attempt, result: EffectResult) -> bool {
        if self.widening != Widening::Exchanging(attempt) { return false; }
        self.widening = Widening::No;
        if !matches!(result, EffectResult::Ok) { return false; }
        self.state = State::Connected(Session(attempt));
        true
    }

    /// You decided otherwise.
    pub(crate) fn stop_widening(&mut self) {
        self.widening = Widening::No;
    }

    pub(crate) fn start(&mut self) -> Option<Attempt> {
        if !matches!(self.state, State::Disconnected | State::ReconnectRequired) {
            return None;
        }
        let attempt = self.next();
        self.state = State::AwaitingConsent(attempt);
        Some(attempt)
    }

    /// Returns true only when a token exchange should start.
    pub(crate) fn consent(&mut self, attempt: Attempt, result: Consent) -> bool {
        if self.state != State::AwaitingConsent(attempt) {
            return false;
        }
        match result {
            Consent::Verified => {
                self.state = State::Exchanging(attempt);
                true
            }
            Consent::Denied => {
                self.state = State::Disconnected;
                false
            }
            Consent::Unmatched => false,
        }
    }

    pub(crate) fn exchange_finished(&mut self, attempt: Attempt, result: EffectResult) -> bool {
        if self.state != State::Exchanging(attempt) {
            return false;
        }
        self.state = match result {
            EffectResult::Ok => State::Connected(Session(attempt)),
            EffectResult::Unusable => State::ReconnectRequired,
        };
        true
    }

    /// Refresh pauses new requests but does not create a new connection identity.
    pub(crate) fn refresh(&mut self) -> Option<Attempt> {
        let State::Connected(session) = self.state else {
            return None;
        };
        let attempt = self.next();
        self.state = State::Refreshing { session, attempt };
        Some(attempt)
    }

    pub(crate) fn refresh_finished(&mut self, attempt: Attempt, result: EffectResult) -> bool {
        let State::Refreshing {
            session,
            attempt: pending,
        } = self.state
        else {
            return false;
        };
        if attempt != pending {
            return false;
        }
        self.state = match result {
            EffectResult::Ok => State::Connected(session),
            EffectResult::Unusable => {
                self.widening = Widening::No; // (nothing left to add to)
                State::ReconnectRequired
            }
        };
        true
    }

    /// Cancels in-progress sign-in too. A late effect cannot restore a connection.
    /// The sign-in's owner saves and clears its credential in turn with this (see mod.rs).
    pub(crate) fn disconnect(&mut self) -> Option<Attempt> {
        if matches!(self.state, State::Disconnected | State::Disconnecting(_)) {
            return None;
        }
        let attempt = self.next();
        self.state = State::Disconnecting(attempt);
        self.widening = Widening::No;
        Some(attempt)
    }

    pub(crate) fn local_credentials_cleared(&mut self, attempt: Attempt) -> bool {
        if self.state != State::Disconnecting(attempt) {
            return false;
        }
        self.state = State::Disconnected;
        true
    }

    pub(crate) fn ready_session(&self) -> Option<Session> {
        match self.state {
            State::Connected(session) => Some(session),
            _ => None,
        }
    }

    pub(crate) fn current_session(&self) -> Option<Session> {
        match self.state {
            State::Connected(session) | State::Refreshing { session, .. } => Some(session),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Connection {
        let mut c = Connection::default();
        let attempt = c.start().unwrap();
        assert!(c.widen().is_none(), "nothing to add to yet");
        assert!(c.consent(attempt, Consent::Verified) && c.exchange_finished(attempt, EffectResult::Ok));
        c
    }

    #[test]
    fn allowing_more_replaces_the_session_only_after_a_full_yes() {
        let mut c = connected();
        let before = c.ready_session();
        for stop in 0..4 {
            let attempt = c.widen().unwrap();
            assert!(c.widen().is_none());
            assert_eq!(c.ready_session(), before, "in use meanwhile");
            assert!(!c.widen_finished(attempt, EffectResult::Ok), "not before you said yes");
            match stop {
                0 => assert!(!c.widen_consent(attempt, Consent::Denied)),
                1 => c.stop_widening(),
                2 => assert!(c.widen_consent(attempt, Consent::Verified) && !c.widen_finished(attempt, EffectResult::Unusable)),
                _ => {
                    assert!(!c.widen_consent(attempt, Consent::Unmatched) && c.widen_consent(attempt, Consent::Verified));
                    c.stop_widening();
                }
            }
            assert!(!c.widen_consent(attempt, Consent::Verified) && !c.widen_finished(attempt, EffectResult::Ok), "too late");
            assert_eq!((c.ready_session(), c.widening()), (before, Widening::No));
        }
        // a refresh under way when the wider one arrives belongs to the past
        let refresh = c.refresh().unwrap();
        let attempt = c.widen().unwrap();
        assert!(c.widen_consent(attempt, Consent::Verified) && c.widen_finished(attempt, EffectResult::Ok));
        assert!(c.ready_session().is_some() && c.ready_session() != before);
        assert!(!c.refresh_finished(refresh, EffectResult::Unusable) && c.ready_session().is_some());
    }

    #[test]
    fn an_ended_or_disconnected_account_cannot_get_more() {
        let mut c = connected();
        let attempt = c.widen().unwrap();
        assert!(c.widen_consent(attempt, Consent::Verified));
        let cleanup = c.disconnect().unwrap();
        assert!(!c.widen_finished(attempt, EffectResult::Ok) && c.state() == State::Disconnecting(cleanup) && c.widen().is_none());
        let mut c = connected();
        let (refresh, attempt) = (c.refresh().unwrap(), c.widen().unwrap());
        assert!(c.refresh_finished(refresh, EffectResult::Unusable));
        assert!(!c.widen_consent(attempt, Consent::Verified) && c.state() == State::ReconnectRequired && c.widen().is_none());
    }
}
