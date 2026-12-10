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
    pending: VecDeque<FinishedReply>,
    active: Option<(FinishedReply, Instant)>,
    deferred: bool,
    grouped: bool,
}

impl ReplyNotices {
    pub(super) fn sync_unread(&mut self, unread: Vec<u64>) {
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

    pub(super) fn unread_count(&self) -> usize {
        self.unread.len()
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

    pub(super) fn advance(&mut self, now: Instant, waiting: bool, hovering: bool, pressed: bool) -> Option<&FinishedReply> {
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
        if !hovering && !pressed && self.active.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.active = None;
        }
        if !pressed && self.active.is_none() {
            self.active = self.pending.pop_front().map(|r| (r, now + Duration::from_secs(5)));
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
    fn approval_pauses_a_notice_and_reading_it_prevents_a_replay() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        let later = now + Duration::from_secs(60);
        notices.sync_unread(vec![2]);
        notices.push(reply(2));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
        assert!(notices.advance(now, true, false, false).is_none());
        assert!(notices.advance(later, true, false, false).is_none());
        assert_eq!(notices.advance(later, false, false, false).unwrap().chat, 2);
        assert!(notices.advance(later, true, false, false).is_none());
        notices.sync_unread(vec![]);
        assert!(notices.advance(later, false, false, false).is_none());
    }

    #[test]
    fn replies_behind_approval_are_grouped_but_normal_notices_keep_their_target() {
        let mut notices = ReplyNotices::default();
        let now = Instant::now();
        notices.sync_unread(vec![2, 3]);
        notices.push(reply(2));
        notices.push(reply(3));
        assert!(notices.advance(now, true, false, false).is_none());
        assert!(notices.advance(now, false, false, false).is_none());
        assert_eq!(notices.unread_count(), 2);
        assert!(notices.grouped());
        notices.sync_unread(vec![]);
        assert!(!notices.grouped());
        notices.sync_unread(vec![2, 3]);

        notices.push(reply(3));
        notices.push(reply(2));
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 3);
        assert_eq!(notices.advance(now + Duration::from_secs(6), false, true, false).unwrap().chat, 3);
        notices.dismiss(3);
        assert_eq!(notices.advance(now, false, false, false).unwrap().chat, 2);
    }
}
