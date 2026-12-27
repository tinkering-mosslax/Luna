//! Google Calendar connection lifecycle. No URLs, tokens, vault or network calls here.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Attempt(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Session(Attempt);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum State {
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

#[derive(Clone, Copy)]
pub(super) enum Consent {
    /// Only the native OAuth service may supply this after validating the callback.
    Verified,
    Denied,
    Unmatched,
}

#[derive(Clone, Copy)]
pub(super) enum EffectResult {
    Ok,
    /// Credentials were lost, expired, or could not be stored securely.
    Unusable,
}

#[derive(Default)]
pub(super) struct Connection {
    state: State,
    sequence: u64,
}

impl Connection {
    fn next(&mut self) -> Attempt {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("calendar request counter exhausted");
        Attempt(self.sequence)
    }

    pub(super) fn state(&self) -> State {
        self.state
    }

    pub(super) fn start(&mut self) -> Option<Attempt> {
        if !matches!(self.state, State::Disconnected | State::ReconnectRequired) {
            return None;
        }
        let attempt = self.next();
        self.state = State::AwaitingConsent(attempt);
        Some(attempt)
    }

    /// Returns true only when a token exchange should start.
    pub(super) fn consent(&mut self, attempt: Attempt, result: Consent) -> bool {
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

    pub(super) fn exchange_finished(&mut self, attempt: Attempt, result: EffectResult) -> bool {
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
    pub(super) fn refresh(&mut self) -> Option<Attempt> {
        let State::Connected(session) = self.state else {
            return None;
        };
        let attempt = self.next();
        self.state = State::Refreshing { session, attempt };
        Some(attempt)
    }

    pub(super) fn refresh_finished(&mut self, attempt: Attempt, result: EffectResult) -> bool {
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
            EffectResult::Unusable => State::ReconnectRequired,
        };
        true
    }

    /// Cancels in-progress sign-in too. A late effect cannot restore a connection.
    /// The future vault owner must serialize credential commits and cleanup with this generation.
    pub(super) fn disconnect(&mut self) -> Option<Attempt> {
        if matches!(self.state, State::Disconnected | State::Disconnecting(_)) {
            return None;
        }
        let attempt = self.next();
        self.state = State::Disconnecting(attempt);
        Some(attempt)
    }

    pub(super) fn local_credentials_cleared(&mut self, attempt: Attempt) -> bool {
        if self.state != State::Disconnecting(attempt) {
            return false;
        }
        self.state = State::Disconnected;
        true
    }

    pub(super) fn ready_session(&self) -> Option<Session> {
        match self.state {
            State::Connected(session) => Some(session),
            _ => None,
        }
    }

    pub(super) fn current_session(&self) -> Option<Session> {
        match self.state {
            State::Connected(session) | State::Refreshing { session, .. } => Some(session),
            _ => None,
        }
    }
}
