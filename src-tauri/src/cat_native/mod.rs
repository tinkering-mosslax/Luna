#![cfg_attr(not(windows), allow(dead_code))]
//! Luna on Windows: a layered, per-pixel-alpha window that draws the pixel sprite
//! directly. No browser engine is involved, so an idle Luna costs a few MB.
//!
//! `Brain` is the behaviour (walking with easing, jumping onto windows, riding and
//! falling off them, napping when you're away…) and is plain Rust so it can be tested
//! anywhere. `win` owns the Win32 window: crisp whole-number pixel scaling, speech
//! bubbles, vsync-paced motion while moving, and a fully idle thread otherwise.

use crate::sprites::{self, Anim};
use crate::talk::Moment;
use std::time::{Duration, Instant};

mod brain;
#[cfg(any(windows, test))]
mod fullscreen;
mod menu;
mod paint;
#[cfg(any(windows, test))]
mod presence;
#[cfg(any(windows, test))]
pub(crate) mod summon;
#[cfg(any(windows, test))]
mod replies;
#[cfg(any(windows, test))]
mod speech;
#[cfg(windows)]
mod win;

pub use brain::*;
pub use paint::*;

pub enum MenuAction {
    Warm,
    Open(usize),
    NewWidget,
    WidgetContext(crate::config::Shortcut, WidgetMenuAnchor),
    /// Right-clicked something of hers that has no menu: one that's open closes.
    CloseContext,
}

#[derive(Clone)]
pub struct WidgetMenuAnchor {
    pub owner: isize,
    pub button: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
}

#[derive(Clone, Copy)]
pub enum WidgetMenuAction {
    Settings,
    Archive,
    Delete,
}

#[cfg(all(windows, feature = "local-build"))]
pub(crate) use win::screen_filled;
#[cfg(windows)]
pub use win::{glyph_of, glyph_of_png, quiet_mode, user_idle_secs, Handlers, Shared, ShortcutBubble};
#[cfg(windows)]
pub(crate) use win::start;
