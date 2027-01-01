//! The row of her menu: where it goes, what's in it, opening and closing it.
use super::*;

/// One bubble of the row, where it is in this frame.
pub(super) struct Btn {
    pub(super) cx: f64,
    pub(super) cy: f64,
    pub(super) r: f64,
    pub(super) scale: f64,
    pub(super) opacity: f64,
    pub(super) hov: f64,
}

impl State {
    /// Which side of her the menu's row goes on: the other side of her from her open chat
    /// (or a site's page), never over it, or either side of her when there's no room
    /// there; otherwise under her, or over her when there's no room under her.
    pub(super) fn menu_side(&self, shown: usize, notice: Option<(DotsSide, f64)>) -> MenuSide {
        let (cx, _, cw, _) = self.cat_box;
        let (ui, a) = (self.ui(), self.area);
        let d = MENU_D * ui;
        let (room_above, room_below) = self.menu_room();
        let span = Self::menu_span(cx as f64, cw as f64, notice);
        let (panel, notice) = self.menu_claims(notice);
        let (above, beside_her) = match (panel, notice) {
            // The panel and dots have already claimed the two vertical positions.
            (Some(_), Some(DotsSide::Above | DotsSide::Below)) => (false, true),
            (Some(true), _) | (None, Some(DotsSide::Above)) => (false, !room_below),
            (Some(false), _) | (None, Some(DotsSide::Below)) => (true, !room_above),
            (None, _) => (!room_below, false),
        };
        let beside = beside_her.then(|| menu_left_count(shown, span, (a.x, a.w), d, 10.0 * ui));
        MenuSide { above, beside }
    }

    /// Whether a row fits over her, and under her.
    pub(super) fn menu_room(&self) -> (bool, bool) {
        let (_, cy, _, ch) = self.cat_box;
        let (ui, a) = (self.ui(), self.area);
        let row = MENU_D * ui + 20.0 * ui;
        (cy as f64 - 8.0 * ui - row >= a.y, (cy + ch) as f64 + 10.0 * ui + row <= a.y + a.h)
    }

    /// What has a side of her already: the window she carries (is it over her?), and an
    /// approval, pill or working dots.
    pub(super) fn menu_claims(&self, notice: Option<(DotsSide, f64)>) -> (Option<bool>, Option<DotsSide>) {
        let approval = match self.shared.approval_side.load(Ordering::SeqCst) {
            1 => Some(DotsSide::Above),
            -1 => Some(DotsSide::Below),
            _ => None,
        };
        // (`was_beside`: a panel that was asked for but isn't on her yet)
        (self.carried_above.filter(|_| self.inputs.chat_open && !self.panel_going).or(self.was_beside), approval.or(notice.map(|n| n.0)))
    }

    /// What the row keeps clear of over her head: what's there, or what may be about to come
    /// back, as after a panel (so the row doesn't go there first).
    pub(super) fn row_claim(&self) -> Option<(DotsSide, f64)> {
        let returning = self.status_target.is_none() && match self.brain.status(&self.inputs) {
            Some(Status::Message(_)) => self.shared.message.lock().is_ok_and(|m| m.as_ref().is_some_and(|m| m.stay)),
            Some(Status::Ask) => self.inputs.waiting_elsewhere,
            status => status.is_some(),
        };
        if !returning { return self.notice_claim(); }
        let (x, y, w, h) = self.cat_box;
        let cat = (x as f64, y as f64, w as f64, h as f64);
        let mut sh = working_dots_shape(cat, cat.0 + cat.2 / 2.0, self.area, self.ui());
        if let Some(above) = self.menu_claims(None).0 { sh = beside_panel(sh, cat, self.area, above); }
        Some(pill_claim((sh.x, sh.y, sh.w, sh.h), cat, self.ui()))
    }

    /// Whether an open row can stay where it is: it fits, and nothing else has that side.
    pub(super) fn menu_side_clear(&self, side: MenuSide, shown: usize, notice: Option<(DotsSide, f64)>) -> bool {
        if let Some(left) = side.beside {
            let (cx, _, cw, _) = self.cat_box;
            let (ui, a) = (self.ui(), self.area);
            return left == menu_left_count(shown, Self::menu_span(cx as f64, cw as f64, notice), (a.x, a.w), MENU_D * ui, 10.0 * ui);
        }
        let (room_above, room_below) = self.menu_room();
        let (panel, notice) = self.menu_claims(notice);
        let noticed = match notice {
            Some(DotsSide::Above) => side.above,
            Some(DotsSide::Below) => !side.above,
            _ => false,
        };
        panel != Some(side.above) && !noticed && if side.above { room_above } else { room_below }
    }

    /// Her and a pill beside her: the row's bubbles go either side of both.
    pub(super) fn menu_span(x: f64, w: f64, notice: Option<(DotsSide, f64)>) -> (f64, f64) {
        match notice {
            Some((DotsSide::Left, pad)) => (x - pad, w + pad),
            Some((DotsSide::Right, pad)) => (x, w + pad),
            _ => (x, w),
        }
    }

    pub(super) fn open_menu(&mut self, now: Instant) {
        if self.menu.as_ref().map(|m| m.closing.is_none()).unwrap_or(false) {
            return;
        }
        let cb = self.cb.clone();
        std::thread::spawn(move || (cb.on_menu)(MenuAction::Warm));
        let extra = self.shared.shortcuts.lock().map(|s| s.clone()).unwrap_or_default();
        // your apps and sites show their own icons, drawn in her line style
        for e in &extra {
            for path in [&e.picture, &e.exe].into_iter().flatten() {
                if !self.app_icons.iter().any(|(p, _)| p == path) {
                    self.app_icons.push((path.clone(), glyph_of(e)));
                }
            }
        }
        let saved = self.shared.menu_order.lock().map(|o| o.clone()).unwrap_or_default();
        let order = launcher_order(&saved, extra.len());
        let n = order.len();
        let mut slot = vec![0.0; n];
        for (place, &item) in order.iter().enumerate() {
            slot[item] = place as f64;
        }
        let side = self.menu_side(order.len(), self.row_claim());
        self.menu = Some(Menu {
            since: now,
            closing: None,
            hover: None,
            pressed: None,
            last_active: now,
            side,
            turning: None,
            hov: vec![0.0; n],
            extra,
            hov_at: now,
            settled: false,
            order,
            slot,
            places: vec![],
            drag: None,
            by_hover: false,
            away_since: None,
        });
        if self.words_held.is_none() { self.bubble = None; } // she stops mid-sentence to listen
        self.last_key = None;
    }

    pub(super) fn close_menu(&mut self, now: Instant) {
        if let Some(m) = self.menu.as_mut() {
            if m.closing.is_none() {
                m.closing = Some(now);
                self.last_key = None;
            }
        }
    }

    pub(super) fn menu_open(&self) -> bool {
        self.menu.as_ref().map(|m| m.closing.is_none()).unwrap_or(false)
    }

    /// The pointer is around the menu, so its bubbles follow it every frame.
    pub(super) fn pointer_near_menu(&self) -> bool {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        self.menu_hits.iter().any(|(cx, cy, r)| (pt.x as f64 - cx).hypot(pt.y as f64 - cy) < r * 3.0)
    }

    /// The pointer is on the row, so it stays where it is (see `holds_row`).
    pub(super) fn pointer_holds_row(&self) -> bool {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        let (x, y, w, h) = self.cat_box;
        let over_her = pt.x >= x && pt.x < x + w && pt.y >= y && pt.y < y + h;
        holds_row(self.pointer_near_menu(), self.menu_hit(pt.x, pt.y).is_some(), over_her)
    }

    pub(super) fn menu_hit(&self, x: i32, y: i32) -> Option<usize> {
        if !self.menu_open() {
            return None;
        }
        // Never reinterpret a stale index after a widget was archived, added or removed.
        let count = self.shared.shortcuts.lock().ok()?.len();
        if !self.menu.as_ref().is_some_and(|m| m.extra.len() == count) {
            return None;
        }
        self.menu_hits.iter().position(|(cx, cy, r)| has_geometry(*cx, *cy, *r) && (x as f64 - cx).hypot(y as f64 - cy) <= r + 2.0)
    }

    /// Where each bubble of the row is now: in a row under her (or over her near the bottom, or
    /// either side of her), popping out, tucking in, turning round her or under your pointer.
    pub(super) fn lay_out_row(&mut self, now: Instant, (cx, cy, cw, ch): (i32, i32, i32, i32), dpi: f64) -> Vec<Btn> {
        let mut btns: Vec<Btn> = Vec::new();
        // ease each bubble's hover toward how close the pointer is to it
        let hits = self.menu_hits.clone();
        if let Some(m) = self.menu.as_mut() {
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            let dt = (now - m.hov_at).as_secs_f64().min(0.05);
            m.hov_at = now;
            let k = 1.0 - (-dt * 22.0).exp();
            let mut settled = true;
            for i in 0..m.hov.len() {
                let target = match (hits.get(i), m.closing) {
                    (Some(&(cx_, cy_, r)), None) if has_geometry(cx_, cy_, r) => {
                        let d = ((pt.x as f64 - cx_).hypot(pt.y as f64 - cy_) - r * 0.55).max(0.0);
                        (-(d / (r * 1.2)).powi(2)).exp()
                    }
                    _ => 0.0,
                };
                let dragged = m.drag.as_ref().map(|d| d.active && d.item == i).unwrap_or(false);
                let target = if self.reduced_motion || dragged || m.drag.as_ref().map(|d| d.active).unwrap_or(false) { 0.0 } else { target };
                m.hov[i] += (target - m.hov[i]) * k;
                if (target - m.hov[i]).abs() > 0.004 {
                    settled = false;
                }
                // slide toward its place in the row (the others make room for a held one)
                let Some(place) = m.order.iter().position(|&x| x == i).map(|p| p as f64) else { continue; };
                let ks = if self.reduced_motion { 1.0 } else { 1.0 - (-dt * 18.0).exp() };
                m.slot[i] += (place - m.slot[i]) * ks;
                if (place - m.slot[i]).abs() > 0.002 {
                    settled = false;
                } else {
                    m.slot[i] = place;
                }
            }
            if m.drag.as_ref().map(|d| d.active).unwrap_or(false) {
                settled = false;
            }
            m.settled = settled;
        }
        let reduced = self.reduced_motion;
        let span = Self::menu_span(cx as f64, cw as f64, self.notice_claim());
        if let Some(m) = self.menu.as_mut() {
            let d = MENU_D * dpi;
            let gap = 10.0 * dpi;
            let a = self.area;
            let n = m.hov.len();
            // the row is as long as the bubbles that are shown
            let shown = m.order.len().max(1);
            let half = (shown as f64 - 1.0) / 2.0 * (d + gap) + d / 2.0;
            let mid = (cx as f64 + cw as f64 / 2.0).clamp(a.x + half + 8.0 * dpi, (a.x + a.w - half - 8.0 * dpi).max(a.x));
            let c = (shown as f64 - 1.0) / 2.0;
            m.places = (0..shown)
                .map(|p| match m.side.beside {
                    Some(left) => beside_x(p as f64, left, span, d, gap),
                    None => mid + (p as f64 - c) * (d + gap),
                })
                .collect();
            // where place `s` is with the row on `side`: under or over her in a gentle arc
            // (the middle bubbles a little further out), or either side of her, level
            let home_on = |side: MenuSide, s: f64| {
                let u_ = if c > 0.0 { (s - c) / c } else { 0.0 };
                let out = 7.0 * dpi * (1.0 - u_ * u_).max(0.0);
                let row_y = if side.above { cy as f64 - 8.0 * dpi - d / 2.0 } else { (cy + ch) as f64 + 8.0 * dpi + d / 2.0 };
                match side.beside {
                    Some(left) => (beside_x(s, left, span, d, gap), cy as f64 + ch as f64 * 0.55),
                    None => (mid + (s - c) * (d + gap), row_y + if side.above { -out } else { out }),
                }
            };
            let origin = (cx as f64 + cw as f64 / 2.0, cy as f64 + ch as f64 / 2.0);
            if m.turning.is_some_and(|(_, t)| reduced || (now - t).as_secs_f64() > TURN_LEN + TURN_STAGGER * shown as f64) {
                m.turning = None;
            }
            for i in 0..n {
                // its place in the row (sliding, if the row is being rearranged)
                let s = m.slot[i];
                let Some(place) = m.order.iter().position(|&x| x == i) else {
                    // not in her order (the set changed while the menu was out): nowhere, so it
                    // can't be seen, clicked or widen the window (see `has_geometry`)
                    btns.push(Btn { cx: -1e9, cy: -1e9, r: 0.0, scale: 0.0, opacity: 0.0, hov: 0.0 });
                    continue;
                };
                let mut home = home_on(m.side, s);
                // turning to her other side: round her, one after another
                if let Some((from, since)) = m.turning {
                    let t = ((now - since).as_secs_f64() - place as f64 * TURN_STAGGER) / TURN_LEN;
                    home = orbit(home_on(from, s), home, origin, smoothstep(t.clamp(0.0, 1.0)));
                }
                // pop out of her one after another (left to right), tuck back in reverse
                let (mut p, mut op) = if reduced {
                    (1.0, 1.0)
                } else {
                    let t = (now - m.since).as_secs_f64() - place as f64 * 0.03;
                    (settle(t, 0.3), smoothstep(t / 0.1))
                };
                if let Some(c) = m.closing {
                    let e = smoothstep(row_tuck((now - c).as_secs_f64(), place, shown));
                    p *= 1.0 - 0.35 * e;
                    op *= 1.0 - e;
                }
                let mut scale = 0.4 + 0.6 * p;
                // swell toward the pointer, Dock-style, eased (see `hov` above)
                let h = m.hov[i];
                scale *= 1.0 + 0.12 * h;
                let held = m.drag.as_ref().filter(|g| g.active && g.item == i);
                if m.pressed == Some(i) && held.is_none() {
                    scale *= 0.92;
                }
                let k_in = 0.25 + 0.75 * p; // slides out from her centre
                let mut c = (origin.0 + (home.0 - origin.0) * k_in, origin.1 + (home.1 - origin.1) * k_in - 3.0 * dpi * h);
                let mut lift = h;
                if let Some(g) = held {
                    // held: it follows the pointer, a little larger and lifted
                    c = (g.at.0 + g.grab.0, g.at.1 + g.grab.1);
                    scale *= 1.12;
                    lift = 1.0;
                }
                btns.push(Btn { cx: c.0, cy: c.1, r: d / 2.0, scale, opacity: op.clamp(0.0, 1.0), hov: lift });
            }
        }
        btns
    }

    /// Glass circles with an icon, a badge on Chat when there's news, and on a list how many are
    /// left. (`left`, `top`: the picture's own corner.)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_row(&self, cv: &mut Canvas, glass: &mut GlassCache, btns: &[Btn], (left, top): (i32, i32), dpi: f64,
        to_do: &[u32], widget_replies: Option<&std::collections::HashSet<String>>) {
        if btns.is_empty() { return; }
        let (dx, dy) = (left as f64, top as f64);
        let theme = BubbleTheme::new(self.dark);
        // a held bubble is drawn over the others
        let held = self.menu.as_ref().and_then(|m| m.drag.as_ref().filter(|g| g.active).map(|g| g.item));
        for i in (0..btns.len()).filter(|&i| Some(i) != held).chain(held) {
            let b = &btns[i];
            if b.opacity <= 0.01 {
                continue;
            }
            let r = b.r;
            let mut sh = BubbleShape {
                lift: 0.0,
                x: b.cx - dx - r,
                y: b.cy - dy - r,
                w: 2.0 * r,
                h: 2.0 * r,
                r,
                tip: (b.cx - dx, b.cy - dy),
                tail_w: 0.0,
                scale: b.scale,
                opacity: b.opacity,
                dpi,
            };
            sh.lift = b.hov;
            let is_add = self.menu.as_ref().is_some_and(|m| i == 2 + m.extra.len());
            if is_add {
                paint_new_widget_button(cv, &sh, &theme);
            } else {
                glass.paint(&sh, cv, &theme);
            }
            let extra = self.menu.as_ref().and_then(|m| m.extra.get(i.wrapping_sub(2))).cloned();
            let icon = match i {
                0 => Icon::Chat,
                1 => Icon::Settings,
                _ if is_add => Icon::Add,
                _ => extra.as_ref().map(|e| e.icon).unwrap_or(Icon::Open),
            };
            let own = |p: &std::path::PathBuf| self.app_icons.iter().find(|(x, _)| x == p).and_then(|(_, i)| i.as_ref());
            let image = extra.as_ref().and_then(|e| e.picture.as_ref().and_then(own).or_else(|| e.exe.as_ref().and_then(own)));
            let color = theme.ink;
            match image {
                Some(im) => paint_image(cv, im, b.cx - dx, b.cy - dy, 18.0 * dpi * b.scale, b.opacity),
                None => paint_icon(cv, icon, b.cx - dx, b.cy - dy, 0.74 * dpi * b.scale, color, b.opacity),
            }
            let widget_reply = extra.as_ref().and_then(|e| e.widget.as_ref())
                .and_then(|s| s.workspace.as_ref())
                .is_some_and(|id| widget_replies.as_ref().is_some_and(|scopes| scopes.contains(id)));
            if (i == 0 && self.inputs.main_attention) || widget_reply {
                // Replies go on the right; the left is for widget-specific notices.
                let (bx, by) = sh.map(sh.x + 1.72 * r, sh.y + 0.28 * r);
                paint_dot(cv, bx, by, 2.8 * dpi * b.scale, theme.ink, b.opacity);
            }
            if let Some(n) = i.checked_sub(2).and_then(|k| to_do.get(k)).copied().filter(|&n| n > 0) {
                let h = 11.0 * dpi * b.scale;
                let label = if n > 9 { "9+".to_string() } else { n.to_string() };
                if let Some(m) = crate::text::render(&label, h * 0.74, 100.0 * dpi) {
                    let (bx, by) = sh.map(sh.x + 0.28 * r, sh.y + 0.28 * r);
                    paint_badge(cv, bx, by, &m, h, &theme, b.opacity);
                }
            }
        }
    }
}
