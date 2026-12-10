//! The Review request owns Luna's speech area until the request and panel are gone.

pub(super) struct ReviewSpeech<T> {
    waiting: bool,
    panel_open: bool,
    epoch: u64,
    pending: Option<T>,
}

impl<T> Default for ReviewSpeech<T> {
    fn default() -> Self {
        Self { waiting: false, panel_open: false, epoch: 0, pending: None }
    }
}

impl<T> ReviewSpeech<T> {
    pub(super) fn state(&self) -> (bool, u64) {
        (self.waiting || self.panel_open, self.epoch)
    }

    pub(super) fn set_waiting(&mut self, waiting: bool) {
        let was_muted = self.state().0;
        self.waiting = waiting;
        self.clear_on_mute(was_muted);
    }

    pub(super) fn set_panel_open(&mut self, open: bool) {
        let was_muted = self.state().0;
        self.panel_open = open;
        self.clear_on_mute(was_muted);
    }

    fn clear_on_mute(&mut self, was_muted: bool) {
        if !was_muted && self.state().0 {
            self.pending = None;
            // A short request might finish between two frames. Still invalidate
            // any speech that was already drawn when it arrived.
            self.epoch = self.epoch.wrapping_add(1);
        }
    }

    pub(super) fn offer(&mut self, next: T, replace: impl FnOnce(&T) -> bool) -> bool {
        if self.state().0 || self.pending.as_ref().is_some_and(|old| !replace(old)) {
            return false;
        }
        self.pending = Some(next);
        true
    }

    pub(super) fn discard_if(&mut self, discard: impl FnOnce(&T) -> bool) {
        if self.pending.as_ref().is_some_and(discard) { self.pending = None; }
    }

    pub(super) fn take(&mut self) -> Option<T> {
        self.pending.take()
    }
}

#[cfg(test)]
mod tests {
    use super::ReviewSpeech;

    #[test]
    fn drops_pending_and_new_speech_until_both_request_and_panel_end() {
        let mut speech = ReviewSpeech::default();
        assert!(speech.offer("already queued", |_| true));
        speech.set_waiting(true);
        assert_eq!(speech.state(), (true, 1));
        assert_eq!(speech.take(), None);
        assert!(!speech.offer("late reply", |_| true));
        speech.set_panel_open(true);
        speech.set_waiting(false);
        assert!(!speech.offer("widget notice during closing motion", |_| true));
        speech.set_panel_open(false);
        assert_eq!(speech.state(), (false, 1));
        assert_eq!(speech.take(), None);
        assert!(speech.offer("new speech", |_| true));
        assert_eq!(speech.take(), Some("new speech"));
    }

    #[test]
    fn leaving_the_panel_muted_does_not_resume_speech_for_a_pending_request() {
        let mut speech = ReviewSpeech::<&str>::default();
        speech.set_panel_open(true);
        speech.set_waiting(true);
        speech.set_panel_open(false);
        assert_eq!(speech.state(), (true, 1));
        speech.set_waiting(false);
        speech.set_waiting(true);
        speech.set_waiting(false);
        assert_eq!(speech.state(), (false, 2)); // invalidate even between frames
    }

    #[test]
    fn preserves_widget_priority_and_revocation_when_not_muted() {
        let mut speech = ReviewSpeech::default();
        assert!(speech.offer("widget", |_| true));
        assert!(!speech.offer("ordinary", |old| *old != "widget"));
        speech.discard_if(|old| *old == "widget");
        assert_eq!(speech.take(), None);
    }
}
