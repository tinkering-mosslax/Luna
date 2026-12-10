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
mod menu;
mod paint;
#[cfg(any(windows, test))]
mod replies;
#[cfg(any(windows, test))]
mod speech;
#[cfg(windows)]
mod win;

pub use brain::*;
pub use paint::*;
#[cfg(windows)]
pub use win::{glyph_of, glyph_of_png, quiet_mode, start, user_idle_secs, Handlers, Shared, ShortcutBubble};
