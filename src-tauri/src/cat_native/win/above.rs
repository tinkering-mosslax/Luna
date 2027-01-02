//! What's over her head: the dots, "Reply", "Review request", a widget's message. When it shows
//! and on which side of her; `draw.rs` paints it.
use super::*;

pub(super) const STATUS_MORPH_TIME: f64 = 0.22;

#[derive(Clone, PartialEq)]
pub(super) enum BubbleInk {
    Dots,
    Words(String),
    Pill(String),
}

impl BubbleInk {
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Self::Dots => None,
            Self::Words(text) | Self::Pill(text) => Some(text),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(&self, cv: &mut Canvas, shape: &BubbleShape, mask: Option<&(Vec<u8>, i32, i32)>, theme: &BubbleTheme, phase: f64, hovered: bool, boost: bool, revealing: bool) {
        let dpi = shape.dpi;
        if shape.opacity <= 0.0 {
            return;
        }
        if *self == Self::Dots {
            for i in 0..3 {
                let wave = 0.5 + 0.5 * (std::f64::consts::TAU * (phase / 1.2) - i as f64 * 0.9).sin();
                let r = 2.6 * dpi * (0.85 + 0.15 * wave);
                let (px, py) = shape.working_dot_center(i);
                let (ink, alpha) = if hovered { (theme.ink, 0.75 + 0.25 * wave) }
                    else { (theme.muted, 0.35 + 0.65 * wave) };
                paint_dot(cv, px, py, r, ink, alpha * shape.opacity);
            }
        } else if let Some((cov, tw, th)) = mask {
            let marker = if matches!(self, Self::Pill(_)) { 12.0 * dpi } else { 0.0 };
            let x = (shape.x + (shape.w - *tw as f64 - marker) / 2.0).round();
            let y = (shape.y + (shape.h - *th as f64) / 2.0).round();
            if marker > 0.0 {
                let (px, py) = shape.map(x + 3.5 * dpi, shape.y + shape.h / 2.0);
                paint_dot(cv, px, py, 3.5 * dpi, theme.ink, shape.opacity);
            }
            let paint = if revealing { paint_revealing_text } else { paint_text };
            paint(cv, shape, cov, *tw, *th, x + marker.round(), y, theme.ink, boost);
        }
    }
}

pub(super) struct StatusMorph {
    pub(super) from: BubbleShape,
    pub(super) ink: BubbleInk,
    pub(super) since: Instant,
    // The incoming label's opacity at the start of a reply morph. On reversal,
    // it starts where the outgoing label was last painted rather than at zero.
    pub(super) reveal: Option<f64>,
    // Latched once the target glass has been laid out. Small changes to the
    // target during the animation shouldn't change the clock under it.
    pub(super) duration: Option<f64>,
}

impl StatusMorph {
    pub(super) fn progress(&self, now: Instant) -> f64 {
        (now - self.since).as_secs_f64() / self.duration.unwrap_or(STATUS_MORPH_TIME)
    }
}

pub(super) struct StatusVisual {
    pub(super) shape: BubbleShape,
    pub(super) ink: BubbleInk,
    pub(super) morph: Option<StatusMorph>,
    pub(super) mix: f64,
}

/// Status pills whose words grow out of them on hover (the rest keep their label).
pub(super) fn previews_on_hover(status: Option<Status>) -> bool {
    matches!(status, Some(Status::Finished(_) | Status::Alert | Status::Message(_)))
}

impl StatusVisual {
    pub(super) fn reply_preview_in_flight(&self) -> bool {
        matches!(self.ink, BubbleInk::Words(_))
            || self.morph.as_ref().is_some_and(|m| m.reveal.is_some())
    }
}

/// How long the pointer rests on "Review request" before the approval panel opens by itself:
/// long enough that passing over it doesn't open anything.
pub(super) const ASK_HOVER_OPEN: Duration = Duration::from_millis(35);

/// The pill lifts toward you over this long while the pointer rests on it.
pub(super) const ASK_HOVER_LIFT: f64 = 0.035;

/// A panel that was asked for but never came out gives the pill back after this long.
pub(super) const ASK_PANEL_WAIT: Duration = Duration::from_secs(5);

/// What was clicked goes in at the click, and waits this long for its panel to be on its way.
pub(super) const STATUS_CLICK_WAIT: Duration = Duration::from_millis(1200);

/// How long a chat being opened may take to say which one it is.
pub(super) const CHAT_KNOWN_WAIT: Duration = Duration::from_millis(750);

impl State {
    /// The side what's over her head takes: her menu row keeps clear of it.
    pub(super) fn notice_claim(&self) -> Option<(DotsSide, f64)> {
        self.claim
    }

    pub(super) fn notice_above(&self) -> bool {
        self.status_hit.is_none_or(|(_, by, _, bh)| by + bh <= self.cat_box.1 as f64 + self.ui())
    }

    /// Which menu button is at this screen point.
    pub(super) fn on_status(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x as f64, y as f64);
        let m = (3.0 * self.ui()).round();
        self.status_hit.map(|(bx, by, bw, bh)| x >= bx - m && x <= bx + bw + m && y >= by - m && y <= by + bh + m).unwrap_or(false)
    }

    /// Rest the pointer on "Review request" and its panel opens, as a click on it would.
    /// Not while she's carried, pressed or leaving, nor over a panel that's already open.
    pub(super) fn open_ask_on_hover(&mut self, now: Instant) {
        // The panel "Review request" opened: the pill stays away until the page leaves its
        // approval view (closed, or back to a chat), the request is answered, or the panel
        // never came out.
        let approving = self.shared.approving.load(Ordering::SeqCst);
        if let Some((asked, seen)) = self.ask_panel {
            let left = seen && !approving;
            if !self.inputs.waiting || left || (!seen && now.duration_since(asked) >= ASK_PANEL_WAIT) {
                self.ask_panel = None;
                self.last_key = None;
            } else if approving {
                self.ask_panel = Some((asked, true));
            }
        }
        if self.ask_panel.is_some() || approving {
            // The pill coming back under a resting pointer must not open it all over again.
            self.ask_hover = Some((now, true));
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        if !(self.status_target == Some(Status::Ask) && self.on_status(pt.x, pt.y)) {
            // Only a pointer that's really off a pill on screen lets it open again.
            if self.status_hit.is_some() {
                self.ask_hover = None;
            }
            return;
        }
        let resting = self.ask_resting();
        let (since, opened) = self.ask_hover.get_or_insert((now, false));
        if !resting {
            *since = now; // the wait starts over once it's possible
            return;
        }
        if !*opened && now.duration_since(*since) >= ASK_HOVER_OPEN {
            *opened = true;
            self.ask_panel = Some((now, false));
            self.last_key = None;
            let cb = self.cb.clone();
            let pill_up = self.notice_above();
            std::thread::spawn(move || (cb.on_status)(Status::Ask, pill_up));
        }
    }

    /// A panel is opening, open or closing. Each sign of it changes at its own moment, so all
    /// must be clear: her window over her head can come before "open" and go after "closed".
    pub(super) fn panel_out(&mut self, now: Instant) -> bool {
        let out = self.inputs.chat_open || self.carried_above.is_some()
            || self.shared.bubble_hwnd.load(Ordering::SeqCst) != 0
            || self.shared.chat_tucking.load(Ordering::SeqCst) || crate::bubble::panel_out();
        // (a panel that's out, or on its way, has a side of her: there's nothing more to wait for)
        let coming = out && !self.shared.chat_tucking.load(Ordering::SeqCst);
        if coming || self.status_clicked.is_some_and(|t| now.saturating_duration_since(t) > STATUS_CLICK_WAIT) {
            self.status_clicked = None;
        }
        out || self.status_clicked.is_some()
    }

    /// The side of her the panel has, from the moment it's asked for until it begins to close:
    /// what's over her head is on her other side meanwhile, without a gap. (A
    /// closing panel is always reported before its window goes, so one that's on screen but
    /// not yet counted as open is on its way in.)
    pub(super) fn panel_side(&mut self, now: Instant) -> Option<bool> {
        let out = self.inputs.chat_open || self.shared.bubble_hwnd.load(Ordering::SeqCst) != 0 || crate::bubble::panel_out();
        if !out || self.status_clicked.is_some() || self.shared.chat_tucking.load(Ordering::SeqCst) || crate::bubble::sprite_in_transit() {
            self.panel_since = None;
            return None;
        }
        // A chat is opening: wait to hear which, so its own reply doesn't show beside it first.
        // (with replies from more chats than that one, something stays whichever it is)
        let (showing, to_chat) = crate::bubble::showing_a_chat();
        let several = self.shared.replies.lock().is_ok_and(|replies| replies.unread_count() > 1);
        let since = match self.panel_since {
            Some((was, since)) if was == showing => since,
            _ => { self.panel_since = Some((showing, now)); now }
        };
        if to_chat && !several && now.saturating_duration_since(since) < CHAT_KNOWN_WAIT
            && !self.inputs.chat_on_screen {
            return None;
        }
        self.side_to_be()
    }

    fn side_to_be(&self) -> Option<bool> {
        if self.carried_above.is_some() { return self.carried_above; }
        if self.inputs.chat_open { return None; } // (a site's page just went)
        // not on her yet: the side it's about to be put on
        let a = self.area;
        Some(crate::util::chat_side(self.cat_box, (a.x as i32, a.y as i32, a.w as i32, a.h as i32), crate::util::system_scale(), None))
    }

    /// The side of a panel whose chat isn't known yet, as long as what's over her head is already
    /// where it will be with that panel out: then it stays, rather than going in to come back out.
    /// (One chat after another in an open panel, above all.)
    pub(super) fn side_it_keeps(&self, its_place: impl Fn(bool) -> DotsSide) -> Option<bool> {
        let tucking = self.shared.chat_tucking.load(Ordering::SeqCst) || crate::bubble::sprite_in_transit();
        let out = self.status_clicked.is_some() || self.inputs.chat_open
            || self.shared.bubble_hwnd.load(Ordering::SeqCst) != 0 || crate::bubble::panel_out();
        if !out || tucking { return None; }
        self.side_to_be().filter(|&side| self.presence.is((its_place(side), None)))
    }

    /// A widget's notice with words waits for the panel too, and then has the time it had left.
    pub(super) fn hold_words(&mut self, now: Instant) {
        let panel_out = self.panel_out(now);
        let Some(b) = self.bubble.as_mut().filter(|b| panel_out && b.widget_notice() && !b.text.is_empty()) else {
            self.words_held = None;
            return;
        };
        let waited = now.saturating_duration_since(self.words_held.replace(now).unwrap_or(now));
        b.since += waited;
        b.until += waited;
    }

    /// The pointer rests on "Review request" and nothing else is going on with her.
    pub(super) fn ask_resting(&self) -> bool {
        self.inputs.waiting_elsewhere && self.status_target == Some(Status::Ask)
            && self.status_hover.is_some() && self.leaving.is_none()
            && !self.dragging && self.pressed.is_none() && self.status_pressed.is_none()
            && self.ask_panel.is_none() && !self.shared.approving.load(Ordering::SeqCst)
    }

    pub(super) fn ask_hover_wait(&self, now: Instant) -> Option<Duration> {
        let (since, opened) = self.ask_hover?;
        (!opened && self.ask_resting())
            .then(|| (since + ASK_HOVER_OPEN).saturating_duration_since(now).max(Duration::from_millis(1)))
    }

    /// 0..1: how far the resting pointer has lifted "Review request" toward you.
    pub(super) fn ask_lift(&self, now: Instant) -> f64 {
        match self.ask_hover {
            Some((since, false)) if self.ask_resting() => {
                if self.reduced_motion { 1.0 } else { smoothstep(now.duration_since(since).as_secs_f64() / ASK_HOVER_LIFT) }
            }
            _ => 0.0,
        }
    }
}
