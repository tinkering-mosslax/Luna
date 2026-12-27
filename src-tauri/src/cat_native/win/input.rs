//! What the pointer and Windows do to her: the messages her window gets.
use super::*;

/// A panic must never unwind out of the window procedure (that would end the whole app):
/// note it, and the loop puts Luna back together (see `start`).
pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { handle_message(hwnd, msg, wparam, lparam) })) {
        Ok(r) => r,
        Err(_) => {
            BROKEN.with(|b| b.set(true));
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

pub(super) unsafe fn handle_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let now = Instant::now();
    match msg {
        WM_APP => {
            #[cfg(feature = "crash-drill")]
            drill::in_a_message();
            with_state(|s| s.take_inputs(now));
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
            1
        }
        WM_LBUTTONDOWN => {
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            with_state(|s| {
                let shortcut_hit = matches!(s.status_target, Some(Status::Dots | Status::Update)) && s.on_status(pt.x, pt.y);
                if let Some(i) = (!shortcut_hit).then(|| s.menu_hit(pt.x, pt.y)).flatten() {
                    // pressing a menu bubble, not Luna: a click, or held and moved, a drag
                    // to rearrange the row
                    let centre = s.menu_hits.get(i).map(|h| (h.0, h.1)).unwrap_or((pt.x as f64, pt.y as f64));
                    if let Some(m) = s.menu.as_mut() {
                        m.pressed = Some(i);
                        m.last_active = now;
                        let at = (pt.x as f64, pt.y as f64);
                        m.drag = (i < 2 + m.extra.len()).then_some(MenuDrag { item: i, from: (pt.x, pt.y), at, grab: (centre.0 - at.0, centre.1 - at.1), active: false });
                    }
                    return;
                }
                if s.on_status(pt.x, pt.y) {
                    s.status_pressed = s.status_target;
                    s.status_press_at = (pt.x, pt.y);
                    s.last_key = None;
                    return;
                }
                s.pressed = Some((pt, s.brain.pos));
                s.dragging = false;
                s.brain.pressed = true; // instant feedback on press, before release
                s.drag_trail.clear();
            });
            SetCapture(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                return 0;
            }
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mut said = vec![];
            let track = with_state(|s| {
                if let Some(m) = s.menu.as_mut() {
                    if let Some(g) = m.drag.as_mut() {
                        g.at = (pt.x as f64, pt.y as f64);
                        if !g.active && ((pt.x - g.from.0) as f64).hypot((pt.y - g.from.1) as f64) >= 6.0 {
                            g.active = true;
                            m.hover = None;
                        }
                        if g.active {
                            let item = g.item;
                            let place = nearest_place(&m.places, g.at.0 + g.grab.0).min(1 + m.extra.len());
                            move_to_slot(&mut m.order, item, place);
                        }
                        m.last_active = now;
                        s.last_key = None;
                        return false;
                    }
                }
                if let Some((p0, _)) = s.pressed {
                    let (dx, dy) = ((pt.x - p0.x) as f64, (pt.y - p0.y) as f64);
                    if !s.dragging && dx.hypot(dy) >= 8.0 {
                        s.game_home = None;
                        s.dragging = true;
                        if let Some(m) = s.brain.start_drag(now) {
                            said.push(m);
                        }
                    }
                    if s.dragging {
                        // she hangs from the pointer by her scruff
                        s.brain.hold(now, (pt.x as f64, pt.y as f64));
                        s.drag_trail.push((now, pt.x as f64, pt.y as f64));
                        let cutoff = now - Duration::from_millis(120);
                        s.drag_trail.retain(|(t, _, _)| *t >= cutoff);
                    }
                    false
                } else {
                    // over one of her menu bubbles, or over Luna herself?
                    let hit = s.menu_hit(pt.x, pt.y);
                    if let Some(m) = s.menu.as_mut() {
                        if m.hover.map(|(i, _)| i) != hit {
                            m.hover = hit.map(|i| (i, now));
                        }
                        m.last_active = now;
                    }
                    let on_status = s.on_status(pt.x, pt.y);
                    if on_status != s.status_hover.is_some() {
                        s.status_hover = on_status.then_some((pt.x as f64, pt.y as f64));
                        s.last_key = None;
                    }
                    let (x, y, w, h) = s.cat_box;
                    let on_cat = pt.x >= x && pt.x < x + w && pt.y >= y && pt.y < y + h;
                    if on_cat != s.brain.hovering {
                        s.brain.set_hover(on_cat, now);
                    }
                    let start = !s.tracking;
                    s.tracking = true;
                    start
                }
            });
            fire(said);
            if track == Some(true) {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
            }
            0
        }
        WM_RBUTTONUP => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            if let Some((widget, anchor, cb)) = with_state(|s| {
                let hit = s.menu_hit(pt.x, pt.y)?;
                let widget = s.menu.as_ref()?.extra.get(hit.checked_sub(2)?)?.widget.clone()?;
                let &(x, y, r) = s.menu_hits.get(hit)?;
                let a = s.area;
                s.popup_requested = Some(Instant::now());
                Some((widget, WidgetMenuAnchor {
                    owner: s.hwnd as isize,
                    button: ((x - r).round() as i32, (y - r).round() as i32, (2.0 * r).round() as i32, (2.0 * r).round() as i32),
                    work: (a.x as i32, a.y as i32, a.w as i32, a.h as i32),
                }, s.cb.clone()))
            }).flatten() {
                std::thread::spawn(move || (cb.on_menu)(MenuAction::WidgetContext(widget, anchor)));
            } else if crate::widget_menu::is_open() {
                if let Some(cb) = with_state(|s| s.cb.clone()) {
                    std::thread::spawn(move || (cb.on_menu)(MenuAction::CloseContext));
                }
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if with_state(|s| s.leaving.is_some()).unwrap_or(false) {
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
                return 0;
            }
            let mut menu_action = None;
            let mut reordered = None;
            let mut woke = false;
            let mut status_click = None;
            let mut frantic_click = None;
            let action = with_state(|s| {
                // a bubble that was held and moved: dropped into its new place
                if let Some(m) = s.menu.as_mut() {
                    if m.drag.as_ref().map(|g| g.active).unwrap_or(false) {
                        m.drag = None;
                        m.pressed = None;
                        m.last_active = now;
                        // her order from now on: the next time her bubbles come out too
                        // (the ones taken out of her menu keep their places after it)
                        let add = 2 + m.extra.len();
                        let persisted: Vec<_> = m.order.iter().copied().filter(|&i| i != add).collect();
                        let mut order = persisted.clone();
                        order.extend(s.shared.menu_order.lock().map(|o| o.clone()).unwrap_or_default().into_iter().filter(|i| !persisted.contains(i)));
                        s.shared.set_menu_order(order);
                        reordered = Some((persisted, s.cb.clone()));
                        s.last_key = None;
                        return None;
                    }
                    if msg == WM_LBUTTONUP {
                        m.drag = None;
                    }
                }
                // the status bubble: let go on it and the chat opens, straight to the reply
                if let Some(target) = s.status_pressed.take() {
                    s.last_key = None;
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    // (it may have changed shape under the pointer meanwhile: a click that
                    // barely moved still counts)
                    let (px, py) = s.status_press_at;
                    let still = ((pt.x - px) as f64).hypot((pt.y - py) as f64) < 6.0 * s.ui();
                    if msg == WM_LBUTTONUP && (still || s.on_status(pt.x, pt.y)) {
                        // Don't reinterpret a click if the notice changed under the pointer.
                        if let Status::Finished(chat) = target {
                            if let Ok(mut replies) = s.shared.replies.lock() { replies.dismiss(chat); }
                        }
                        if target == Status::Update && s.status_target == Some(Status::Update) {
                            s.update_shown();
                            s.update_notice.dismiss();
                        }
                        if target == Status::Ask {
                            s.ask_panel = Some((now, false));
                        }
                        if !s.inputs.waiting || !matches!(target, Status::Alert | Status::Finished(_)) {
                            if !matches!(target, Status::Ask | Status::Update) {
                                s.status_clicked = Some(now);
                            }
                            status_click = Some((target, s.notice_above(), s.cb.clone()));
                        }
                    }
                    return None;
                }
                if msg == WM_LBUTTONUP {
                    if let Some(i) = s.menu.as_mut().and_then(|m| m.pressed.take()) {
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        if s.menu_hit(pt.x, pt.y) == Some(i) {
                            let add = s.menu.as_ref().map(|m| 2 + m.extra.len());
                            s.close_menu(now);
                            let action = if Some(i) == add { MenuAction::NewWidget } else { MenuAction::Open(i) };
                            menu_action = Some((action, s.cb.clone()));
                        }
                        return None;
                    }
                }
                s.pressed.take()?;
                s.brain.pressed = false;
                if s.dragging {
                    s.dragging = false;
                    s.poll_environment(now, true);
                    let w = s.world();
                    // throw velocity from the last ~120 ms of the drag
                    let v = match (s.drag_trail.first(), s.drag_trail.last()) {
                        (Some(a), Some(b)) if b.0 > a.0 => {
                            let dt = (b.0 - a.0).as_secs_f64().max(0.016);
                            ((b.1 - a.1) / dt, (b.2 - a.2) / dt)
                        }
                        _ => (0.0, 0.0),
                    };
                    // a pointer that stopped before letting go means no throw
                    let stale = s.drag_trail.last().map(|t| now - t.0 > Duration::from_millis(60)).unwrap_or(true);
                    s.brain.release(now, &w, if stale { (0.0, 0.0) } else { v });
                    let p = (s.brain.pos.0 as i32, s.brain.pos.1 as i32);
                    Some((false, p, s.cb.clone()))
                } else if msg == WM_LBUTTONUP {
                    if s.brain.is_frantic() && !Brain::working(&s.inputs) {
                        // frantic about something due: clicking her opens it (she pauses
                        // while it's open, and carries on if it's still not done)
                        frantic_click = Some(s.cb.clone());
                        None
                    } else if !Brain::working(&s.inputs) && s.brain.hop(now) {
                        // she was napping: this click wakes her (the next one opens her bubbles)
                        woke = true;
                        None
                    } else if s.inputs.chat_open {
                        // the chat is open: clicking her brings it back to front, never closes it
                        Some((true, (0, 0), s.cb.clone()))
                    } else {
                        // otherwise her menu bubbles pop out (or tuck away)
                        if s.menu_open() {
                            s.close_menu(now);
                        } else {
                            s.open_menu(now);
                        }
                        None
                    }
                } else {
                    None
                }
            })
            .flatten();
            if msg == WM_LBUTTONUP {
                ReleaseCapture(); // may send WM_CAPTURECHANGED; state is no longer borrowed
            }
            if woke {
                fire(vec![Moment::Woken]);
            }
            if let Some((i, cb)) = menu_action {
                std::thread::spawn(move || (cb.on_menu)(i));
            }
            if let Some((order, cb)) = reordered {
                std::thread::spawn(move || (cb.on_reorder)(order));
            }
            if let Some(cb) = frantic_click {
                std::thread::spawn(move || (cb.on_frantic)());
            }
            if let Some((status, pill_up, cb)) = status_click {
                std::thread::spawn(move || (cb.on_status)(status, pill_up));
            }
            if let Some((clicked, p, cb)) = action {
                std::thread::spawn(move || if clicked { (cb.on_focus_chat)() } else { (cb.on_dropped)(p.0, p.1) });
            }
            0
        }
        WM_DROPFILES => {
            use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
            let drop = wparam as HDROP;
            let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
            let paths: Vec<String> = (0..count)
                .filter_map(|i| {
                    let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    (DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32) > 0).then(|| String::from_utf16_lossy(&buf[..len]))
                })
                .collect();
            DragFinish(drop);
            if let (Some(cb), false) = (with_state(|s| s.cb.clone()), paths.is_empty()) {
                std::thread::spawn(move || (cb.on_files)(paths));
            }
            0
        }
        WM_HOTKEY => {
            // Both inputs move the sprite without opening or focusing a panel.
            let mut point = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut point) != 0 {
                with_state(|s| if s.registered_hotkey.is_some_and(|(id, _)| wparam == id as usize) { s.summon = Some(point); });
            }
            0
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                s.tracking = false;
                s.status_hover = None;
                s.last_key = None;
                s.brain.set_hover(false, now);
                if let Some(m) = s.menu.as_mut() {
                    m.hover = None;
                    m.pressed = None;
                }
            });
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            with_state(|s| s.refresh_metrics());
            0
        }
        WM_DESTROY => {
            with_state(|s| s.free_surface());
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
