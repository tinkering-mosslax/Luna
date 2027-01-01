//! Her menu: the order of its bubbles, which side of her they sit on, and how they turn
//! round her to the other side.

/// The order her menu bubbles sit in (left to right): your saved order, with anything new
/// added at the end and anything gone left out. Items are 0 Chat, 1 Settings, then
/// your own bubbles.
pub fn menu_order(saved: &[usize], n: usize) -> Vec<usize> {
    let mut order: Vec<usize> = vec![];
    for &i in saved {
        if i < n && !order.contains(&i) {
            order.push(i);
        }
    }
    let missing: Vec<usize> = (0..n).filter(|i| !order.contains(i)).collect();
    order.extend(missing);
    order
}

/// The dotted add slot is last and only exists when another optional bubble fits.
pub fn launcher_order(saved: &[usize], optional: usize) -> Vec<usize> {
    let add = 2 + optional;
    let mut order = menu_order(saved, add);
    if optional < crate::config::MAX_SHORTCUTS {
        order.push(add);
    }
    order
}

/// A slot outside her order keeps its item ID but has no geometry. It must never
/// affect the shared surface, pointer hit testing, or hover easing.
pub fn has_geometry(x: f64, y: f64, radius: f64) -> bool {
    x.is_finite() && y.is_finite() && radius.is_finite() && radius > 0.0
}

/// Move `item` to `slot`, the others closing up around it.
pub fn move_to_slot(order: &mut Vec<usize>, item: usize, slot: usize) {
    if let Some(from) = order.iter().position(|&i| i == item) {
        order.remove(from);
        order.insert(slot.min(order.len()), item);
    }
}

/// The place in her menu's row (`places`: each one's x) nearest to `x`.
pub fn nearest_place(places: &[f64], x: f64) -> usize {
    (0..places.len()).min_by(|&p, &q| (places[p] - x).abs().total_cmp(&(places[q] - x).abs())).unwrap_or(0)
}

/// Her menu either side of her (her chat on one side, no room on the other): `left` of the
/// `n` bubbles go on her left, the rest on her right, as evenly as the screen allows.
pub fn menu_left_count(n: usize, cat: (f64, f64), area: (f64, f64), d: f64, gap: f64) -> usize {
    let (cx, cw) = cat;
    let (ax, aw) = area;
    let fits_left = |k: usize| cx - gap - k as f64 * (d + gap) >= ax;
    let fits_right = |k: usize| cx + cw + gap + k as f64 * (d + gap) <= ax + aw;
    let mut left = n / 2;
    while left > 0 && !fits_left(left) {
        left -= 1;
    }
    while left < n && !fits_right(n - left) {
        left += 1;
    }
    left
}

/// Which side of her the menu's row is on: under or over her, or either side of her (this
/// many on her left).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuSide {
    pub above: bool,
    pub beside: Option<usize>,
}

/// Where an open row should be, given where it is and where a fresh one would go. It never
/// moves while the pointer is on it. Beside a panel it only moves when something needs its
/// place; once the panel is gone it goes back to where a fresh row would be.
pub fn settled_side(now: MenuSide, fresh: MenuSide, pointer_on_row: bool, still_clear: bool, panel_out: bool) -> MenuSide {
    if pointer_on_row || (still_clear && panel_out) { now } else { fresh }
}

/// Whether the pointer holds the row where it is: near one of its bubbles, or right on one.
/// Over Luna herself only right on one counts, as the nearest bubbles reach over her.
pub fn holds_row(near: bool, on_bubble: bool, over_her: bool) -> bool {
    on_bubble || (near && !over_her)
}

/// Her menu turning to her other side: how long each bubble takes, and how far behind the
/// one before it each starts.
pub(super) const TURN_LEN: f64 = 0.38;
pub(super) const TURN_STAGGER: f64 = 0.03;

/// How far into a panel's closing (0.42 s) the row sets off for the side the panel had: it comes
/// round her as the last of the panel goes into her, rather than after.
pub(super) const TURN_BACK_AFTER: std::time::Duration = std::time::Duration::from_millis(100);

/// A bubble going round `about` from `from` to `to` (`k`: 0 to 1), the way a wheel turns,
/// on its own side of her: one on her left goes round her left, one on her right round
/// her right, so the row keeps its order.
pub fn orbit(from: (f64, f64), to: (f64, f64), about: (f64, f64), k: f64) -> (f64, f64) {
    use std::f64::consts::{PI, TAU};
    let polar = |p: (f64, f64)| ((p.1 - about.1).atan2(p.0 - about.0), (p.0 - about.0).hypot(p.1 - about.1));
    let ((a0, r0), (a1, r1)) = (polar(from), polar(to));
    let left = to.0 < about.0;
    // the shorter way round, unless that's round her other side
    let mut turn = (a1 - a0 + PI).rem_euclid(TAU) - PI;
    if ((a0 + turn / 2.0).cos() < 0.0) != left {
        turn -= turn.signum() * TAU;
    }
    let (a, r) = (a0 + turn * k, r0 + (r1 - r0) * k);
    (about.0 + r * a.cos(), about.1 + r * a.sin())
}

/// Where place `s` (fractional while one slides) goes when her menu is either side of her
/// (`cat`: her x and width).
pub fn beside_x(s: f64, left: usize, cat: (f64, f64), d: f64, gap: f64) -> f64 {
    let (cx, cw) = cat;
    let l = left as f64;
    if s < l - 0.5 {
        cx - gap - d / 2.0 - (l - 1.0 - s) * (d + gap)
    } else {
        cx + cw + gap + d / 2.0 + (s - l) * (d + gap)
    }
}

#[cfg(test)]
mod menu_order_tests {
    use super::*;

    #[test]
    fn your_order_is_kept_with_new_bubbles_added_at_the_end() {
        assert_eq!(menu_order(&[], 4), vec![0, 1, 2, 3]);
        assert_eq!(menu_order(&[3, 0, 2, 1], 4), vec![3, 0, 2, 1]);
        // a bubble added since: at the end; one removed: gone; repeats ignored
        assert_eq!(menu_order(&[2, 0, 1], 5), vec![2, 0, 1, 3, 4]);
        assert_eq!(menu_order(&[4, 0, 0, 1, 2, 3], 4), vec![0, 1, 2, 3]);
    }

    #[test]
    fn the_dotted_add_slot_disappears_at_capacity_and_returns_after_removal() {
        let max = crate::config::MAX_SHORTCUTS;
        let last = max + 1;
        let saved = [last - 1, 0, 1];
        let before = launcher_order(&saved, max - 1);
        assert_eq!(before.last(), Some(&last));
        let full = launcher_order(&saved, max);
        assert_eq!(full.len(), max + 2);
        assert!(!full.contains(&(last + 1)));
        assert!(full.contains(&last)); // the sixth widget still has its own slot
        assert_eq!(launcher_order(&saved, max - 1), before);
    }

    #[test]
    fn hidden_slot_cannot_expand_the_shared_surface() {
        let slots = [(85.0, 100.0, 12.0), (-1e9, -1e9, 0.0), (115.0, 100.0, 12.0)];
        let visible: Vec<_> = slots.into_iter().enumerate()
            .filter(|(_, (x, y, r))| has_geometry(*x, *y, *r)).collect();
        assert_eq!(visible, vec![(0, slots[0]), (2, slots[2])]);
        assert_eq!(visible.iter().map(|(_, (x, _, r))| x-r).fold(f64::INFINITY, f64::min), 73.0);
        assert!(!has_geometry(f64::NAN, 0.0, 1.0));
    }

    #[test]
    fn a_dragged_bubble_takes_the_place_it_is_dropped_on() {
        let mut o = vec![0, 1, 2, 3];
        move_to_slot(&mut o, 3, 0);
        assert_eq!(o, vec![3, 0, 1, 2]);
        move_to_slot(&mut o, 3, 9);
        assert_eq!(o, vec![0, 1, 2, 3]);
        // the place under the pointer: four places 40 px apart around x = 100
        let row = [40.0, 80.0, 120.0, 160.0];
        assert_eq!(nearest_place(&row, 100.0 - 60.0), 0);
        assert_eq!(nearest_place(&row, 100.0 + 61.0), 3);
        assert_eq!(nearest_place(&row, -500.0), 0);
        assert_eq!(nearest_place(&row, 101.0), 2);
    }

    #[test]
    fn an_open_row_stays_put_under_the_pointer_and_until_its_place_is_needed() {
        let over = MenuSide { above: true, beside: None };
        let under = MenuSide { above: false, beside: None };
        // her chat (under her) is still there, or still closing: the row stays over her
        assert_eq!(settled_side(over, under, false, true, true), over);
        // it's gone: the row goes back under her, once the pointer isn't on it
        assert_eq!(settled_side(over, under, true, true, false), over);
        assert_eq!(settled_side(over, under, false, true, false), under);
        // a pill takes its place: it waits for the pointer to leave, then makes room
        assert_eq!(settled_side(over, under, true, false, true), over);
        assert_eq!(settled_side(over, under, false, false, true), under);
    }

    #[test]
    fn resting_on_her_does_not_hold_the_row_but_its_bubbles_do() {
        assert!(!holds_row(true, false, true), "over her, near a bubble");
        assert!(holds_row(true, true, true), "on a bubble that reaches over her");
        assert!(holds_row(true, false, false), "between two bubbles");
        assert!(!holds_row(false, false, false));
    }

    #[test]
    fn a_row_turning_back_reaches_the_panels_side_as_the_panel_fades() {
        // (how far round the first bubble is, this long after the panel began to close)
        let at = |t: f64| crate::cat_native::smoothstep((t - TURN_BACK_AFTER.as_secs_f64()) / TURN_LEN);
        assert!(at(0.3) < 0.6, "about level with her as the panel begins to fade: {}", at(0.3));
        assert!(at(0.42) < 1.0, "still arriving once it's gone: {}", at(0.42));
    }

    #[test]
    fn turning_to_her_other_side_each_bubble_goes_round_her_on_its_own_side() {
        let her = (500.0, 400.0);
        let close = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        // under her, left of her, to over her: round her left
        let (from, to) = ((440.0, 450.0), (440.0, 350.0));
        assert!(close(orbit(from, to, her, 0.0), from) && close(orbit(from, to, her, 1.0), to));
        let halfway = orbit(from, to, her, 0.5);
        assert!(halfway.0 < 440.0 && (halfway.1 - 400.0).abs() < 1.0, "out to her left: {halfway:?}");
        // right of her: round her right
        let halfway = orbit((560.0, 450.0), (560.0, 350.0), her, 0.5);
        assert!(halfway.0 > 560.0, "out to her right: {halfway:?}");
        // and back again the same way round
        let back = orbit((440.0, 350.0), (440.0, 450.0), her, 0.5);
        assert!(back.0 < 440.0, "{back:?}");
        // always out round her, never through her
        for k in 0..=20 {
            let p = orbit(from, to, her, k as f64 / 20.0);
            assert!((p.0 - her.0).hypot(p.1 - her.1) >= 70.0 - 1e-6, "{p:?}");
        }
    }

    #[test]
    fn with_her_chat_open_and_no_room_her_menu_goes_either_side_of_her() {
        let (d, gap) = (40.0, 10.0);
        // in the middle of the screen: half each side, clear of her
        let cat = (900.0, 60.0);
        let left = menu_left_count(5, cat, (0.0, 1920.0), d, gap);
        assert_eq!(left, 2);
        let xs: Vec<f64> = (0..5).map(|p| beside_x(p as f64, left, cat, d, gap)).collect();
        assert!(xs[0] < xs[1] && xs[1] < 900.0 - gap && xs[2] > 960.0 + gap && xs[2] < xs[3]);
        assert_eq!(xs[1] + d / 2.0 + gap, 900.0, "the nearest one just clear of her");
        assert_eq!(xs[3] - xs[2], d + gap);
        // near the left edge of the screen: more of them on her right
        let near = (60.0, 60.0);
        let left = menu_left_count(5, near, (0.0, 1920.0), d, gap);
        assert_eq!(left, 1);
        assert!(beside_x(0.0, left, near, d, gap) - d / 2.0 >= 0.0);
        // at the right edge: all of them on her left
        assert_eq!(menu_left_count(4, (1880.0, 40.0), (0.0, 1920.0), d, gap), 4);
        // dropping a dragged one: the nearest place either side of her
        let row: Vec<f64> = (0..4).map(|p| beside_x(p as f64, 2, cat, d, gap)).collect();
        assert_eq!(nearest_place(&row, 905.0), 1);
        assert_eq!(nearest_place(&row, 958.0), 2);
    }
}
