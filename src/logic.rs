//! Pure logic, no Win32. Unit-tested below.

pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
const BOTH: u8 = LEFT | RIGHT;

/// Shortest time a press stays on screen.
pub const FLASH_MS: u64 = 80;
/// With no key events at all for this long, held keys are assumed to have lost their key-up.
pub const STALE_MS: u64 = 10_000;

/// Which paw a set-1 scan code belongs to.
pub fn paw(scan: u16, e0: bool) -> Option<u8> {
    match (e0, scan) {
        (_, 0 | 0x80..) => None,
        (true, 0x2A | 0x36) => None, // fake shifts sent around PrintScreen / nav keys
        (true, 0x5B) => Some(LEFT),  // left Win
        (true, _) => Some(RIGHT),    // arrows, nav, right Ctrl/Alt/Win, numpad Enter and /
        (false, 0x39) => Some(BOTH), // space
        (
            false,
            0x01..=0x06 // Esc, 1-5
            | 0x0F..=0x14 // Tab, Q-T
            | 0x1D..=0x22 // left Ctrl, A-G
            | 0x29..=0x2A // backtick, left Shift
            | 0x2C..=0x30 // Z-B
            | 0x38 // left Alt
            | 0x3A..=0x40 // Caps, F1-F6
            | 0x56, // ISO key next to left Shift
        ) => Some(LEFT),
        (false, _) => Some(RIGHT),
    }
}

/// Held / not held per key, and nothing else about what was typed.
pub struct Keys {
    held: [bool; 512],
    /// Per paw: show as pressed until this time, so fast taps are visible.
    flash: [u64; 2],
    last_event: u64,
}

impl Keys {
    pub const fn new() -> Self {
        Keys { held: [false; 512], flash: [0; 2], last_event: 0 }
    }

    pub fn clear(&mut self) {
        *self = Keys::new();
    }

    pub fn event(&mut self, scan: u16, e0: bool, down: bool, now: u64) {
        let Some(p) = paw(scan, e0) else { return };
        self.expire(now);
        self.last_event = now;
        let held = &mut self.held[usize::from(scan) | usize::from(e0) << 8];
        if down && !*held {
            for (i, until) in self.flash.iter_mut().enumerate() {
                if p & (1 << i) != 0 {
                    *until = now + FLASH_MS;
                }
            }
        }
        *held = down;
    }

    pub fn is_held(&self, scan: u16, e0: bool) -> bool {
        self.held[usize::from(scan) | usize::from(e0) << 8]
    }

    fn expire(&mut self, now: u64) {
        if now.saturating_sub(self.last_event) >= STALE_MS {
            self.held = [false; 512];
        }
    }

    fn held_mask(&self) -> u8 {
        (0..512usize)
            .filter(|&i| self.held[i])
            .filter_map(|i| paw((i & 0xFF) as u16, i > 0xFF))
            .fold(0, |m, p| m | p)
    }

    /// Paw bitmask to draw at `now`.
    pub fn mask(&mut self, now: u64) -> u8 {
        self.expire(now);
        let mut m = self.held_mask();
        for (i, &until) in self.flash.iter().enumerate() {
            if now < until {
                m |= 1 << i;
            }
        }
        m
    }

    /// Milliseconds until `mask` could change without another key event.
    pub fn next_change(&self, now: u64) -> Option<u64> {
        let stale = (self.held_mask() != 0).then(|| self.last_event + STALE_MS);
        self.flash
            .iter()
            .copied()
            .chain(stale)
            .filter(|&t| t > now)
            .min()
            .map(|t| t - now)
    }
}

/// Dark-mode rim: #efe6fa, this many source pixels around the silhouette.
const RIM_BGR: [u32; 3] = [0xFA, 0xE6, 0xEF];
pub const RIM_RADIUS: f32 = 4.3;

/// Grey-scale dilation by a disk. Soft source edges stay soft.
pub fn dilate(alpha: &[u8], w: usize, h: usize, radius: f32) -> Vec<u8> {
    let r = radius as isize;
    let disk: Vec<(isize, isize)> = (-r..=r)
        .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| ((dx * dx + dy * dy) as f32) <= radius * radius)
        .collect();
    let mut out = vec![0; w * h];
    for (i, &a) in alpha.iter().enumerate().filter(|(_, a)| **a != 0) {
        for &(dx, dy) in &disk {
            let (x, y) = ((i % w) as isize + dx, (i / w) as isize + dy);
            if (0..w as isize).contains(&x) && (0..h as isize).contains(&y) {
                let o = &mut out[y as usize * w + x as usize];
                *o = a.max(*o);
            }
        }
    }
    out
}

/// Put the rim underneath a premultiplied BGRA image.
pub fn add_rim(pixels: &mut [u8], w: usize, h: usize, radius: f32) {
    let alpha: Vec<u8> = pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    for (p, rim) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(dilate(&alpha, w, h, radius)) {
        // how much of the rim shows through this pixel
        let under = u32::from(rim) * u32::from(255 - p[3]) / 255;
        for (c, colour) in p.iter_mut().zip(RIM_BGR) {
            *c = (u32::from(*c) + colour * under / 255).min(255) as u8;
        }
        p[3] = (u32::from(p[3]) + under).min(255) as u8;
    }
}

pub const FRAMES: usize = 7;
pub const BLINK: usize = 4;
const GLANCE: usize = 5;
const SIGNATURE: usize = 6;

/// Quiet time before the first idle animation, and before falling asleep.
pub const IDLE_MS: u64 = 4000;
pub const SLEEP_MS: u64 = 60_000;
/// One drift step of the sleeping "z" letters (under 5 per second).
const DOZE_MS: u64 = 220;
const ANIM_FRAME_MS: u64 = 33;

/// What to draw: a frame and how to transform it about its bottom centre.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub frame: usize,
    /// degrees
    pub angle: f32,
    pub sx: f32,
    pub sy: f32,
    /// upwards, as a fraction of the character size
    pub lift: f32,
    /// asleep, at this step of the drifting letters
    pub z: Option<u32>,
}

impl Pose {
    pub const fn still(frame: usize) -> Self {
        Pose { frame, angle: 0.0, sx: 1.0, sy: 1.0, lift: 0.0, z: None }
    }
}

/// Idle animations. The first three only swap frames, so they suit "animations off".
#[derive(Clone, Copy)]
enum Anim {
    Blink,
    Glance,
    Signature,
    Sway,
    Hop,
    Breathe,
}

const ANIMS: [Anim; 6] =
    [Anim::Blink, Anim::Glance, Anim::Signature, Anim::Sway, Anim::Hop, Anim::Breathe];

impl Anim {
    fn duration(self) -> u64 {
        match self {
            Anim::Blink => 500,
            Anim::Glance | Anim::Signature => 1200,
            Anim::Sway => 1400,
            Anim::Hop => 700,
            Anim::Breathe => 1500,
        }
    }

    fn pose(self, ms: u64) -> Pose {
        use std::f32::consts::PI;
        let t = ms as f32 / self.duration() as f32;
        let mut p = Pose::still(0);
        match self {
            // twice
            Anim::Blink if ms < 160 || (300..460).contains(&ms) => p.frame = BLINK,
            Anim::Blink => {}
            Anim::Glance => p.frame = GLANCE,
            Anim::Signature if (ms / 200).is_multiple_of(2) => p.frame = SIGNATURE,
            Anim::Signature => {}
            Anim::Sway => p.angle = 5.0 * (2.0 * PI * t).sin(),
            // crouch, jump, land
            Anim::Hop if !(0.2..0.8).contains(&t) => (p.sx, p.sy) = (1.05, 0.93),
            Anim::Hop => {
                p.lift = 0.07 * ((t - 0.2) / 0.6 * PI).sin();
                (p.sx, p.sy) = (0.97, 1.04);
            }
            Anim::Breathe => {
                let s = (PI * t).sin();
                (p.sx, p.sy) = (1.0 - 0.02 * s, 1.0 + 0.05 * s);
            }
        }
        p
    }
}

/// An index below `n` other than `prev`.
fn pick(prev: usize, n: usize, rnd: u64) -> usize {
    if prev < n {
        (prev + 1 + (rnd % (n as u64 - 1)) as usize) % n
    } else {
        (rnd % n as u64) as usize
    }
}

/// Resting, playing or asleep, as a function of the time since the last key.
pub struct Idle {
    since: u64,
    rest_until: u64,
    playing: Option<u64>,
    last: usize,
}

impl Idle {
    pub const fn new() -> Self {
        Idle { since: 0, rest_until: 0, playing: None, last: ANIMS.len() }
    }

    /// Any activity. Call `tick` again after `IDLE_MS`.
    pub fn wake(&mut self, now: u64) {
        self.since = now;
        self.rest_until = now + IDLE_MS;
        self.playing = None;
    }

    /// The pose for `now`, and in how many ms to ask again (never, if nothing will move).
    pub fn tick(&mut self, now: u64, rnd: u64, animations: bool) -> (Pose, Option<u64>) {
        let quiet = now.saturating_sub(self.since);
        if quiet >= SLEEP_MS {
            self.playing = None;
            let step = if animations { ((quiet - SLEEP_MS) / DOZE_MS % 12) as u32 } else { 4 };
            let pose = Pose { z: Some(step), ..Pose::still(BLINK) };
            return (pose, animations.then_some(DOZE_MS));
        }
        let to_sleep = SLEEP_MS - quiet;
        if let Some(start) = self.playing {
            let anim = ANIMS[self.last];
            if now - start < anim.duration() {
                return (anim.pose(now - start), Some(ANIM_FRAME_MS));
            }
            self.playing = None;
            self.rest_until = now + 3000 + rnd % 5001;
        } else if now >= self.rest_until {
            self.last = pick(self.last, if animations { ANIMS.len() } else { 3 }, rnd);
            self.playing = Some(now);
            return (ANIMS[self.last].pose(0), Some(ANIM_FRAME_MS));
        }
        (Pose::still(0), Some((self.rest_until - now).min(to_sleep)))
    }
}

/// Top-left that keeps a `size` square inside the work area (left, top, right, bottom).
pub fn clamp_pos(x: i32, y: i32, size: i32, work: (i32, i32, i32, i32)) -> (i32, i32) {
    let (l, t, r, b) = work;
    (x.min(r - size).max(l), y.min(b - size).max(t))
}

pub const TEXT_MAX: usize = 64;
/// The bubble is cleared this long after the last key.
pub const TEXT_IDLE_MS: u32 = 3000;

/// Letter colours, cycled (all pass 4.5:1 on the bubble fill).
pub const HUES: [u32; 7] =
    [0xD02C66, 0xC2410C, 0x8F5F00, 0x2F7A2C, 0x0B7285, 0x1C66B8, 0x7A3FC0];

/// The only typed text kept anywhere: the last `TEXT_MAX` characters, in memory.
pub struct Text {
    buf: [char; TEXT_MAX],
    /// index into `HUES`, fixed when the character is typed
    hue: [u8; TEXT_MAX],
    len: usize,
    next_hue: u8,
}

impl Text {
    pub const fn new() -> Self {
        Text { buf: ['\0'; TEXT_MAX], hue: [0; TEXT_MAX], len: 0, next_hue: 0 }
    }

    pub fn chars(&self) -> &[char] {
        &self.buf[..self.len]
    }

    pub fn hues(&self) -> &[u8] {
        &self.hue[..self.len]
    }

    /// True if the oldest character was dropped to make room.
    pub fn push(&mut self, c: char) -> bool {
        let full = self.len == TEXT_MAX;
        if full {
            self.buf.copy_within(1.., 0);
            self.hue.copy_within(1.., 0);
            self.len -= 1;
        }
        self.buf[self.len] = c;
        self.hue[self.len] = self.next_hue;
        self.len += 1;
        // spaces do not use up a colour
        if !c.is_whitespace() {
            self.next_hue = (self.next_hue + 1) % HUES.len() as u8;
        }
        full
    }

    pub fn backspace(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            // retyping gets the same colour again
            self.next_hue = self.hue[self.len];
            wipe(&mut self.buf[self.len..=self.len]);
            wipe(&mut self.hue[self.len..=self.len]);
        }
    }

    pub fn clear(&mut self) {
        wipe(&mut self.buf);
        wipe(&mut self.hue);
        self.len = 0;
        self.next_hue = 0;
    }
}

/// Does a TrueType font map `c`? Reads the BMP (format 4) table; anything else is "no".
pub fn has_glyph(font: &[u8], c: char) -> bool {
    glyph(font, c).is_some_and(|g| g != 0)
}

fn glyph(font: &[u8], c: char) -> Option<u16> {
    let u16_at = |i: usize| Some(u16::from_be_bytes(font.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_be_bytes(font.get(i..i + 4)?.try_into().ok()?) as usize);
    let c = u16::try_from(u32::from(c)).ok()?;
    let tables = usize::from(u16_at(4)?);
    let cmap = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|&e| font.get(e..e + 4) == Some(b"cmap"))?;
    let cmap = u32_at(cmap + 8)?;
    let sub = (0..usize::from(u16_at(cmap + 2)?))
        .filter_map(|i| Some(cmap + u32_at(cmap + 8 + 8 * i)?))
        .find(|&s| u16_at(s) == Some(4))?;
    let segs = usize::from(u16_at(sub + 6)?); // twice the segment count
    let (ends, starts) = (sub + 14, sub + 16 + segs);
    let (deltas, ranges) = (starts + segs, starts + 2 * segs);
    for i in (0..segs).step_by(2) {
        if u16_at(ends + i)? < c {
            continue;
        }
        let start = u16_at(starts + i)?;
        if c < start {
            return Some(0);
        }
        let (delta, range) = (u16_at(deltas + i)?, usize::from(u16_at(ranges + i)?));
        if range == 0 {
            return Some(c.wrapping_add(delta));
        }
        let g = u16_at(ranges + i + range + 2 * usize::from(c - start))?;
        return Some(if g == 0 { 0 } else { g.wrapping_add(delta) });
    }
    None
}

/// Scripts whose letters join or reorder, so they must be drawn together.
fn shapes(c: char) -> bool {
    matches!(u32::from(c), 0x0300..=0x036F | 0x0590..=0x109F | 0x1780..=0x17FF | 0x200C..=0x200F)
}

/// End of the piece starting at `from` that is drawn in one go, and whether it needs the
/// fallback font. Usually one letter; a whole run for shaping scripts.
pub fn segment(chars: &[char], from: usize, in_font: impl Fn(char) -> bool) -> (usize, bool) {
    let fallback = !in_font(chars[from]);
    let mut end = from + 1;
    while end < chars.len() && shapes(chars[end]) && !in_font(chars[end]) == fallback {
        end += 1;
    }
    (end, fallback)
}

/// Overwrite in a way the optimiser may not drop.
pub fn wipe<T: Copy + Default>(data: &mut [T]) {
    for x in data {
        // SAFETY: a valid, aligned, exclusive reference
        unsafe { std::ptr::write_volatile(x, T::default()) };
    }
}

/// Next scroll offset on the way to `target`, both in pixels.
pub fn scroll_step(offset: f32, target: f32) -> f32 {
    let d = target - offset;
    if d.abs() <= 1.0 {
        return target;
    }
    offset + (d * 0.25).abs().max(1.0).copysign(d)
}

/// Bubble top-left: centred above the character, below it if there is no room above.
pub fn bubble_pos(
    (cx, cy): (i32, i32),
    size: i32,
    (w, h): (i32, i32),
    work: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (l, t, r, _) = work;
    let x = (cx + (size - w) / 2).min(r - w).max(l);
    let y = if cy - h >= t { cy - h } else { cy + size };
    (x, y)
}

/// Logical character size for Small / Medium / Large. Everything else scales with it.
pub const SIZES: [i32; 3] = [88, 128, 176];
pub const MEDIUM: u32 = 1;

/// The character's size in physical pixels: the one scale value.
pub fn char_px(size: u32, dpi: u32) -> i32 {
    SIZES[size as usize] * dpi.max(96) as i32 / 96
}

/// Transparent room the idle animations need: (each side, above, below).
pub fn margins(size: i32) -> (i32, i32, i32) {
    let part = |percent: i32| (size * percent + 99) / 100;
    (part(9), part(11), part(5))
}

/// Top-left after resizing from `old` to `new`, keeping the bottom centre where it was.
pub fn anchored((x, y): (i32, i32), old: i32, new: i32) -> (i32, i32) {
    (x + old / 2 - new / 2, y + old - new)
}

pub const CHARACTERS: u32 = 7;
/// Hotkey in HKM_GETHOTKEY form: virtual key | HOTKEYF_* << 8. Ctrl+Alt+K.
pub const DEFAULT_HOTKEY: u16 = 0x4B | (2 | 4) << 8;

pub fn valid_hotkey(h: u32) -> bool {
    let (vk, flags) = (h & 0xFF, h >> 8);
    // shift/ctrl/alt (1|2|4) required, extended (8) allowed; vk must not itself be a modifier
    flags <= 0xF
        && flags & 7 != 0
        && (0x08..=0xFE).contains(&vk)
        && !matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub pos: Option<(i32, i32)>,
    pub character: u32,
    pub visible: bool,
    pub hotkey: u16,
    pub hotkey_enabled: bool,
    pub show_text: bool,
    /// index into `SIZES`
    pub size: u32,
}

impl Settings {
    /// `get` reads one stored number; anything missing or out of range falls back.
    pub fn load(get: impl Fn(&str) -> Option<u32>) -> Self {
        let coord = |name| get(name).map(|v| v as i32).filter(|v| (-100_000..=100_000).contains(v));
        let flag = |name| !matches!(get(name), Some(0));
        Settings {
            pos: coord("x").zip(coord("y")),
            character: get("character").filter(|&c| c < CHARACTERS).unwrap_or(0),
            visible: flag("visible"),
            hotkey: get("hotkey").filter(|&h| valid_hotkey(h)).map_or(DEFAULT_HOTKEY, |h| h as u16),
            hotkey_enabled: flag("hotkeyEnabled"),
            show_text: flag("showText"),
            size: get("size").filter(|&s| (s as usize) < SIZES.len()).unwrap_or(MEDIUM),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_codes() {
        for (scan, e0, want) in [
            (0x10, false, Some(LEFT)),  // Q
            (0x30, false, Some(LEFT)),  // B
            (0x15, false, Some(RIGHT)), // Y
            (0x31, false, Some(RIGHT)), // N
            (0x06, false, Some(LEFT)),  // 5
            (0x07, false, Some(RIGHT)), // 6
            (0x39, false, Some(BOTH)),
            (0x48, true, Some(RIGHT)),  // up arrow
            (0x4F, false, Some(RIGHT)), // numpad 1
            (0x1D, true, Some(RIGHT)),  // right Ctrl
            (0x5B, true, Some(LEFT)),
            (0x2A, true, None),
            (0, false, None),
            (0xFF, false, None),
        ] {
            assert_eq!(paw(scan, e0), want, "scan {scan:#x} e0 {e0}");
        }
    }

    #[test]
    fn held_keys_and_repeat() {
        let mut k = Keys::new();
        k.event(0x10, false, true, 1000);
        k.event(0x10, false, false, 1010);
        assert_eq!(k.mask(1010), LEFT, "fast tap stays visible");
        assert_eq!(k.next_change(1010), Some(70));
        assert_eq!(k.mask(1080), 0);
        assert_eq!(k.next_change(1080), None);

        k.event(0x10, false, true, 2000);
        k.event(0x10, false, true, 2500); // auto-repeat: no new flash
        assert_eq!(k.flash[0], 2000 + FLASH_MS);
        k.event(0x15, false, true, 2600);
        assert_eq!(k.mask(3000), BOTH);
        k.event(0x10, false, false, 3000);
        assert_eq!(k.mask(3000), RIGHT, "release lifts only its paw");
    }

    #[test]
    fn missed_key_up_times_out() {
        let mut k = Keys::new();
        k.event(0x39, false, true, 1000);
        assert_eq!(k.next_change(2000), Some(STALE_MS - 1000));
        assert_eq!(k.mask(1000 + STALE_MS), 0);
        assert_eq!(k.next_change(1000 + STALE_MS), None);
    }

    #[test]
    fn text_buffer() {
        let mut t = Text::new();
        t.backspace();
        assert!(!t.push('a'));
        t.push('é');
        t.backspace();
        assert_eq!(t.chars(), ['a']);
        assert_eq!(t.buf[1], '\0', "backspace overwrites");
        for _ in 1..TEXT_MAX {
            assert!(!t.push('b'));
        }
        assert!(t.push('z'), "cap drops the oldest");
        assert_eq!(t.chars().len(), TEXT_MAX);
        assert_eq!((t.chars()[0], t.chars()[TEXT_MAX - 1]), ('b', 'z'));
        t.clear();
        assert!(t.chars().is_empty());
        assert_eq!(t.buf, ['\0'; TEXT_MAX], "clear overwrites");
    }

    #[test]
    fn letter_colours() {
        let mut t = Text::new();
        for c in "ab c".chars() {
            t.push(c);
        }
        assert_eq!(t.hues(), [0, 1, 2, 2], "the space uses up no colour");
        t.backspace();
        t.push('d');
        assert_eq!(t.hues(), [0, 1, 2, 2]);
        for _ in 4..=TEXT_MAX {
            t.push('x');
        }
        assert_eq!((t.chars()[0], t.hues()[0]), ('b', 1), "colour stays with its letter");
        t.clear();
        t.push('a');
        assert_eq!(t.hues(), [0]);
    }

    #[test]
    fn font_fallback() {
        let font = include_bytes!("../assets/font/Fredoka-SemiBold.ttf");
        for c in "aZ9 !é€".chars() {
            assert!(has_glyph(font, c), "{c}");
        }
        for c in "कя漢😀".chars() {
            assert!(!has_glyph(font, c), "{c}");
        }
        assert!(!has_glyph(b"junk", 'a'));
        let text: Vec<char> = "a नमस्ते".chars().collect();
        let in_font = |c| has_glyph(font, c);
        assert_eq!(segment(&text, 0, in_font), (1, false));
        assert_eq!(segment(&text, 2, in_font), (text.len(), true), "a Hindi word stays whole");
    }

    #[test]
    fn scrolling() {
        for (from, to) in [(0.0, 300.0), (300.0, 0.0), (10.0, 10.5)] {
            let mut x: f32 = from;
            for _ in 0..100 {
                let next = scroll_step(x, to);
                assert!((to - next).abs() <= (to - x).abs(), "never overshoots");
                x = next;
            }
            assert_eq!(x, to);
        }
    }

    #[test]
    fn bubble_placement() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(bubble_pos((500, 500), 128, (200, 30), work), (464, 470));
        assert_eq!(bubble_pos((500, 0), 128, (200, 30), work), (464, 128), "below at the top edge");
        assert_eq!(bubble_pos((1792, 912), 128, (200, 30), work), (1720, 882));
        assert_eq!(bubble_pos((0, 500), 128, (200, 30), work), (0, 470));
    }

    #[test]
    fn dilation() {
        // one solid and one half-covered pixel on a 7x5 grid
        let mut a = [0u8; 35];
        a[2 * 7 + 2] = 255;
        a[2 * 7 + 6] = 100;
        #[rustfmt::skip]
        let want = [
            0,   0,   0,   0,   0, 0,   0,
            0,   255, 255, 255, 0, 100, 100,
            0,   255, 255, 255, 0, 100, 100,
            0,   255, 255, 255, 0, 100, 100,
            0,   0,   0,   0,   0, 0,   0,
        ];
        // the edge column must not wrap round to the next row
        assert_eq!(dilate(&a, 7, 5, 1.5), want);
    }

    #[test]
    fn rim_goes_underneath() {
        let mut px = [0, 0, 0, 0, /* opaque */ 10, 20, 30, 255];
        add_rim(&mut px, 2, 1, 1.0);
        assert_eq!(px, [0xFA, 0xE6, 0xEF, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn picker_never_repeats() {
        for n in [3, ANIMS.len()] {
            for prev in 0..=ANIMS.len() {
                let got: std::collections::BTreeSet<usize> = (0..100).map(|r| pick(prev, n, r)).collect();
                let want = (0..n).filter(|&i| i != prev).collect();
                assert_eq!(got, want, "prev {prev} n {n}");
            }
        }
    }

    #[test]
    fn idle_to_asleep_to_awake() {
        for animations in [true, false] {
            let mut idle = Idle::new();
            idle.wake(1000);
            assert_eq!(idle.tick(1000, 0, animations), (Pose::still(0), Some(IDLE_MS)));
            let (mut now, mut rnd, mut played) = (1000 + IDLE_MS, 7u64, Vec::new());
            while now < 1000 + SLEEP_MS {
                rnd = rnd.wrapping_mul(6364136223846793005).wrapping_add(1);
                let starting = idle.playing.is_none();
                let (pose, next) = idle.tick(now, rnd >> 33, animations);
                if starting && idle.playing.is_some() {
                    played.push(idle.last);
                }
                if !animations {
                    assert_eq!(Pose::still(pose.frame), pose, "frames only");
                }
                now += next.expect("awake always has a next step");
            }
            assert!(played.len() > 3);
            assert!(played.windows(2).all(|w| w[0] != w[1]), "{played:?}");

            let (pose, next) = idle.tick(1000 + SLEEP_MS, 0, animations);
            assert_eq!((pose.frame, pose.z.is_some()), (BLINK, true));
            assert_eq!(next, animations.then_some(DOZE_MS));

            idle.wake(90_000);
            assert_eq!(idle.tick(90_000, 0, animations), (Pose::still(0), Some(IDLE_MS)));
        }
    }

    #[test]
    fn resizing_keeps_the_bottom_centre() {
        let work = (0, 0, 1920, 1040);
        let resize = |pos, old, new| {
            let (x, y) = anchored(pos, old, new);
            clamp_pos(x, y, new, work)
        };
        assert_eq!(resize((500, 500), 128, 176), (476, 452));
        assert_eq!(resize((476, 452), 176, 128), (500, 500), "and back");
        assert_eq!(resize((500, 500), 128, 88), (520, 540));
        assert_eq!(resize((1792, 912), 128, 176), (1744, 864), "bottom-right corner stays inside");
        assert_eq!(resize((0, 0), 128, 176), (0, 0), "top-left corner is clamped");
        assert_eq!((char_px(0, 96), char_px(1, 120), char_px(2, 192)), (88, 160, 352));
    }

    #[test]
    fn clamping() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(clamp_pos(100, 100, 128, work), (100, 100));
        assert_eq!(clamp_pos(5000, -50, 128, work), (1792, 0));
        assert_eq!(clamp_pos(-3000, 2000, 128, (-1280, 0, 0, 720)), (-1280, 592));
        assert_eq!(clamp_pos(50, 50, 128, (0, 0, 100, 100)), (0, 0), "area smaller than window");
    }

    #[test]
    fn settings() {
        let d = Settings::load(|_| None);
        assert_eq!(
            d,
            Settings {
                pos: None,
                character: 0,
                visible: true,
                hotkey: DEFAULT_HOTKEY,
                hotkey_enabled: true,
                show_text: true,
                size: MEDIUM
            }
        );
        assert_eq!(Settings::load(|_| Some(u32::MAX / 2)), d);
        let s = Settings::load(|n| match n {
            "x" => Some(-200i32 as u32),
            "y" => Some(30),
            "character" => Some(6),
            "visible" | "hotkeyEnabled" | "showText" => Some(0),
            "hotkey" => Some(0x0270),
            "size" => Some(2),
            _ => None,
        });
        assert_eq!(
            s,
            Settings {
                pos: Some((-200, 30)),
                character: 6,
                visible: false,
                hotkey: 0x0270,
                hotkey_enabled: false,
                show_text: false,
                size: 2
            }
        );
        for bad in [0x004B, 0x084B, 0x0200, 0x0211, 0x1_024B] {
            assert!(!valid_hotkey(bad), "{bad:#x}");
        }
    }
}
