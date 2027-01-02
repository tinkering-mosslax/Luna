//! One picture of her and everything around her, drawn only when it changed.
use super::*;

pub(super) const ZZZ: [u8; 4] = [176, 190, 226, 255];
pub(super) const PINK: [u8; 4] = [240, 120, 150, 255];
pub(super) const DUST: [u8; 4] = [190, 190, 198, 255];

impl State {
    pub(super) fn frame(&mut self, id: AnimId, index: usize) -> Option<&(Vec<[u8; 4]>, usize, usize)> {
        let f = self.frames.entry(id).or_insert_with(|| anim(id).frames.iter().filter_map(|f| decode_rgba(f)).collect());
        f.get(index.min(f.len().saturating_sub(1)))
    }

    /// Her words as a coverage mask (the last few are cached). Short text is centred on
    /// one line; longer text wraps, left-aligned.
    pub(super) fn glyphs(&mut self, text: &str, size: f64, weight: i32) -> Option<(Vec<u8>, i32, i32)> {
        // Luna draws her own words (same result on every PC, and tested); Windows only
        // steps in for characters her typeface doesn't have
        let own = crate::text::covers(text);
        let key_px = (size * self.ui() * 100.0).round() as i32 * 1000 + if own { 1 } else { weight };
        if let Some((_, _, m, w, h)) = self.glyph_cache.iter().find(|(t, k, ..)| t == text && *k == key_px) {
            return Some((m.clone(), *w, *h));
        }
        let out = if own {
            crate::text::render(text, size * self.ui(), 230.0 * self.ui()).map(|m| (m.cov, m.w, m.h))
        } else {
            self.gdi_glyphs(text, size, weight)
        };
        if let Some((m, w, h)) = &out {
            if self.glyph_cache.len() >= 10 {
                self.glyph_cache.remove(0);
            }
            self.glyph_cache.push((text.to_string(), key_px, m.clone(), *w, *h));
        }
        out
    }

    /// The same with Windows' text, in the first of these faces that's installed.
    pub(super) fn gdi_glyphs(&self, text: &str, size: f64, weight: i32) -> Option<(Vec<u8>, i32, i32)> {
        let faces = ["Luna Manrope", "Segoe UI Variable Text", "Segoe UI"];
        let dpi = self.ui();
        let wtext: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut lf: LOGFONTW = std::mem::zeroed();
            // drawn at 3x and scaled down: smooth, even letter shapes at any size
            const SS: i32 = 3;
            lf.lfHeight = -((size * dpi * SS as f64).round() as i32);
            lf.lfWeight = weight;
            lf.lfQuality = 4; // ANTIALIASED_QUALITY: grayscale edges suit a transparent window
            // Windows quietly substitutes missing fonts, so check what we actually got.
            let mut font = std::ptr::null_mut();
            let mut old_font = std::ptr::null_mut();
            for (n, f) in faces.iter().enumerate() {
                let face = wide(f);
                // Luna's own fonts carry their weight in their name
                lf.lfWeight = if f.starts_with("Luna ") { 400 } else { weight };
                lf.lfFaceName = [0; 32];
                let len = face.len().min(31);
                lf.lfFaceName[..len].copy_from_slice(&face[..len]);
                let candidate = CreateFontIndirectW(&lf);
                if candidate.is_null() {
                    continue;
                }
                let prev = SelectObject(dc, candidate as HGDIOBJ);
                let mut got = [0u16; 32];
                let n_got = GetTextFaceW(dc, 32, got.as_mut_ptr()).max(0) as usize;
                let got = String::from_utf16_lossy(&got[..n_got.min(32)]).trim_end_matches('\0').to_lowercase();
                if got == f.to_lowercase() || n == faces.len() - 1 {
                    font = candidate;
                    old_font = prev;
                    break;
                }
                SelectObject(dc, prev);
                DeleteObject(candidate as HGDIOBJ);
            }
            if font.is_null() {
                DeleteDC(dc);
                return None;
            }
            let max_w = (230.0 * dpi) as i32 * SS;
            let mut one = RECT { left: 0, top: 0, right: 10_000, bottom: 0 };
            DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut one, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            let wraps = one.right - one.left > max_w;
            let flags = if wraps { DT_WORDBREAK | DT_NOPREFIX | DT_LEFT } else { DT_SINGLELINE | DT_NOPREFIX | DT_CENTER };
            let mut r = RECT { left: 0, top: 0, right: if wraps { max_w } else { one.right }, bottom: 0 };
            DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r, DT_CALCRECT | flags);
            let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
            let (bmp, bits) = dib32(dc, tw, th);
            let mut out = None;
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bmp as HGDIOBJ);
                std::slice::from_raw_parts_mut(bits as *mut u32, (tw * th) as usize).fill(0);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, 0x00FF_FFFF);
                let mut r2 = RECT { left: 0, top: 0, right: tw, bottom: th };
                DrawTextW(dc, wtext.as_ptr(), wtext.len() as i32, &mut r2, flags);
                let px = std::slice::from_raw_parts(bits as *const u32, (tw * th) as usize);
                let full: Vec<u8> = px.iter().map(|p| ((p >> 16) & 0xff).max((p >> 8) & 0xff).max(p & 0xff) as u8).collect();
                // Windows' line box has empty room above the letters (for accents), which
                // made words sit high in their bubbles. Keep just cap-top to descender, from
                // the font's own metrics: every line the same height, optically centred.
                let mut tm: TEXTMETRICW = std::mem::zeroed();
                GetTextMetricsW(dc, &mut tm);
                let line_h = tm.tmHeight.max(1);
                let em = (tm.tmHeight - tm.tmInternalLeading).max(1) as f64;
                let top = ((tm.tmAscent as f64 - 0.80 * em).floor() as i32).clamp(0, line_h - 1);
                let bot = ((tm.tmAscent as f64 + 0.27 * em).ceil() as i32).clamp(top + 1, line_h);
                let lines = ((th as f64 / line_h as f64).round() as i32).max(1);
                let y1 = ((lines - 1) * line_h + bot).min(th);
                let th = (y1 - top).max(1);
                let big: Vec<u8> = full[(top * tw) as usize..(y1 * tw) as usize].to_vec();
                // box-filter down to the real size
                let (ow, oh) = ((tw + SS - 1) / SS, (th + SS - 1) / SS);
                let mut cov = vec![0u8; (ow * oh) as usize];
                for y in 0..oh {
                    for x in 0..ow {
                        let mut sum = 0u32;
                        for sy in 0..SS {
                            for sx in 0..SS {
                                let (bx, by) = (x * SS + sx, y * SS + sy);
                                if bx < tw && by < th {
                                    sum += big[(by * tw + bx) as usize] as u32;
                                }
                            }
                        }
                        cov[(y * ow + x) as usize] = (sum / (SS * SS) as u32) as u8;
                    }
                }
                out = Some((cov, ow, oh));
                SelectObject(dc, old);
                DeleteObject(bmp as HGDIOBJ);
            }
            SelectObject(dc, old_font);
            DeleteObject(font as HGDIOBJ);
            DeleteDC(dc);
            out
        }
    }

    pub(super) fn ensure_surface(&mut self, w: i32, h: i32) -> bool {
        if let Some(s) = &self.surface {
            if s.w == w && s.h == h {
                return true;
            }
        }
        self.free_surface();
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let (bmp, bits) = dib32(dc, w, h);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return false;
            }
            let old = SelectObject(dc, bmp as HGDIOBJ);
            self.surface = Some(Surface32 { dc, bmp, old, bits: bits as *mut u32, w, h });
        }
        true
    }

    pub(super) fn free_surface(&mut self) {
        if let Some(s) = self.surface.take() {
            unsafe {
                SelectObject(s.dc, s.old);
                DeleteObject(s.bmp as HGDIOBJ);
                DeleteDC(s.dc);
            }
        }
    }

    /// Lay out Luna, effects and bubble; draw only when something changed.
    pub(super) fn draw(&mut self, now: Instant) {
        let display_move = self.display_move;
        let review_silent = self.silence_for_review();
        let w = self.world();
        let mut view = self.brain.view(now, &self.inputs, &w);
        if let Some(DisplayMove::Hopping(hop)) = display_move {
            if hop.airborne() {
                // Same silhouette as the ordinary desktop jump, not cycling feet.
                view.anim = AnimId::Walk;
                view.index = 0;
            }
            view.laptop = None;
            view.dx = 0;
            view.dy = 0;
            view.hearts.clear();
            view.dust.clear();
            view.zzz.clear();
        }
        if self.reduced_motion && view.laptop.is_some() {
            let working = Brain::working(&self.inputs);
            view.anim = if working { AnimId::Reach } else { AnimId::Sit };
            view.index = 0;
            view.laptop = working.then_some(2);
        }
        let k = self.k;
        let (cw, ch) = (SPRITE_W as i32 * k, SPRITE_H as i32 * k);
        // where she stands; her hops, squishes and wiggles are drawn on top of this, so
        // the things attached to her (words, chat) stay still while she moves
        let base_x = self.brain.pos.0.round() as i32;
        let cx = base_x + view.dx;
        let base_y = self.brain.pos.1.round() as i32;
        let cy = base_y + view.dy;
        let panel = self.carry(base_x, base_y, cw, ch);
        // The widget's strip takes the place of this very sprite, not a second Luna.
        let clip_frame = if self.reduced_motion || self.leaving.is_some() || display_move.is_some() || self.words_held.is_some() { None } else {
            self.bubble.as_ref().and_then(|b| {
                let clip = b.clip.as_ref()?;
                let frame = clip.frame(now.saturating_duration_since(b.since))?;
                let spot = clip.place((base_x, base_y), k, view.left, self.area, panel);
                Some((frame, spot, clip.width, clip.height, clip.body(spot)))
            })
        };

        // What appears above her head: something she says, a hover hint, or her status.
        let dpi = self.ui();
        // Use the last painted frame, not just pointer state or a second timer:
        // leaving hover starts the collapse but doesn't release the notice yet.
        let reply_preview_engaged = self.status_hover.is_some()
            || (matches!(self.status_target, Some(Status::Finished(_)))
                && self.status_visual.as_ref().is_some_and(StatusVisual::reply_preview_in_flight));
        // What's over her head (dots, a reply, a request, a message: all the same) is on her
        // other side from the moment the panel is asked for until it begins to close, and
        // back over her once it's gone. Words wait for it to be gone. (It's put there, never drawn sliding from one side to the other.)
        let panel_out = self.panel_out(now);
        let known_side = self.panel_side(now);
        self.tuck_since = self.shared.chat_tucking.load(Ordering::SeqCst).then(|| self.tuck_since.unwrap_or(now));
        self.panel_going = self.tuck_since.is_some_and(|t| now.saturating_duration_since(t) >= TURN_BACK_AFTER);
        let cat = (base_x as f64, base_y as f64, cw as f64, ch as f64);
        // Anchor to her resting position, not the animated head.
        let head_x = (base_x + cw / 2) as f64;
        let area = self.area;
        // its side of her, with the panel over her (true), under her, or none
        let spot = |panel: Option<bool>| {
            let sh = working_dots_shape(cat, head_x, area, dpi);
            let sh = panel.map_or(sh, |above| beside_panel(sh, cat, area, above));
            pill_claim((sh.x, sh.y, sh.w, sh.h), cat, dpi)
        };
        let panel_side = known_side.or_else(|| self.side_it_keeps(|above| spot(Some(above)).0));
        let place = |sh: BubbleShape| panel_side.map_or(sh, |above| beside_panel(sh, cat, area, above));
        self.was_beside = panel_side;
        if panel_side.is_some() { self.last_panel = panel_side; }
        // A closing panel leaves it alone if its place is the same with and without the panel.
        let stays = self.shared.chat_tucking.load(Ordering::SeqCst) && self.status_clicked.is_none()
            && self.presence.is((spot(None).0, None)) && self.last_panel.is_some_and(|p| spot(Some(p)).0 == spot(None).0);
        let no_place = panel_out && panel_side.is_none() && !stays;
        let (reply, unread, grouped) = self.shared.replies.lock().map(|mut replies| {
            let count = replies.unread_count();
            let reply = if self.leaving.is_none() {
                replies.advance(now, review_silent || display_move.is_some() || no_place, reply_preview_engaged, self.status_pressed.is_some()).cloned()
            } else { None };
            (reply, count, replies.grouped())
        }).unwrap_or_default();
        let reply = reply.as_ref();
        let show_status = self.leaving.is_none() && !self.brain.is_held() && display_move.is_none();
        // While the panel "Review request" opened is out, the pill has gone into it.
        let ask_tucked = self.ask_panel.is_some() || self.shared.approving.load(Ordering::SeqCst);
        let priority = show_status && self.inputs.waiting_elsewhere && !ask_tucked;
        // (one that doesn't stay makes way while the pointer is on her or her menu is out)
        let message = self.shared.message.lock().ok().and_then(|m| m.clone())
            .filter(|m| m.stay || !(self.brain.hovering || self.menu.is_some()));
        let status = if no_place || ask_tucked { None } else if priority { Some(Status::Ask) } else {
            reply.map(|r| Status::Finished(r.chat))
                .or_else(|| (grouped && show_status && unread > 0).then_some(Status::Alert))
                .or_else(|| view.status.and_then(|(st, _)| match st {
                    // (its number and words from the same look at it)
                    Status::Message(_) => message.as_ref().map(|m| Status::Message(m.serial)),
                    _ => Some(st),
                }).filter(|st| match st {
                    Status::Ask => false,
                    // The notice queue and cat inputs update separately. Never paint a
                    // lingering Reply without a target in the current queue snapshot.
                    Status::Alert => unread > 0,
                    _ => true,
                }))
        };
        // Use the same visible status for every painting branch, including the
        // animation before the score appears. Agent work itself is untouched.
        let (status, widget_notice_active) = status_during_widget_notice(status, self.bubble.as_ref().is_some_and(Bubble::widget_notice));
        let notification = matches!(status, Some(Status::Ask | Status::Finished(_) | Status::Alert));
        let has_message = matches!(status, Some(Status::Message(_)));
        // These keep their place beside her while her menu is out (it goes round them).
        let pinned = notification || has_message;
        let working_dots = status == Some(Status::Dots);
        let reply_label = if unread > 1 { format!("{unread} replies") } else { "Reply".into() };
        // Like a reply, the notice under the pointer doesn't fade away from it.
        let update_held = self.status_target == Some(Status::Update)
            && (self.status_hover.is_some() || self.status_pressed == Some(Status::Update));
        let update_age = self.update_notice.advance(now, !review_silent && show_status && !self.hidden
            && !panel_out && !Brain::working(&self.inputs)
            && status.is_none() && !widget_notice_active && self.menu.is_none() && !self.dragging, update_held);
        let spoken = self.bubble.as_ref().filter(|b| !review_silent && !panel_out && !b.text.is_empty() && !working_dots && !notification && now >= b.speech_at(self.reduced_motion) && now < b.until);
        let is_spoken = update_age.is_some() || spoken.is_some();
        let target = if update_age.is_some() { Some(Status::Update) } else { status };
        let on_status = self.status_hover.is_some() && target.is_some();
        let previews = previews_on_hover(target);
        let hover_ok = !widget_notice_active && self.leaving.is_none() && self.brain.hovering && !self.dragging && self.menu.is_none() && !panel_out && self.brain.hover_since.map(|t| now - t > Duration::from_millis(350)).unwrap_or(false);
        let agent = self.shared.agent.lock().map(|a| a.clone()).unwrap_or_default();
        let agent = if agent.is_empty() { "your agent".to_string() } else { agent };
        enum Over {
            // One voice: hover lines look exactly like everything else she says.
            Words { text: String, opacity: f64 },
            Dots,
            Pill { status: Status, text: String },
        }
        let over = if display_move.is_some() { None } else if let Some(age) = update_age {
            let fade = age.saturating_sub(crate::updates::Notice::HOLD).as_secs_f64()
                / crate::updates::Notice::FADE.as_secs_f64();
            let opacity = if self.reduced_motion { 1.0 } else { 1.0 - smoothstep(fade) };
            Some(Over::Words { text: "A new version of me is out. Click for Settings.".into(), opacity })
        } else if working_dots {
            // The shortcut is a real click target, not an ambient hover line.
            self.label = None;
            self.hover_line = None;
            Some(Over::Dots)
        } else if let Some(b) = spoken {
            Some(Over::Words { text: b.text.clone(), opacity: 1.0 })
        // Resting on "Review request" opens its panel; it keeps its own words meanwhile.
        } else if !review_silent && status != Some(Status::Ask)
            && ((hover_ok && !previews) || (on_status && (pinned || self.menu.is_none()))) {
            // A pill's preview belongs to the pill. Leaving it toward Luna herself
            // must close it too, not restart it as an ambient hover line.
            let text = match status {
                Some(Status::Dots | Status::Update) => unreachable!("dots and updates have their own presentation"),
                // what it said, so you know whether to open it now
                Some(Status::Alert) if unread > 1 => format!("{unread} unread chats — choose a reply"),
                Some(Status::Alert) => "Open the unread reply".into(),
                Some(Status::Finished(_)) => reply.map(|r| r.teaser.clone()).unwrap_or_else(|| reply_teaser(&agent, None)),
                Some(Status::Ask) => "Review request".into(),
                Some(Status::Message(_)) => message.as_ref().map(|m| m.detail.clone()).unwrap_or_default(),
                None => {
                    // something of her own, picked once per visit of the pointer
                    if self.hover_line.is_none() {
                        let lines = self.shared.hover_lines.lock().map(|l| l.clone()).unwrap_or_default();
                        let pick = if lines.is_empty() {
                            "Mrrp?".to_string()
                        } else {
                            let n = ((now - self.epoch).as_nanos() as usize / 7919) % lines.len();
                            lines[n].clone()
                        };
                        self.hover_line = Some(pick);
                    }
                    self.hover_line.clone().unwrap_or_default()
                }
            };
            if self.label.as_ref().map(|(t, _)| t != &text).unwrap_or(true) {
                self.label = Some((text.clone(), now));
            }
            Some(Over::Words { text, opacity: 1.0 })
        } else if self.menu.is_some() && !pinned {
            self.label = None;
            self.hover_line = None;
            None
        } else {
            self.label = None;
            self.hover_line = None;
            match status {
                Some(Status::Dots | Status::Update) => unreachable!("dots and updates have their own presentation"),
                Some(Status::Alert) => Some(Over::Pill { status: Status::Alert, text: reply_label.clone() }),
                Some(status @ Status::Finished(_)) => Some(Over::Pill { status, text: "Reply".into() }),
                Some(Status::Ask) => Some(Over::Pill { status: Status::Ask, text: "Review request".into() }),
                Some(status @ Status::Message(_)) => message.as_ref().map(|m| Over::Pill { status, text: m.text.clone() }),
                None => None,
            }
        };
        // Which one it is: the statuses turn into each other in place; each of her lines is its own.
        let voice = if update_age.is_some() { Some(self.epoch) }
            else if let Some(b) = spoken { Some(b.since) }
            else if matches!(over, Some(Over::Words { .. })) && target.is_none() { self.label.as_ref().map(|(_, since)| *since) }
            else { None };
        let wanted = over.as_ref().map(|_| spot(panel_side));
        let claim = wanted.filter(|_| status.is_some());
        if self.claim.map(|c| c.0) != claim.map(|c| c.0) { self.claim = claim; }
        // A panel is on its way in: her row has done its job.
        if panel_side.is_some() && !self.inputs.chat_open && !crate::widget_menu::is_open() { self.close_menu(now); }
        let phase = (now - self.epoch).as_secs_f64();
        let sig = match &over {
            Some(Over::Words { text, opacity }) => {
                format!("{text}|{}", (opacity * 255.0) as i32)
            }
            Some(Over::Dots) => format!("dots|{}|{:?}|{on_status}", (phase * 25.0) as i64, panel_side),
            Some(Over::Pill { status, text }) => format!("{status:?}|{text}"),
            None => String::new(),
        };
        // something needs the row's place: it turns round her to another, but never while the
        // pointer is on it (see `settled_side`), nor halfway through a turn
        if let Some((shown, side)) = self.menu.as_ref().filter(|m| m.closing.is_none() && m.drag.is_none() && m.turning.is_none() && !crate::widget_menu::is_open()).map(|m| (m.order.len(), m.side)) {
            // (what's over her head isn't back yet while the panel goes: its place is kept)
            let claim = if self.panel_going { self.row_claim() } else { self.notice_claim() };
            let want = settled_side(side, self.menu_side(shown, claim), self.pointer_holds_row(), self.menu_side_clear(side, shown, claim), panel_out && !self.panel_going);
            if let Some(m) = self.menu.as_mut().filter(|m| m.side != want) {
                m.turning = Some((m.side, now));
                m.side = want;
            }
        }
        // It and the row are never on the same spot: it waits inside her until the row has tucked
        // in or turned away (or, with the pointer on the row, until that leaves).
        let on_it = |side: MenuSide, (s, _): (DotsSide, f64)| side.beside.is_none() && s == if side.above { DotsSide::Above } else { DotsSide::Below };
        let want = wanted.filter(|w| !self.menu.as_ref().is_some_and(|m| on_it(m.side, *w) || m.turning.is_some_and(|(from, _)| on_it(from, *w))));
        let shown = self.presence.step(want.map(|w| (w.0, voice)), now, self.reduced_motion);
        let to_do = self.shared.left.lock().map(|l| l.clone()).unwrap_or_default();
        let widget_replies = self.menu.is_some()
            .then(|| self.shared.widget_replies.lock().ok().map(|s| s.clone())).flatten();
        let menu_sig = self.menu.as_ref().map(|m| {
            format!(
                "{}|{:?}|{:?}|{:?}|{}|{to_do:?}",
                ((now - m.since).as_secs_f64() * 120.0).min(200.0) as i32,
                m.closing.map(|c| ((now - c).as_secs_f64() * 120.0) as i32),
                m.hover.map(|(i, t)| (i, ((now - t).as_secs_f64() * 120.0).min(80.0) as i32)),
                (m.pressed, m.hov.iter().chain(&m.slot).map(|h| (h * 200.0) as i32).collect::<Vec<_>>(), m.drag.as_ref().map(|g| (g.at.0 as i32, g.at.1 as i32)), m.side, m.turning.map(|(_, t)| ((now - t).as_secs_f64() * 480.0) as i32)),
                self.inputs.unread as u8 + 2 * self.inputs.waiting as u8
            )
        });
        // a status pill fading in changes every frame for a moment
        let ask_lift = if on_status && status == Some(Status::Ask) { self.ask_lift(now) } else { 0.0 };
        // (a pill waiting for the pointer to leave the row shows as soon as it has)
        let on_row = self.menu.is_some() && self.pointer_near_menu();
        let key = (view.clone(), format!("{sig}|{target:?}|{shown:?}|{}|{:?}|{menu_sig:?}|{clip_frame:?}|{panel:?}|{panel_side:?}|{on_row}|{}|{ask_tucked}", self.dark, self.status_pressed, (ask_lift * 40.0) as i32), cx, cy);
        let moving_status = self.status_visual.as_ref().is_some_and(|v| v.morph.is_some());
        if !moving_status && self.last_key.as_ref() == Some(&key) {
            return;
        }
        // The same picture somewhere else, as at every refresh while she walks or jumps: it's
        // moved, not drawn again.
        let alone = over.is_none() && shown == Shown::Nothing && self.menu.is_none() && panel.is_none() && self.brain.bed.is_none();
        if let Some((_, _, x, y)) = self.last_key.as_ref().filter(|last| alone && !moving_status && last.0 == key.0 && last.1 == key.1) {
            let to = (self.drawn_at.0 + cx - x, self.drawn_at.1 + cy - y);
            if unsafe { SetWindowPos(self.hwnd, std::ptr::null_mut(), to.0, to.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) } != 0 {
                self.drawn_at = to;
                self.cat_box = (cx, cy, cw, ch);
                self.tell_place(base_x, base_y, cw, ch);
                self.last_key = Some(key);
                return;
            }
        }
        let theme = BubbleTheme::new(self.dark);

        let ink = over.as_ref().map(|o| match o {
            Over::Dots => BubbleInk::Dots,
            Over::Words { text, .. } => BubbleInk::Words(text.clone()),
            Over::Pill { text, .. } => BubbleInk::Pill(text.clone()),
        });
        // on its way in: as it was when last drawn, going with her if she moves
        let exit = match (shown, &self.last_over) {
            (Shown::Leaving(out), Some((sh, ink, (x, y)))) => {
                let (dx, dy) = ((base_x - x) as f64, (base_y - y) as f64);
                let sh = BubbleShape { x: sh.x + dx, y: sh.y + dy, tip: (sh.tip.0 + dx, sh.tip.1 + dy), ..*sh };
                Some((sh.emerge(out), ink.clone()))
            }
            _ => None,
        };
        let exit_mask = exit.as_ref().and_then(|(_, ink)| ink.text().map(str::to_owned)).and_then(|t| self.glyphs(&t, 13.0, 400));
        let mut morph = None;
        let transitionable = !review_silent && target.is_some() && !is_spoken;
        if let (Some(next), Some(previous)) = (ink.as_ref(), self.status_visual.take()) {
            if transitionable && !self.reduced_motion && previous.shape.dpi == dpi {
                morph = if next == &previous.ink {
                    previous.morph
                } else {
                    // If interrupted, start at the last painted size with whichever
                    // label was most visible, not from a stale endpoint.
                    let reveal = previews_on_hover(target) && target == self.status_target
                        && matches!((&previous.ink, next), (BubbleInk::Pill(_), BubbleInk::Words(_)) | (BubbleInk::Words(_), BubbleInk::Pill(_)));
                    let reversing = reveal && previous.morph.as_ref().is_some_and(|m| m.reveal.is_some() && &m.ink == next);
                    let initial_mix = reveal.then_some(if reversing { 1.0 - previous.mix } else { 0.0 });
                    let old_ink = if reversing { previous.ink } else {
                        previous.morph.filter(|m| m.progress(now) < 0.5).map(|m| m.ink).unwrap_or(previous.ink)
                    };
                    Some(StatusMorph { from: previous.shape, ink: old_ink, since: now, reveal: initial_mix, duration: None })
                };
            }
        }

        let text_mask = ink.as_ref().and_then(BubbleInk::text).and_then(|text| self.glyphs(text, 13.0, 400));
        let (tw, th) = text_mask.as_ref().map(|g| (g.1 as f64, g.2 as f64)).unwrap_or((1.0, 1.0));
        let hovered_words = on_status && !is_spoken && matches!(ink, Some(BubbleInk::Words(_)));
        // A hovered pill grows from the same resting pill as its collapsed state.
        // Neither the entry point nor the last painted frame picks its side.
        let resting_pill = if hovered_words {
            let label = match target {
                Some(Status::Finished(_)) => Some("Reply"),
                Some(Status::Alert) => Some(reply_label.as_str()),
                Some(Status::Message(_)) => message.as_ref().map(|m| m.text.as_str()),
                _ => None,
            };
            label.map(|label| {
                let (w, h) = self.glyphs(label, 13.0, 400).map_or((1.0, 1.0), |(_, w, h)| (w as f64, h as f64));
                place(speech_bubble((w + 12.0 * dpi, h), ((11.0 * dpi).round(), (7.0 * dpi).round()),
                    head_x, base_y as f64, ch as f64, area, dpi, 1.0, 1.0))
            })
        } else { None };
        let mut shape = over.as_ref().map(|o| {
            let opacity = if let Over::Words { opacity, .. } = o { *opacity } else { 1.0 };
            // pressed, the status bubble dips a pixel toward her (whole pixels: crisp)
            let press = if self.status_pressed.is_some() && !matches!(o, Over::Words { .. }) { dpi.round().max(1.0) } else { 0.0 };
            let mut sh = if working_dots {
                BubbleShape { opacity, ..place(working_dots_shape((base_x as f64, base_y as f64, cw as f64, ch as f64), head_x, area, dpi)) }
            } else {
                let (width, pad) = if matches!(o, Over::Pill { .. }) { (tw + 12.0 * dpi, 11.0) } else { (tw, 12.0) };
                place(speech_bubble((width, th), ((pad * dpi).round(), (7.0 * dpi).round()), head_x, base_y as f64, ch as f64, area, dpi, 1.0, opacity))
            };
            // (pressed: toward Luna's side)
            let toward = if sh.tip.1 < sh.y { -1.0 } else { 1.0 };
            sh.y -= toward * press;
            sh.tip.1 -= toward * press;
            if let Some(pill) = resting_pill { sh.fit_reply_pill(pill, area); }
            if matches!(o, Over::Pill { status: Status::Ask, .. }) {
                sh.lift = ask_lift;
            }
            sh
        });
        let mut mix = 1.0;
        if let (Some(sh), Some(m)) = (shape.as_mut(), morph.as_mut()) {
            if m.reveal.is_some() && m.duration.is_none() {
                m.duration = Some(m.from.reply_preview_duration(*sh, matches!(ink.as_ref(), Some(BubbleInk::Words(_)))));
            }
            let progress = m.progress(now);
            if progress < 1.0 {
                (*sh, mix) = if let Some(initial_mix) = m.reveal {
                    m.from.reply_preview_morph(*sh, progress, self.area, initial_mix)
                } else { m.from.status_morph(*sh, progress, self.area) };
            } else {
                morph = None;
            }
        }
        let old_mask = morph.as_ref().filter(|_| mix < 1.0).and_then(|m| m.ink.text())
            .and_then(|text| self.glyphs(text, 13.0, 400));
        // (its whole place takes clicks from the start, so pointing at it can't make it flicker)
        let shape = shape.filter(|_| matches!(shown, Shown::Here(_)));
        if let (Some(sh), Some(_)) = (shape, self.claim) { self.claim = Some(pill_claim((sh.x, sh.y, sh.w, sh.h), cat, dpi)); }
        let out = if let Shown::Here(out) = shown { out } else { 0.0 };
        self.status_hit = shape.filter(|_| target.is_some()).map(|sh| (sh.x, sh.y, sh.w, sh.h));
        self.status_target = target.filter(|_| self.status_hit.is_some());
        if let Ok(mut hit) = self.shared.notification_hit.lock() {
            *hit = if pinned || working_dots || target == Some(Status::Update) { self.status_hit } else { None };
        }

        let btns = self.lay_out_row(now, (cx, cy, cw, ch), dpi);
        self.menu_hits = btns.iter().map(|b| (b.cx, b.cy, b.r * b.scale)).collect();
        if let Ok(mut m) = self.shared.menu_spots.lock() {
            if *m != self.menu_hits {
                m.clone_from(&self.menu_hits);
            }
        }

        // window bounds: Luna, plus the bubble and room for its shadow
        let u = (k / 2).max(1);
        let headroom = 12 * u;
        let mut left = cx - 6 * u;
        let mut top = cy - headroom;
        let mut right = cx + cw + 6 * u;
        let mut bottom = cy + ch + 2 * u;
        // her laptop lifts toward her chest as she takes it out or tucks it away
        let laptop = view.laptop.filter(|_| clip_frame.is_none()).and_then(|n| {
            let at = laptop_origin(n);
            self.frame(AnimId::Laptop, n).cloned().map(|(lp, lw, lh)| {
                let col = if view.left { SPRITE_W as i32 - at.0 - lw as i32 } else { at.0 };
                (lp, lw, lh, base_x + col * k, base_y + at.1 * k)
            })
        });
        if let Some((_, lw, _, lx, _)) = &laptop {
            left = left.min(*lx - u);
            right = right.max(*lx + *lw as i32 * k + u);
        }
        if let Some((_, spot, w, h, _)) = clip_frame {
            left = left.min(spot.x);
            top = top.min(spot.y);
            right = right.max(spot.x + w as i32 * spot.scale);
            bottom = bottom.max(spot.y + h as i32 * spot.scale);
        }
        if let Some(b) = self.brain.bed {
            left = left.min(b.0.round() as i32 - 3 * k);
            right = right.max(b.0.round() as i32 + cw + 3 * k);
            bottom = bottom.max(b.1.round() as i32 + ch + 3 * k);
        }
        if !btns.is_empty() {
            let m = 16.0 * dpi;
            let label_room = 34.0 * dpi;
            for b in btns.iter().filter(|b| has_geometry(b.cx, b.cy, b.r)) {
                let r = b.r * 1.1;
                left = left.min((b.cx - r - m - 30.0 * dpi).floor() as i32);
                right = right.max((b.cx + r + m + 30.0 * dpi).ceil() as i32);
                top = top.min((b.cy - r - m - label_room).floor() as i32);
                bottom = bottom.max((b.cy + r + m + label_room).ceil() as i32);
            }
        }
        for sh in shape.iter().chain(exit.as_ref().map(|((sh, _), _)| sh)) {
            let m = 14.0 * dpi;
            left = left.min((sh.x - m).floor() as i32);
            right = right.max((sh.x + sh.w + m).ceil() as i32);
            top = top.min((sh.y - m).floor() as i32);
            bottom = bottom.max((sh.y + sh.h + m).ceil() as i32);
        }
        let (ww, wh) = (right - left, bottom - top);
        if !self.ensure_surface(ww, wh) {
            return;
        }
        let bits = self.surface.as_ref().unwrap().bits;
        let buf = unsafe { std::slice::from_raw_parts_mut(bits, (ww * wh) as usize) };
        buf.fill(0);
        let mut glass = std::mem::take(&mut self.glass);
        let mut cv = Canvas { px: buf, w: ww, h: wh };
        let ox = cx - left;
        let oy = cy - top;

        // dust puffs on landing
        for (dir, age) in &view.dust {
            let age = *age as f64 / 1000.0;
            let a = ((1.0 - age) * 220.0) as u8;
            let dx = (*dir as f64 * (cw as f64 * 0.35 + age * 10.0 * k as f64)) as i32;
            let x = ox + cw / 2 + dx;
            let y = oy + ch - 2 * u - (age * 3.0 * u as f64) as i32;
            cv.fill(x, y, 2 * u, 2 * u, pm(DUST, a));
        }
        // her goodbye bed: it pops up with a little settle, behind and in front of her
        let bed = self.brain.bed.zip(self.bed_since).map(|(b, since)| {
            let t = (now - since).as_secs_f64();
            let a = if self.reduced_motion { 1.0 } else { smoothstep(t / 0.25) };
            let lift = if self.reduced_motion { 0 } else { ((1.0 - settle(t, 0.3)) * 3.0 * k as f64).round() as i32 };
            ((b.0.round() as i32 - left) - 2 * k, (b.1.round() as i32 - top) + 10 * k + lift, (a * 255.0) as u8)
        });
        if let Some((bx, by, a)) = bed {
            cv.pattern(&BED_BACK, bx, by, k, BED_RIM, a);
            cv.pattern(&BED_CUSHION, bx, by + k, k, BED_INSIDE, a);
        }
        // behind her, so her paws are over its keys
        if let Some((lp, lw, lh, lx, ly)) = &laptop {
            cv.sprite(lp, *lw, *lh, lx - left, ly - top, k, view.left, 255);
        }
        if let (Some((frame, spot, w, h, _)), Some(clip)) = (clip_frame, self.bubble.as_ref().and_then(|b| b.clip.as_ref())) {
            cv.sprite(clip.pixels_of(frame), w, h, spot.x - left, spot.y - top, spot.scale, spot.mirrored, 255);
        } else if let Some((sp, sw, sh)) = self.frame(view.anim, view.index) {
            cv.sprite(sp, *sw, *sh, ox, oy, k, view.left, 255);
        }
        if let Some((bx, by, a)) = bed {
            cv.pattern(&BED_FRONT, bx, by + 2 * k, k, BED_RIM, a);
            cv.pattern(&BED_FRONT_LIGHT, bx, by + 2 * k, k, BED_RIM_LIGHT, a);
            cv.pattern(&BED_FRONT_SHADE, bx, by + 2 * k, k, BED_SHADE, a);
        }
        for (p, z) in view.zzz.iter().enumerate() {
            let z = *z as f64 / 1000.0;
            let a = if z < 0.2 { z / 0.2 } else { 1.0 - (z - 0.2) / 0.8 };
            let zx = ox + (if view.left { 4 } else { 14 }) * k + (z * 6.0 * u as f64) as i32 + p as i32 * u;
            let zy = oy + 2 * k - (z * 10.0 * u as f64) as i32;
            let glyph: &[&str] = if p == 2 { &Z_GLYPH_FULL } else { &Z_GLYPH };
            cv.pattern(glyph, zx, zy, (u / 2).max(1), ZZZ, (a.clamp(0.0, 1.0) * 230.0) as u8);
        }
        let something_above = shape.is_some();
        for (fx, rise, a) in &view.hearts {
            let (hx, hy) = if something_above {
                // beside her, so they don't float into the bubble above her head
                let side = if view.left { 0.06 } else { 0.78 };
                (ox + ((side + *fx as f64 / 1000.0 * 0.16) * cw as f64) as i32, oy + ch / 3 - (*rise as f64 / 1000.0 * 6.0 * u as f64) as i32)
            } else {
                (ox + (*fx as f64 / 1000.0 * cw as f64) as i32, oy + 2 * k - (*rise as f64 / 1000.0 * 10.0 * u as f64) as i32)
            };
            cv.pattern(&HEART, hx, hy, (u / 2).max(1), PINK, *a);
        }

        // the bubble, in canvas coordinates
        if let (Some(full), Some(ink)) = (shape, ink) {
            let (mut sh, inked) = full.emerge(out);
            let (dx, dy) = (left as f64, top as f64);
            sh.x -= dx;
            sh.y -= dy;
            sh.tip = (sh.tip.0 - dx, sh.tip.1 - dy);
            glass.paint(&sh, &mut cv, &theme);
            if let Some(previous) = morph.as_ref() {
                let outgoing = BubbleShape { opacity: sh.opacity * inked * (1.0 - mix), ..sh };
                previous.ink.paint(&mut cv, &outgoing, old_mask.as_ref(), &theme, phase, on_status, !self.dark, previous.reveal.is_some());
            }
            let incoming = BubbleShape { opacity: sh.opacity * inked * mix, ..sh };
            ink.paint(&mut cv, &incoming, text_mask.as_ref(), &theme, phase, on_status, !self.dark, out < 1.0 || morph.as_ref().is_some_and(|m| m.reveal.is_some()));
            self.last_over = Some((full, ink.clone(), (base_x, base_y)));
            if transitionable {
                self.status_visual = shape.map(|shape| StatusVisual { shape, ink, morph, mix });
            }
        }
        if let Some(((mut sh, inked), ink)) = exit {
            let (dx, dy) = (left as f64, top as f64);
            sh.x -= dx;
            sh.y -= dy;
            sh.tip = (sh.tip.0 - dx, sh.tip.1 - dy);
            glass.paint(&sh, &mut cv, &theme);
            let sh = BubbleShape { opacity: sh.opacity * inked, ..sh };
            ink.paint(&mut cv, &sh, exit_mask.as_ref(), &theme, phase, false, !self.dark, true);
        }

        self.paint_row(&mut cv, &mut glass, &btns, (left, top), dpi, &to_do, widget_replies.as_ref());
        self.glass = glass;
        self.cat_box = clip_frame.map_or((cx, cy, cw, ch), |(_, _, _, _, body)| body);

        let fade_value = match display_move {
            Some(DisplayMove::Hopping(hop)) => hop.frame(now).1,
            _ => self.fade_value(now),
        };
        let painted = unsafe {
            let s = self.surface.as_ref().unwrap();
            let screen = GetDC(std::ptr::null_mut());
            let dst = POINT { x: left, y: top };
            let size = SIZE { cx: ww, cy: wh };
            let src = POINT { x: 0, y: 0 };
            let fade = (fade_value * 255.0).round().clamp(0.0, 255.0) as u8;
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: fade, AlphaFormat: AC_SRC_ALPHA as u8 };
            let ok = UpdateLayeredWindow(self.hwnd, screen, &dst, &size, s.dc, &src, 0, &blend, ULW_ALPHA) != 0;
            ReleaseDC(std::ptr::null_mut(), screen);
            ok
        };
        if painted && !self.window_hidden && target == Some(Status::Update)
            && text_mask.is_some() && shape.is_some_and(|sh| sh.opacity * out * fade_value >= 0.5) {
            self.update_shown();
        }
        self.tell_place(base_x, base_y, cw, ch);
        self.drawn_at = (left, top);
        self.last_key = painted.then_some(key);
    }

    /// Where she is, for whoever puts something beside her.
    pub(super) fn tell_place(&self, x: i32, y: i32, w: i32, h: i32) {
        if let Ok(mut r) = self.shared.rect.lock() {
            let a = self.area;
            *r = CatRect { x, y, w, h, work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32), scale: self.dpi };
        }
    }
}
