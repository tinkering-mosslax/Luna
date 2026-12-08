//! Bounded, data-only widget sprite strips drawn in place of desktop Luna.
//! Nothing in a clip runs: it is pixels and timing only.

use crate::cat_native::{Area, SPRITE_H, SPRITE_W};
use std::{io::Read, path::Path, time::Duration};

/// The largest strip a kind may supply.
const MAX_BYTES: u64 = 512 * 1024;
/// The most frames in one clip.
const MAX_FRAMES: usize = 48;
/// The longest a clip may play.
const MAX_LENGTH_MS: u64 = 2400;

/// `<name>.json`: one frame's size (sprite pixels), where Luna's own sprite sits in it
/// (her top-left corner, facing right), and how long each frame shows.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    width: usize,
    height: usize,
    anchor: [usize; 2],
    frame_ms: u64,
}

/// A decoded, validated clip: frames stacked top to bottom in `pixels` (straight RGBA).
pub struct Clip {
    pub pixels: Vec<[u8; 4]>,
    pub width: usize,
    pub height: usize,
    anchor: [usize; 2],
    frame_ms: u64,
    frames: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub scale: i32,
    pub mirrored: bool,
}

/// A file directly inside `folder`, read only up to `limit` bytes.
fn bounded(folder: &Path, filename: &str, limit: u64) -> Option<Vec<u8>> {
    let path = folder.join(filename).canonicalize().ok()?;
    if path.parent()? != folder || !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// A name a kind or clip may have: lowercase letters, digits and dashes, as kind ids.
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Load clip `name` from kind `kind`'s own `animations` folder under `root`. Anything
/// outside that folder, malformed, or over a limit is refused.
pub fn load(root: &Path, kind: &str, name: &str) -> Option<Clip> {
    if !valid_name(kind) || !valid_name(name) {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let kind = root.join(kind).canonicalize().ok()?;
    if kind.parent()? != root {
        return None;
    }
    let folder = kind.join("animations").canonicalize().ok()?;
    if folder.parent()? != kind {
        return None;
    }
    let meta = bounded(&folder, &format!("{name}.json"), 2048)?;
    let png = bounded(&folder, &format!("{name}.png"), MAX_BYTES)?;
    decode(&meta, &png)
}

fn decode(meta: &[u8], png: &[u8]) -> Option<Clip> {
    let Manifest { width, height, anchor, frame_ms } = serde_json::from_slice(meta).ok()?;
    let sized = (19..=96).contains(&width) && (15..=48).contains(&height);
    if !sized || anchor[0] > width - 19 || anchor[1] > height - 15 || !(32..=250).contains(&frame_ms) {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    let info = decoder.read_header_info().ok()?;
    let sheet_height = info.height as usize;
    let frames = sheet_height / height;
    let whole_frames = info.width as usize == width && sheet_height.is_multiple_of(height);
    if !whole_frames || !(1..=MAX_FRAMES).contains(&frames) || frames as u64 * frame_ms > MAX_LENGTH_MS || info.animation_control.is_some() {
        return None;
    }
    let (pixels, _, _) = crate::cat_native::decode_rgba(png)?;
    Some(Clip { pixels, width, height, anchor, frame_ms, frames })
}

impl Clip {
    /// The frame to show `age` after it started, or `None` once it has finished.
    pub fn frame(&self, age: Duration) -> Option<usize> {
        let frame = age.as_millis() / self.frame_ms as u128;
        (frame < self.frames as u128).then_some(frame as usize)
    }

    /// One frame's pixels.
    pub fn pixels_of(&self, frame: usize) -> &[[u8; 4]] {
        let size = self.width * self.height;
        &self.pixels[frame * size..(frame + 1) * size]
    }

    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.frame_ms * self.frames as u64)
    }

    /// Start on desktop Luna's own sprite. Mirror or nudge the strip to keep
    /// the whole effect visible at a screen edge or beside an attached panel.
    pub fn place(&self, at: (i32, i32), scale: i32, left: bool, area: Area,
        panel: Option<(f64, f64, f64, f64)>) -> Placement {
        let scale = scale.min((area.w / self.width as f64).floor() as i32)
            .min((area.h / self.height as f64).floor() as i32).max(1);
        let (w, h) = (self.width as i32 * scale, self.height as i32 * scale);
        let (lo_x, lo_y) = (area.x.ceil() as i32, area.y.ceil() as i32);
        let hi_x = ((area.x + area.w).floor() as i32 - w).max(lo_x);
        let hi_y = ((area.y + area.h).floor() as i32 - h).max(lo_y);
        let mut best = None;
        for mirrored in [left, !left] {
            let anchor_x = if mirrored { self.width - self.anchor[0] - SPRITE_W } else { self.anchor[0] };
            let x0 = at.0 - anchor_x as i32 * scale;
            let y0 = at.1 - self.anchor[1] as i32 * scale;
            let (mut xs, mut ys) = ([x0; 3], [y0; 3]);
            if let Some((px, py, pw, ph)) = panel {
                xs[1] = px.floor() as i32 - w;
                xs[2] = (px + pw).ceil() as i32;
                ys[1] = py.floor() as i32 - h;
                ys[2] = (py + ph).ceil() as i32;
            }
            for x in xs {
                for y in ys {
                    let (x, y) = (x.clamp(lo_x, hi_x), y.clamp(lo_y, hi_y));
                    let overlap = panel.is_some_and(|(px, py, pw, ph)| {
                        (x + w) as f64 > px && (x as f64) < px + pw
                            && (y + h) as f64 > py && (y as f64) < py + ph
                    });
                    let distance = x.abs_diff(x0) as u64 + y.abs_diff(y0) as u64;
                    let cost = (overlap, distance);
                    if best.as_ref().is_none_or(|(old, _)| cost < *old) {
                        best = Some((cost, Placement { x, y, scale, mirrored }));
                    }
                }
            }
        }
        best.expect("both orientations have a clamped candidate").1
    }

    pub fn body(&self, spot: Placement) -> (i32, i32, i32, i32) {
        let ax = if spot.mirrored { self.width - self.anchor[0] - SPRITE_W } else { self.anchor[0] };
        let k = spot.scale;
        (spot.x + ax as i32 * k, spot.y + self.anchor[1] as i32 * k, SPRITE_W as i32 * k, SPRITE_H as i32 * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&vec![0; (w * h * 4) as usize]).unwrap();
        bytes
    }

    #[test]
    fn validates_strip_and_timing() {
        let meta = br#"{"width":19,"height":15,"anchor":[0,0],"frame_ms":50}"#;
        let clip = decode(meta, &sheet(19, 30)).unwrap();
        assert_eq!(clip.frame(Duration::from_millis(49)), Some(0));
        assert_eq!(clip.frame(Duration::from_millis(50)), Some(1));
        assert_eq!(clip.frame(Duration::from_millis(100)), None);
        assert_eq!(clip.pixels_of(1).len(), 19 * 15);
        assert!(decode(meta, &sheet(19, 31)).is_none());
        assert!(decode(meta, &sheet(19, 15 * 49)).is_none());
        assert!(decode(br#"{"width":19,"height":15,"anchor":[1,0],"frame_ms":50}"#, &sheet(19, 15)).is_none());
        assert!(load(Path::new("."), "../outside", "goal").is_none());
    }

    #[test]
    fn a_widget_s_animation_is_read_from_its_folder_and_goes_with_it() {
        let root = std::env::temp_dir().join(format!("luna-animations-{}", std::process::id()));
        let folder = root.join("cheer").join("animations");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("wave.json"), br#"{"width":19,"height":15,"anchor":[0,0],"frame_ms":80}"#).unwrap();
        std::fs::write(folder.join("wave.png"), sheet(19, 45)).unwrap();
        let clip = load(&root, "cheer", "wave").expect("the widget's own animation loads");
        assert_eq!(clip.duration(), Duration::from_millis(240));
        // another widget can't name it, and a missing name is simply skipped
        assert!(load(&root, "other", "wave").is_none());
        assert!(load(&root, "cheer", "missing").is_none());
        // deleting the widget's folder (or updating it without the file) removes it
        std::fs::remove_dir_all(root.join("cheer")).unwrap();
        assert!(load(&root, "cheer", "wave").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_the_desktop_sprite_visible_at_edges_and_beside_panels() {
        let meta = br#"{"width":56,"height":18,"anchor":[0,3],"frame_ms":65}"#;
        let clip = decode(meta, &sheet(56, 54)).unwrap();
        let area = Area { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
        let spot = clip.place((380, 300), 3, false, area, None);
        assert_eq!(clip.body(spot), (380, 300, 57, 45));
        let panel = Some((550.0, 100.0, 250.0, 440.0));
        let edge = clip.place((730, 555), 3, false, area, panel);
        assert!(edge.mirrored);
        assert_eq!(clip.body(edge), (730, 555, 57, 45));
        let near_top = clip.place((0, 0), 3, false, area, Some((0.0,54.0,250.0,450.0)));
        assert_eq!(near_top.y, 0);
        assert!(near_top.x >= 0);
        assert_eq!(clip.duration(), Duration::from_millis(195));
        assert_eq!(clip.frame(clip.duration()), None);
    }
}
