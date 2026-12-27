//! Timed reply notices never consume unread state. The chat registry owns that state.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct FinishedReply {
    pub(super) chat: u64,
    pub(super) teaser: String,
}

#[derive(Default)]
pub(super) struct ReplyNotices {
    unread: Vec<u64>,
    /// The chat on screen: its reply is in front of you, so its notice waits.
    on_screen: Option<u64>,
    pending: VecDeque<FinishedReply>,
    active: Option<(FinishedReply, Instant)>,
    deferred: bool,
    grouped: bool,
}

impl ReplyNotices {
    pub(super) fn sync_unread(&mut self, unread: Vec<u64>, on_screen: Option<u64>) {
        self.on_screen = on_screen;
        self.pending.retain(|r| unread.contains(&r.chat));
        if self.active.as_ref().is_some_and(|(r, _)| !unread.contains(&r.chat)) {
            self.active = None;
        }
        self.unread = unread;
        if self.unread.is_empty() {
            self.grouped = false;
        }
    }

    pub(super) fn grouped(&self) -> bool {
        self.grouped
    }

    pub(super) fn push(&mut self, reply: FinishedReply) {
        if self.unread.contains(&reply.chat) {
            self.pending.retain(|r| r.chat != reply.chat);
            self.pending.push_back(reply);
        }
    }

    /// Unread replies, but for one you're looking at.
    pub(super) fn unread_count(&self) -> usize {
        self.unread.iter().filter(|id| Some(**id) != self.on_screen).count()
    }

    pub(super) fn clear_timed(&mut self) {
        self.active = None;
        self.pending.clear();
        self.deferred = false;
        self.grouped = false;
    }

    pub(super) fn dismiss(&mut self, chat: u64) {
        if self.active.as_ref().is_some_and(|(r, _)| r.chat == chat) {
            self.active = None;
        }
    }

    pub(super) fn advance(&mut self, now: Instant, waiting: bool, preview_engaged: bool, pressed: bool) -> Option<&FinishedReply> {
        if waiting {
            // Pause the notice rather than letting its time run behind Review request.
            if let Some((active, _)) = self.active.take() {
                if !self.pending.iter().any(|r| r.chat == active.chat) {
                    self.pending.push_front(active);
                }
            }
            self.deferred |= !self.pending.is_empty();
            return None;
        }
        if std::mem::take(&mut self.deferred) && self.unread_count() > 1 {
            // After an approval, a single unread list replaces a backlog of timed pills.
            self.clear_timed();
            self.grouped = true;
        }
        // The renderer still owns this notice while its teaser is closing. Don't
        // replace the text or click target until the collapsed pill has been painted.
        if !preview_engaged && !pressed && self.active.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.active = None;
        }
        if let Some((reply, _)) = self.active.take_if(|(r, _)| Some(r.chat) == self.on_screen) {
            self.pending.push_front(reply);
        }
        if !pressed && self.active.is_none() {
            let next = self.pending.iter().position(|r| Some(r.chat) != self.on_screen);
            self.active = next.and_then(|i| self.pending.remove(i)).map(|r| (r, now + Duration::from_secs(5)));
        }
        self.active.as_ref().map(|(r, _)| r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(chat: u64) -> FinishedReply {
        FinishedReply { chat, teaser: String::new() }
    }

    #[test]
    fn expired_teaser_finishes_collapsing_before_the_next_reply_takes_over() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        let expired = now + Duration::from_secs(6);
        notices.sync_unread(vec![2, 3], None);
        notices.push(reply(2));
        notices.push(reply(3));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
        assert_eq!(notices.advance(expired, false, true, false).unwrap().chat, 2);
        // Leaving and re-entering mid-collapse both keep the same reply.
        for ms in [1, 50, 100, 150] {
            assert_eq!(notices.advance(expired + Duration::from_millis(ms), false, true, false).unwrap().chat, 2);
        }
        let collapsed = expired + Duration::from_millis(200);
        assert_eq!(notices.advance(collapsed, false, false, true).unwrap().chat, 2);
        assert_eq!(notices.advance(collapsed, false, false, false).unwrap().chat, 3);
        notices.dismiss(3);
        assert!(notices.advance(collapsed, false, false, false).is_none());
        assert_eq!(notices.unread_count(), 2, "expiry and dismissal do not mark replies read");
    }

    #[test]
    fn expiry_returns_to_unread_pill_without_reusing_a_removed_teaser() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        let expired = now + Duration::from_secs(6);
        notices.sync_unread(vec![2], None);
        notices.push(reply(2));
        assert!(notices.advance(now, false, false, false).is_some());
        assert!(notices.advance(expired, false, true, false).is_some());
        assert!(notices.advance(expired, false, false, false).is_none());
        assert_eq!(notices.unread_count(), 1);

        notices.push(reply(2));
        assert!(notices.advance(expired, false, true, false).is_some());
        notices.sync_unread(vec![], None);
        assert!(notices.advance(expired, false, true, false).is_none());
    }

    #[test]
    fn a_reply_waits_only_while_its_own_chat_is_on_screen() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        notices.sync_unread(vec![2, 3], Some(2));
        notices.push(reply(2));
        notices.push(reply(3));
        assert_eq!(notices.unread_count(), 1);
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 3);
        // that one comes on screen instead, then the panel closes
        notices.sync_unread(vec![2, 3], Some(3));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
        notices.sync_unread(vec![2], Some(2));
        assert!(notices.advance(now, false, false, false).is_none());
        assert_eq!(notices.unread_count(), 0);
        notices.sync_unread(vec![2], None);
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2, "its preview is kept");
    }

    #[test]
    fn approval_pauses_a_notice_and_reading_it_prevents_a_replay() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        let later = now + Duration::from_secs(60);
        notices.sync_unread(vec![2], None);
        notices.push(reply(2));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
        assert!(notices.advance(now, true, false, false).is_none());
        assert!(notices.advance(later, true, false, false).is_none());
        assert_eq!(notices.advance(later, false, false, false).unwrap().chat, 2);
        assert!(notices.advance(later, true, false, false).is_none());
        notices.sync_unread(vec![], None);
        assert!(notices.advance(later, false, false, false).is_none());
    }

    #[test]
    fn replies_behind_approval_are_grouped_but_normal_notices_keep_their_target() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        notices.sync_unread(vec![2, 3], None);
        notices.push(reply(2));
        notices.push(reply(3));
        assert!(notices.advance(now, true, false, false).is_none());
        assert!(notices.advance(now, false, false, false).is_none());
        assert_eq!(notices.unread_count(), 2);
        assert!(notices.grouped());
        notices.sync_unread(vec![], None);
        assert!(!notices.grouped());
        notices.sync_unread(vec![2, 3], None);

        notices.push(reply(3));
        notices.push(reply(2));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 3);
        assert_eq!(notices.advance(now + Duration::from_secs(6), false, true, false).unwrap().chat, 3);
        notices.dismiss(3);
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
    }
}
