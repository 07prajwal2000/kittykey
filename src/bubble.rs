//! The typed-text bubble: a second layered window that tracks the character.
//!
//! Privacy: the text lives in `logic::Text` and in the bubble's pixels, both wiped.

use crate::{TIMER_SCROLL, TIMER_TEXT, art, logic, wide};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GdiFlush};
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "KittyKeyBubble";
// logical px at Medium (a 128 px character); they all scale with the character
const WIDTH: i32 = 232;
const HEIGHT: i32 = 44;
const PAD: i32 = 18;
const FONT_PX: f32 = 22.0;
const BORDER: f32 = 3.0;
const FRAME_MS: u32 = 15;
const FILL: u32 = 0xFFFF_FAF2;
/// Border colour: the character's keyboard.
const RIMS: [u32; logic::CHARACTERS as usize] =
    [0x3F86C9, 0xD65560, 0xC9609A, 0x549F4C, 0xD99420, 0x7A60C4, 0x2F9BA8, 0x4D475F];

/// Bubble pixels per unit above, for a character `size` pixels wide.
fn scale(size: i32) -> f32 {
    size as f32 / logic::SIZES[logic::MEDIUM as usize] as f32
}

pub struct Bubble {
    hwnd: Cell<HWND>,
    text: RefCell<logic::Text>,
    offset: Cell<f32>,
    foreground: Cell<HWND>,
}

impl Bubble {
    pub const fn new() -> Self {
        Bubble {
            hwnd: Cell::new(null_mut()),
            text: RefCell::new(logic::Text::new()),
            offset: Cell::new(0.0),
            foreground: Cell::new(null_mut()),
        }
    }

    /// The window is owned by the character's, so it stays just above it.
    pub unsafe fn create(&self, instance: HINSTANCE, owner: HWND) -> bool {
        unsafe {
            let class = wide(CLASS);
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return false;
            }
            self.hwnd.set(CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                owner,
                null_mut(),
                instance,
                null(),
            ));
            !self.hwnd.get().is_null()
        }
    }

    /// Wipe the text and hide.
    pub unsafe fn clear(&self, owner: HWND) {
        self.text.borrow_mut().clear();
        self.offset.set(0.0);
        unsafe {
            KillTimer(owner, TIMER_TEXT);
            KillTimer(owner, TIMER_SCROLL);
            if IsWindowVisible(self.hwnd.get()) != 0 {
                // hiding keeps the window's surface, so overwrite the old text pixels first
                let (blank, _) = art::dib(1, 1);
                if !blank.is_null() {
                    art::present(self.hwnd.get(), blank, 1, 1, None);
                    DeleteObject(blank);
                }
                ShowWindow(self.hwnd.get(), SW_HIDE);
            }
        }
    }

    /// One key-down (repeats included) while the feature is on and the character visible.
    pub unsafe fn key(&self, owner: HWND, vk: u16, scan: u16, keys: &logic::Keys) {
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground != self.foreground.replace(foreground) {
                self.clear(owner);
            }
            if matches!(vk, VK_RETURN | VK_TAB | VK_ESCAPE) {
                self.clear(owner);
                return;
            }
            let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(0, &mut gui) == 0 {
                gui.hwndFocus = null_mut();
            }
            let focus = if gui.hwndFocus.is_null() { foreground } else { gui.hwndFocus };
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(focus, &mut pid);
            // our own dialog, or a password box
            if pid == std::process::id() || is_password(gui.hwndFocus) {
                self.clear(owner);
                return;
            }

            // Modifiers come from our held state, which is in step with the event stream.
            let held = |scan, e0| keys.is_held(scan, e0);
            let alt_gr = held(0x38, true);
            let combo = held(0x1D, false) || held(0x1D, true) || held(0x38, false);
            if held(0x5B, true) || held(0x5C, true) || (combo && !alt_gr) {
                return;
            }
            if vk == VK_BACK {
                self.text.borrow_mut().backspace();
            } else if !self.translate(vk, scan, thread, held(0x2A, false) || held(0x36, false), alt_gr) {
                // nothing added, but any key keeps the bubble alive
                if !self.text.borrow().chars().is_empty() {
                    SetTimer(owner, TIMER_TEXT, logic::TEXT_IDLE_MS, None);
                }
                return;
            }
            if self.text.borrow().chars().is_empty() {
                self.clear(owner);
                return;
            }
            SetTimer(owner, TIMER_TEXT, logic::TEXT_IDLE_MS, None);
            self.scroll(owner);
        }
    }

    /// Append what `vk` types in the layout of `thread`. False if it types nothing.
    unsafe fn translate(&self, vk: u16, scan: u16, thread: u32, shift: bool, alt_gr: bool) -> bool {
        unsafe {
            let mut state = [0u8; 256];
            let mut down = |vk: u16| state[usize::from(vk)] = 0x80;
            if shift {
                down(VK_SHIFT);
            }
            if alt_gr {
                for vk in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
                    down(vk);
                }
            }
            // GetKeyState(0) first: refreshes the toggle state of a thread that never has focus
            GetKeyState(0);
            state[usize::from(VK_CAPITAL)] = (GetKeyState(VK_CAPITAL.into()) & 1) as u8;

            let mut out = [0u16; 8];
            // flag 4: leave the kernel keyboard state (dead keys) alone
            let n = ToUnicodeEx(
                vk.into(),
                scan.into(),
                state.as_ptr(),
                out.as_mut_ptr(),
                out.len() as i32,
                4,
                GetKeyboardLayout(thread),
            );
            let mut added = false;
            // negative: a dead key, which shows nothing
            for c in char::decode_utf16(out[..n.clamp(0, 8) as usize].iter().copied()).flatten() {
                if !c.is_control() {
                    let dropped = self.push(c);
                    self.offset.set((self.offset.get() - dropped).max(0.0));
                    added = true;
                }
            }
            logic::wipe(&mut out);
            added
        }
    }

    /// Returns the width that left the front of a full buffer, to keep the slide smooth.
    unsafe fn push(&self, c: char) -> f32 {
        let mut text = self.text.borrow_mut();
        let first = text.chars().first().copied();
        if !text.push(c) {
            return 0.0;
        }
        let size = crate::character_size();
        first.map_or(0.0, |f| unsafe { Painter::new(size).map_or(0.0, |p| p.layout(&[f], |_, _, _| {})) })
    }

    /// Advance the marquee by one frame and keep the timer only while it is moving.
    pub unsafe fn scroll(&self, owner: HWND) {
        unsafe {
            if self.draw(owner, true) {
                SetTimer(owner, TIMER_SCROLL, FRAME_MS, None);
            } else {
                KillTimer(owner, TIMER_SCROLL);
            }
        }
    }

    /// Paint and position, sliding one step if `advance`. True while the text still has to slide.
    pub unsafe fn draw(&self, owner: HWND, advance: bool) -> bool {
        unsafe {
            let text = self.text.borrow();
            if text.chars().is_empty() {
                return false;
            }
            let Some(r) = crate::character_rect(owner) else { return false };
            let size = r.right - r.left;
            let px = |v: i32| (v as f32 * scale(size)).round() as i32;
            let Some(painter) = Painter::new(size) else { return false };
            let full = painter.layout(text.chars(), |_, _, _| {});
            let (w, h) = (px(WIDTH), px(HEIGHT));
            let view = (w - 2 * px(PAD)) as f32;
            let target = (full - view).max(0.0);
            let mut offset = self.offset.get().min(full);
            if advance {
                offset = logic::scroll_step(offset, target);
            }
            self.offset.set(offset);
            let (bitmap, bits) = art::dib(w, h);
            if bitmap.is_null() {
                return false;
            }
            painter.paint(bits, (w, h), px(PAD), &text, offset, RIMS[crate::character()]);
            let (x, y) = logic::bubble_pos((r.left, r.top), size, (w, h), crate::work_area(&r));
            art::present(self.hwnd.get(), bitmap, w, h, Some(POINT { x, y }));
            ShowWindow(self.hwnd.get(), SW_SHOWNA);
            GdiFlush();
            logic::wipe(std::slice::from_raw_parts_mut(bits, (w * h * 4) as usize));
            DeleteObject(bitmap);
            offset != target
        }
    }
}

/// One font at the bubble's size.
struct Face {
    font: *mut GpFont,
    /// top of the box to the baseline
    ascent: f32,
}

impl Face {
    unsafe fn new(family: *mut GpFontFamily, em: f32) -> Self {
        unsafe {
            let (mut font, mut ascent, mut units) = (null_mut(), 0, 0);
            if !family.is_null() {
                GdipCreateFont(family, em, FontStyleRegular, UnitPixel, &mut font);
                GdipGetCellAscent(family, FontStyleRegular, &mut ascent);
                GdipGetEmHeight(family, FontStyleRegular, &mut units);
            }
            Face { font, ascent: em * f32::from(ascent) / f32::from(units.max(1)) }
        }
    }
}

/// GDI+ font objects, made per paint: painting only happens while typing.
struct Painter {
    /// the embedded font, then system ones for what it lacks: text and emoji
    faces: [Face; 3],
    format: *mut GpStringFormat,
    px: f32,
}

impl Painter {
    unsafe fn new(size: i32) -> Option<Self> {
        unsafe {
            let px = scale(size);
            let em = FONT_PX * px;
            let [fallback, emoji] = ["Segoe UI", "Segoe UI Emoji"].map(|name| {
                let mut family = null_mut();
                GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family);
                let face = Face::new(family, em);
                GdipDeleteFontFamily(family);
                face
            });
            // a null font here makes `face` use the fallback for everything
            let ours = Face::new(art::fredoka(), em);
            let (mut typographic, mut format) = (null_mut(), null_mut());
            GdipStringFormatGetGenericTypographic(&mut typographic);
            GdipCloneStringFormat(typographic, &mut format);
            GdipSetStringFormatFlags(
                format,
                StringFormatFlagsNoWrap | StringFormatFlagsNoClip | StringFormatFlagsMeasureTrailingSpaces,
            );
            let p = Painter { faces: [ours, fallback, emoji], format, px };
            (!p.faces[1].font.is_null() && !p.format.is_null()).then_some(p)
        }
    }

    /// `first` is the first character of the piece; `fallback` if our font lacks it.
    fn face(&self, first: char, fallback: bool) -> &Face {
        let [ours, system, emoji] = &self.faces;
        match () {
            _ if ('\u{1F000}'..'\u{20000}').contains(&first) && !emoji.font.is_null() => emoji,
            _ if fallback || ours.font.is_null() => system,
            _ => ours,
        }
    }

    /// Walk the text piece by piece, giving `draw` each one with its x and face.
    /// Returns the total width.
    unsafe fn layout(&self, chars: &[char], mut draw: impl FnMut(usize, &[u16], (f32, &Face))) -> f32 {
        unsafe {
            // any graphics will do for measuring; use a 1x1 one
            let mut pixel = 0u32;
            let (mut bitmap, mut g) = (null_mut(), null_mut());
            let bits = (&raw mut pixel).cast();
            if GdipCreateBitmapFromScan0(1, 1, 4, art::PARGB32, bits, &mut bitmap) != Ok {
                return 0.0;
            }
            let mut x = 0.0;
            if GdipGetImageGraphicsContext(bitmap.cast(), &mut g) == Ok {
                GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
                let mut from = 0;
                while from < chars.len() {
                    let (end, fallback) = logic::segment(chars, from, |c| logic::has_glyph(art::FONT, c));
                    let face = self.face(chars[from], fallback);
                    let mut s = [0u16; logic::TEXT_MAX * 2];
                    let mut n = 0;
                    for c in &chars[from..end] {
                        n += c.encode_utf16(&mut s[n..]).len();
                    }
                    let (layout, mut size) = (RectF::default(), RectF::default());
                    GdipMeasureString(
                        g, s.as_ptr(), n as i32, face.font, &layout, self.format, &mut size,
                        null_mut(), null_mut(),
                    );
                    draw(from, &s[..n], (x, face));
                    x += size.Width;
                    logic::wipe(&mut s);
                    from = end;
                }
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(bitmap.cast());
            x
        }
    }

    /// A cream pill with a coloured rim and one colour per letter.
    unsafe fn paint(
        &self,
        bits: *mut u8,
        (w, h): (i32, i32),
        pad: i32,
        text: &logic::Text,
        offset: f32,
        rim: u32,
    ) {
        unsafe {
            let mut bitmap = null_mut();
            let mut g = null_mut();
            if GdipCreateBitmapFromScan0(w, h, w * 4, art::PARGB32, bits, &mut bitmap) != Ok {
                return;
            }
            if GdipGetImageGraphicsContext(bitmap.cast(), &mut g) == Ok {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);

                let line = BORDER * self.px;
                let (x, y) = (line / 2.0, line / 2.0);
                let (bw, d) = (w as f32 - line, h as f32 - line);
                let (mut path, mut fill, mut ink, mut pen) = (null_mut(), null_mut(), null_mut(), null_mut());
                GdipCreatePath(FillModeAlternate, &mut path);
                GdipAddPathArc(path, x, y, d, d, 90.0, 180.0);
                GdipAddPathArc(path, x + bw - d, y, d, d, 270.0, 180.0);
                GdipClosePathFigure(path);
                GdipCreateSolidFill(FILL, &mut fill);
                GdipCreateSolidFill(0, &mut ink);
                GdipCreatePen1(0xFF00_0000 | rim, line, UnitPixel, &mut pen);
                GdipFillPath(g, fill.cast(), path);
                GdipDrawPath(g, pen, path);

                GdipSetClipRectI(g, pad, 0, w - 2 * pad, h, CombineModeReplace);
                // centred while it fits, then sliding with the newest letters at the right
                let full = self.layout(text.chars(), |_, _, _| {});
                let view = (w - 2 * pad) as f32;
                let left = pad as f32 + if full <= view { (view - full) / 2.0 } else { -offset };
                // both fonts on one baseline, capitals roughly centred
                let baseline = h as f32 / 2.0 + FONT_PX * self.px * 0.36;
                self.layout(text.chars(), |i, s, (x, face)| {
                    GdipSetSolidFillColor(ink, 0xFF00_0000 | logic::HUES[usize::from(text.hues()[i])]);
                    let at = RectF { X: left + x, Y: baseline - face.ascent, Width: 0.0, Height: 0.0 };
                    GdipDrawString(g, s.as_ptr(), s.len() as i32, face.font, &at, self.format, ink.cast());
                });

                GdipDeletePen(pen);
                GdipDeleteBrush(ink.cast());
                GdipDeleteBrush(fill.cast());
                GdipDeletePath(path);
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(bitmap.cast());
        }
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteStringFormat(self.format);
            for face in &self.faces {
                GdipDeleteFont(face.font);
            }
        }
    }
}

/// Classic Edit controls with ES_PASSWORD only; browsers and custom controls cannot be detected.
unsafe fn is_password(focus: HWND) -> bool {
    unsafe {
        let mut name = [0u16; 64];
        let n = GetClassNameW(focus, name.as_mut_ptr(), name.len() as i32);
        String::from_utf16_lossy(&name[..n.max(0) as usize]).to_ascii_lowercase().contains("edit")
            && GetWindowLongW(focus, GWL_STYLE) & ES_PASSWORD != 0
    }
}

/// Dragging and right-clicking the bubble act on the character.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => HTCAPTION as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_NCLBUTTONDOWN | WM_NCRBUTTONUP => SendMessageW(GetWindow(hwnd, GW_OWNER), msg, wparam, lparam),
            WM_NCLBUTTONDBLCLK | WM_NCRBUTTONDOWN => 0,
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
