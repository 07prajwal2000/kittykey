//! Embedded PNGs -> premultiplied DIBs of the current character at the current size.

use crate::logic::{FRAMES, Pose};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

macro_rules! frames {
    ($($id:literal),*) => {
        [$([
            include_bytes!(concat!("../assets/png/", $id, "_0.png")) as &[u8],
            include_bytes!(concat!("../assets/png/", $id, "_1.png")),
            include_bytes!(concat!("../assets/png/", $id, "_2.png")),
            include_bytes!(concat!("../assets/png/", $id, "_3.png")),
            include_bytes!(concat!("../assets/png/", $id, "_4.png")),
            include_bytes!(concat!("../assets/png/", $id, "_5.png")),
            include_bytes!(concat!("../assets/png/", $id, "_6.png")),
        ]),*]
    };
}

static ART: [[&[u8]; FRAMES]; crate::logic::CHARACTERS as usize] =
    frames!("kitty", "puppy", "bunny", "panda", "frog", "cyclops", "tentacle", "clawd");

pub unsafe fn startup() -> bool {
    unsafe {
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut token = 0;
        // never shut down: the process owns it until exit
        GdiplusStartup(&mut token, &input, null_mut()) == Ok
    }
}

/// Null entries mean that frame could not be made.
pub unsafe fn load(character: u32, size: i32, rim: bool) -> [HBITMAP; FRAMES] {
    ART[character as usize].map(|png| unsafe { render(png, size, rim) })
}

pub unsafe fn free(frames: [HBITMAP; FRAMES]) {
    for f in frames {
        if !f.is_null() {
            unsafe { DeleteObject(f) };
        }
    }
}

/// Top-down 32bpp DIB and its pixels, or nulls.
pub unsafe fn dib(w: i32, h: i32) -> (HBITMAP, *mut u8) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = null_mut();
    let bitmap = unsafe { CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    (bitmap, bits.cast())
}

/// Show `bitmap` on a layered window, moving it if `pos` is given.
pub unsafe fn present(hwnd: HWND, bitmap: HBITMAP, w: i32, h: i32, pos: Option<POINT>) {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return;
        }
        let old = SelectObject(dc, bitmap);
        let size = SIZE { cx: w, cy: h };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let at = pos.as_ref().map_or(null(), |p| p as *const POINT);
        UpdateLayeredWindow(hwnd, null_mut(), at, &size, dc, &origin, 0, &blend, ULW_ALPHA);
        SelectObject(dc, old);
        DeleteDC(dc);
    }
}

pub static FONT: &[u8] = include_bytes!("../assets/font/Fredoka-SemiBold.ttf");

thread_local! {
    static FAMILY: *mut GpFontFamily = unsafe { load_family() };
}

/// The embedded font, or null if GDI+ would not take it. Needs `startup` first.
pub fn fredoka() -> *mut GpFontFamily {
    FAMILY.with(|f| *f)
}

/// The collection lives as long as the process, as do the bytes it reads.
unsafe fn load_family() -> *mut GpFontFamily {
    unsafe {
        let (mut fonts, mut family, mut found) = (null_mut(), null_mut(), 0);
        if GdipNewPrivateFontCollection(&mut fonts) == Ok
            && GdipPrivateAddMemoryFont(fonts, FONT.as_ptr().cast(), FONT.len() as i32) == Ok
        {
            GdipGetFontCollectionFamilyList(fonts, 1, &mut family, &mut found);
        }
        if found == 1 { family } else { null_mut() }
    }
}

pub const PARGB32: i32 = 0x000E_200B; // PixelFormat32bppPARGB

unsafe fn render(png: &[u8], size: i32, rim: bool) -> HBITMAP {
    unsafe {
        let stream = SHCreateMemStream(png.as_ptr(), png.len() as u32);
        if stream.is_null() {
            return null_mut();
        }
        let mut src: *mut GpBitmap = null_mut();
        let mut dib: HBITMAP = null_mut();
        if GdipCreateBitmapFromStream(stream, &mut src) == Ok {
            let (bitmap, bits) = self::dib(size, size);
            dib = bitmap;
            let ok = !dib.is_null()
                && match rim.then(|| with_rim(src)).flatten() {
                    Some(rimmed) => {
                        let ok = scale(rimmed.bitmap.cast(), bits, size);
                        GdipDisposeImage(rimmed.bitmap.cast());
                        ok
                    }
                    None => scale(src.cast(), bits, size),
                };
            if !dib.is_null() && !ok {
                DeleteObject(dib);
                dib = null_mut();
            }
            GdipDisposeImage(src.cast());
        }
        // IUnknown::Release is the third vtable slot
        let vtbl = *(stream as *const *const usize);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        release(stream);
        dib
    }
}

/// Draw a loaded frame, transformed, into a `canvas` that has `margins` around the character.
pub unsafe fn compose(canvas: *mut u8, frame: HBITMAP, size: i32, pose: &Pose) {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(frame, size_of::<BITMAP>() as i32, (&raw mut info).cast()) == 0 {
            return;
        }
        let (side, top, bottom) = crate::logic::margins(size);
        let (w, h) = (size + 2 * side, size + top + bottom);
        let (mut src, mut dst, mut g) = (null_mut(), null_mut(), null_mut());
        GdipCreateBitmapFromScan0(size, size, size * 4, PARGB32, info.bmBits.cast(), &mut src);
        GdipCreateBitmapFromScan0(w, h, w * 4, PARGB32, canvas, &mut dst);
        if !src.is_null() && !dst.is_null() && GdipGetImageGraphicsContext(dst.cast(), &mut g) == Ok {
            GdipGraphicsClear(g, 0);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBilinear);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            // origin at the character's bottom centre
            let s = size as f32;
            let base = (side as f32 + s / 2.0, (top + size) as f32 - pose.lift * s);
            GdipTranslateWorldTransform(g, base.0, base.1, MatrixOrderPrepend);
            GdipRotateWorldTransform(g, pose.angle, MatrixOrderPrepend);
            GdipScaleWorldTransform(g, pose.sx, pose.sy, MatrixOrderPrepend);
            GdipDrawImageRectI(g, src.cast(), -size / 2, -size, size, size);
            if let Some(step) = pose.z {
                GdipResetWorldTransform(g);
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                sleep_letters(g, s, (side as f32, top as f32), step);
            }
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(dst.cast());
        GdipDisposeImage(src.cast());
    }
}

/// Two "z"s rising by the top right corner, light with a dark edge to read on any desktop.
unsafe fn sleep_letters(g: *mut GpGraphics, size: f32, (left, top): (f32, f32), step: u32) {
    let z = [u16::from(b'z'), 0];
    for half in [0, 6] {
        let t = ((step + half) % 12) as f32 / 12.0;
        let em = size * (0.15 + 0.07 * t);
        let at = RectF {
            X: left + size * (0.74 + 0.11 * t),
            Y: top + size * (0.13 - 0.2 * t),
            Width: 0.0,
            Height: 0.0,
        };
        unsafe {
            let (mut path, mut pen, mut fill) = (null_mut(), null_mut(), null_mut());
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipCreatePen1(0xFF4A_3B55, size * 0.03, UnitPixel, &mut pen);
            GdipCreateSolidFill(0xFFEF_E6FA, &mut fill);
            GdipAddPathString(path, z.as_ptr(), 1, fredoka(), FontStyleRegular, em, &at, null());
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPath(g, pen, path);
            GdipFillPath(g, fill.cast(), path);
            GdipDeleteBrush(fill.cast());
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }
}

/// A GDI+ bitmap and the pixels it borrows.
struct Rimmed {
    bitmap: *mut GpBitmap,
    _pixels: Vec<u8>,
}

/// The source frame at full size with the dark-mode rim under it.
unsafe fn with_rim(src: *mut GpBitmap) -> Option<Rimmed> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        GdipGetImageWidth(src.cast(), &mut w);
        GdipGetImageHeight(src.cast(), &mut h);
        let area = Rect { X: 0, Y: 0, Width: w as i32, Height: h as i32 };
        let mut data = BitmapData::default();
        if GdipBitmapLockBits(src, &area, ImageLockModeRead as u32, PARGB32, &mut data) != Ok {
            return None;
        }
        let (w, h) = (w as usize, h as usize);
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let row = data.Scan0.cast::<u8>().offset(y as isize * data.Stride as isize);
            pixels.extend_from_slice(std::slice::from_raw_parts(row, w * 4));
        }
        GdipBitmapUnlockBits(src, &mut data);
        crate::logic::add_rim(&mut pixels, w, h, crate::logic::RIM_RADIUS);
        let mut bitmap = null_mut();
        let status = GdipCreateBitmapFromScan0(
            w as i32, h as i32, w as i32 * 4, PARGB32, pixels.as_ptr(), &mut bitmap,
        );
        (status == Ok).then_some(Rimmed { bitmap, _pixels: pixels })
    }
}

unsafe fn scale(src: *mut GpImage, bits: *mut u8, size: i32) -> bool {
    unsafe {
        let (mut w, mut h) = (0, 0);
        GdipGetImageWidth(src, &mut w);
        GdipGetImageHeight(src, &mut h);
        let mut dst: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(size, size, size * 4, PARGB32, bits, &mut dst) != Ok {
            return false;
        }
        let mut g: *mut GpGraphics = null_mut();
        let mut ok = false;
        if GdipGetImageGraphicsContext(dst.cast(), &mut g) == Ok {
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
            // mirror at the edges so the filter does not fade them
            let mut attr: *mut GpImageAttributes = null_mut();
            GdipCreateImageAttributes(&mut attr);
            GdipSetImageAttributesWrapMode(attr, WrapModeTileFlipXY, 0, 0);
            ok = GdipDrawImageRectRectI(
                g, src, 0, 0, size, size, 0, 0, w as i32, h as i32, UnitPixel, attr, 0, null_mut(),
            ) == Ok;
            GdipDisposeImageAttributes(attr);
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(dst.cast());
        ok
    }
}
