//! KittyKey: a character on the desktop that types when you do.
//!
//! Privacy: nothing typed is ever written to disk, logged or sent. Memory holds which keys are
//! down and, while "Show typed text" is on, the last few letters for the bubble (see `bubble`).
#![windows_subsystem = "windows"]

mod art;
mod bubble;
mod logic;
mod reg;

use logic::Pose;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Performance::QueryPerformanceCounter;
use windows_sys::Win32::System::RemoteDesktop::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "KittyKeyWindow";
const MUTEX: &str = "KittyKeyMutex";
const NAMES: [&str; logic::CHARACTERS as usize] =
    ["Kitty", "Puppy", "Bunny", "Panda", "Frog", "Cyclops alien", "Tentacle alien"];

const WM_TRAY: u32 = WM_APP;
const WM_SHOWME: u32 = WM_APP + 1;
const NIN_KEYSELECT_: u32 = NIN_SELECT | 1;
const TIMER_PAWS: usize = 1;
const TIMER_IDLE: usize = 2;
const TIMER_TEXT: usize = 3;
const TIMER_SCROLL: usize = 4;
const HOTKEY_ID: i32 = 1;

const CMD_TOGGLE: usize = 1;
const CMD_SHORTCUT: usize = 2;
const CMD_AUTOSTART: usize = 3;
const CMD_QUIT: usize = 4;
const CMD_TEXT: usize = 5;
const CMD_CHARACTER: usize = 100;
const CMD_SIZE: usize = 200;
const SIZE_NAMES: [&str; logic::SIZES.len()] = ["Small", "Medium", "Large"];

const DIALOG: u16 = 100;
const DLG_ENABLE: i32 = 101;
const DLG_HOTKEY: i32 = 102;

/// UI-thread state. Cells, because Win32 re-enters the window procedure from many calls.
struct App {
    hwnd: Cell<HWND>,
    dialog: Cell<HWND>,
    frames: Cell<[HBITMAP; logic::FRAMES]>,
    /// the window's picture: the character plus room around it to move
    canvas: Cell<(HBITMAP, *mut u8)>,
    idle: RefCell<logic::Idle>,
    /// being dragged, or the menu is open
    held_still: Cell<bool>,
    locked: Cell<bool>,
    /// character size in pixels
    size: Cell<i32>,
    /// which of `logic::SIZES`
    size_choice: Cell<u32>,
    shown: Cell<Pose>,
    character: Cell<u32>,
    visible: Cell<bool>,
    hotkey: Cell<u16>,
    hotkey_enabled: Cell<bool>,
    taskbar_created: Cell<u32>,
    keys: RefCell<logic::Keys>,
    show_text: Cell<bool>,
    dark: Cell<bool>,
    bubble: bubble::Bubble,
}

thread_local! {
    static APP: App = const { App {
        hwnd: Cell::new(null_mut()),
        dialog: Cell::new(null_mut()),
        frames: Cell::new([null_mut(); logic::FRAMES]),
        canvas: Cell::new((null_mut(), null_mut())),
        idle: RefCell::new(logic::Idle::new()),
        held_still: Cell::new(false),
        locked: Cell::new(false),
        size: Cell::new(128),
        size_choice: Cell::new(logic::MEDIUM),
        shown: Cell::new(Pose::still(0)),
        character: Cell::new(0),
        visible: Cell::new(true),
        hotkey: Cell::new(logic::DEFAULT_HOTKEY),
        hotkey_enabled: Cell::new(true),
        taskbar_created: Cell::new(0),
        keys: RefCell::new(logic::Keys::new()),
        show_text: Cell::new(true),
        dark: Cell::new(false),
        bubble: bubble::Bubble::new(),
    } };
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn main() {
    unsafe {
        if std::env::args_os().skip(1).any(|a| a == "--quit") {
            std::process::exit(quit_other());
        }
        let mutex = CreateMutexW(null(), 0, wide(MUTEX).as_ptr());
        let err = GetLastError();
        if err == ERROR_ALREADY_EXISTS || (mutex.is_null() && err == ERROR_ACCESS_DENIED) {
            let other = find_other();
            if !other.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(other, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(other, WM_SHOWME, 0, 0);
            }
            return;
        }
        if !art::startup() || !APP.with(|a| create(a)) {
            std::process::exit(1);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The running instance's window, waiting briefly if it is still starting up.
unsafe fn find_other() -> HWND {
    unsafe {
        for _ in 0..40 {
            let w = FindWindowW(wide(CLASS).as_ptr(), null());
            if !w.is_null() {
                return w;
            }
            let m = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(MUTEX).as_ptr());
            if m.is_null() {
                break;
            }
            CloseHandle(m);
            Sleep(50);
        }
        null_mut()
    }
}

/// `--quit`: 0 once no instance is left, 1 if it could not be closed.
unsafe fn quit_other() -> i32 {
    unsafe {
        let w = find_other();
        if w.is_null() {
            return 0;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() || PostMessageW(w, WM_CLOSE, 0, 0) == 0 {
            return 1;
        }
        let done = WaitForSingleObject(process, 10_000) == WAIT_OBJECT_0;
        CloseHandle(process);
        i32::from(!done)
    }
}

unsafe fn create(app: &App) -> bool {
    unsafe {
        let s = logic::Settings::load(reg::get_u32);
        app.character.set(s.character);
        app.visible.set(s.visible);
        app.hotkey.set(s.hotkey);
        app.hotkey_enabled.set(s.hotkey_enabled);
        app.show_text.set(s.show_text);
        app.dark.set(reg::dark_mode());
        app.size_choice.set(s.size);
        app.taskbar_created.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));

        let instance = GetModuleHandleW(null());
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
        let (x, y) = s.pos.unwrap_or((0, 0));
        // hwnd is stored by WM_NCCREATE
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("KittyKey").as_ptr(),
            WS_POPUP,
            x,
            y,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return false;
        }

        if !app.bubble.create(instance, hwnd) {
            return false;
        }
        // both best effort: without them the bubble still clears on the next key or after 3 s
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        set_size(app, GetDpiForWindow(hwnd));
        let (x, y) = s.pos.unwrap_or_else(|| {
            // bottom-right of the primary work area
            let work = work_area(&RECT::default());
            (work.2 - app.size.get(), work.3 - app.size.get())
        });
        place(app, x, y);

        let keyboard = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        };
        if RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            return false;
        }

        add_tray(app);
        if app.hotkey_enabled.get() && !register_hotkey(app, app.hotkey.get()) {
            balloon(app, "The show/hide shortcut is used by another program. Pick another in Shortcut settings.");
        }
        set_visible(app, app.visible.get());
        true
    }
}

unsafe fn work_area(rect: &RECT) -> (i32, i32, i32, i32) {
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // an empty rect at 0,0 is on the primary monitor
        let monitor = MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST);
        let r = if GetMonitorInfoW(monitor, &mut mi) != 0 {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
        };
        (r.left, r.top, r.right, r.bottom)
    }
}

pub fn character() -> usize {
    APP.with(|app| app.character.get() as usize)
}

pub fn character_size() -> i32 {
    APP.with(|app| app.size.get())
}

/// Where the character (not its padded window) is on screen.
///
/// # Safety
/// Call on the UI thread.
pub unsafe fn character_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return None;
    }
    let size = character_size();
    let (side, top, _) = logic::margins(size);
    let (left, top) = (r.left + side, r.top + top);
    Some(RECT { left, top, right: left + size, bottom: top + size })
}

/// Save where the character is.
unsafe fn save_position(hwnd: HWND) {
    if let Some(r) = unsafe { character_rect(hwnd) } {
        reg::set_u32("x", r.left as u32);
        reg::set_u32("y", r.top as u32);
    }
}

/// Put the character at (x, y), pulled into the nearest monitor's work area, and redraw.
unsafe fn place(app: &App, x: i32, y: i32) {
    unsafe {
        let size = app.size.get();
        let rect = RECT { left: x, top: y, right: x + size, bottom: y + size };
        let (x, y) = logic::clamp_pos(x, y, size, work_area(&rect));
        let (side, top, _) = logic::margins(size);
        let (x, y) = (x - side, y - top);
        // may send WM_DPICHANGED, which changes the size
        SetWindowPos(app.hwnd.get(), null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        draw(app, app.shown.get());
    }
}

unsafe fn reclamp(app: &App) {
    unsafe {
        if let Some(r) = character_rect(app.hwnd.get()) {
            place(app, r.left, r.top);
        }
    }
}

/// Window (and canvas) size: the character plus its margins.
fn window_size(size: i32) -> (i32, i32) {
    let (side, top, bottom) = logic::margins(size);
    (size + 2 * side, size + top + bottom)
}

unsafe fn set_size(app: &App, dpi: u32) {
    unsafe {
        let size = logic::char_px(app.size_choice.get(), dpi);
        app.size.set(size);
        let (w, h) = window_size(size);
        let (old, _) = app.canvas.replace(art::dib(w, h));
        if !old.is_null() {
            DeleteObject(old);
        }
        reload(app);
    }
}

/// A new choice from the menu: resize around the bottom centre, then keep it on screen.
unsafe fn resize(app: &App, choice: u32) {
    unsafe {
        let hwnd = app.hwnd.get();
        let Some(r) = character_rect(hwnd) else { return };
        let old = app.size.get();
        app.size_choice.set(choice);
        reg::set_u32("size", choice);
        set_size(app, GetDpiForWindow(hwnd));
        let (x, y) = logic::anchored((r.left, r.top), old, app.size.get());
        place(app, x, y);
        save_position(hwnd);
        app.bubble.draw(hwnd, false);
    }
}

unsafe fn reload(app: &App) {
    unsafe {
        art::free(app.frames.replace(art::load(app.character.get(), app.size.get(), app.dark.get())));
        draw(app, app.shown.get());
    }
}

unsafe fn draw(app: &App, pose: Pose) {
    unsafe {
        app.shown.set(pose);
        let frame = app.frames.get()[pose.frame];
        let (canvas, bits) = app.canvas.get();
        if frame.is_null() || canvas.is_null() {
            return;
        }
        let size = app.size.get();
        GdiFlush();
        art::compose(bits, frame, size, &pose);
        let (w, h) = window_size(size);
        art::present(app.hwnd.get(), canvas, w, h, None);
    }
}

/// Draw the current paws and arm the timer for the next change, if there is one.
unsafe fn update_paws(app: &App) {
    unsafe {
        let now = GetTickCount64();
        let (mask, next) = {
            let mut keys = app.keys.borrow_mut();
            (usize::from(keys.mask(now)), keys.next_change(now))
        };
        if Pose::still(mask) != app.shown.get() {
            draw(app, Pose::still(mask));
        }
        match next {
            Some(ms) => SetTimer(app.hwnd.get(), TIMER_PAWS, ms as u32, None),
            None => KillTimer(app.hwnd.get(), TIMER_PAWS) as usize,
        };
    }
}

/// Start the quiet period over. No idle timer at all while hidden, locked or held still.
unsafe fn wake(app: &App) {
    unsafe {
        app.idle.borrow_mut().wake(GetTickCount64());
        if app.visible.get() && !app.locked.get() && !app.held_still.get() {
            SetTimer(app.hwnd.get(), TIMER_IDLE, logic::IDLE_MS as u32, None);
        } else {
            KillTimer(app.hwnd.get(), TIMER_IDLE);
        }
    }
}

unsafe fn hold_still(app: &App, hold: bool) {
    unsafe {
        app.held_still.set(hold);
        wake(app);
        update_paws(app);
    }
}

unsafe fn idle_tick(app: &App) {
    unsafe {
        let now = GetTickCount64();
        // a key still held down is not idling
        if app.keys.borrow_mut().mask(now) != 0 {
            return wake(app);
        }
        let mut animations: i32 = 1;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animations).cast(), 0);
        // weak randomness is plenty: the clock's fine counter, mixed
        let mut counter = 0;
        QueryPerformanceCounter(&mut counter);
        let rnd = (counter as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
        let (pose, next) = app.idle.borrow_mut().tick(now, rnd, animations != 0);
        if pose != app.shown.get() {
            draw(app, pose);
        }
        match next {
            Some(ms) => SetTimer(app.hwnd.get(), TIMER_IDLE, ms as u32, None),
            None => KillTimer(app.hwnd.get(), TIMER_IDLE) as usize,
        };
    }
}

unsafe fn key_input(app: &App, handle: HRAWINPUT) {
    unsafe {
        let mut input = RAWINPUT::default();
        let mut len = size_of::<RAWINPUT>() as u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let read = GetRawInputData(handle, RID_INPUT, (&raw mut input).cast(), &mut len, header);
        if read == u32::MAX || input.header.dwType != RIM_TYPEKEYBOARD || !app.visible.get() {
            return;
        }
        let k = input.data.keyboard;
        let flags = u32::from(k.Flags);
        // VKey 0xFF and E1 are the filler halves of multi-code keys such as Pause
        if k.VKey == 0xFF || flags & RI_KEY_E1 != 0 {
            return;
        }
        let (e0, down) = (flags & RI_KEY_E0 != 0, flags & RI_KEY_BREAK == 0);
        app.keys.borrow_mut().event(k.MakeCode, e0, down, GetTickCount64());
        // injected text (VK_PACKET, scan 0) has no paw and is deliberately not shown
        if down && app.show_text.get() && logic::paw(k.MakeCode, e0).is_some() {
            app.bubble.key(app.hwnd.get(), k.VKey, k.MakeCode, &app.keys.borrow());
        }
        wake(app);
        update_paws(app);
    }
}

unsafe fn set_visible(app: &App, visible: bool) {
    unsafe {
        app.visible.set(visible);
        let hwnd = app.hwnd.get();
        app.keys.borrow_mut().clear();
        app.bubble.clear(hwnd);
        KillTimer(hwnd, TIMER_PAWS);
        wake(app);
        if visible {
            draw(app, Pose::still(0));
            ShowWindow(hwnd, SW_SHOWNA);
        } else {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

unsafe fn toggle(app: &App, visible: bool) {
    unsafe {
        set_visible(app, visible);
        reg::set_u32("visible", visible.into());
    }
}

unsafe fn register_hotkey(app: &App, hotkey: u16) -> bool {
    let [vk, f] = hotkey.to_le_bytes();
    let f = u32::from(f);
    let mut mods = MOD_NOREPEAT;
    for (from, to) in [(HOTKEYF_SHIFT, MOD_SHIFT), (HOTKEYF_CONTROL, MOD_CONTROL), (HOTKEYF_ALT, MOD_ALT)] {
        if f & from != 0 {
            mods |= to;
        }
    }
    unsafe { RegisterHotKey(app.hwnd.get(), HOTKEY_ID, mods, vk.into()) != 0 }
}

unsafe fn tray_data(app: &App) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: app.hwnd.get(),
        uID: 1,
        ..Default::default()
    }
}

fn copy_to(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (d, c) in dst[..n].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
}

unsafe fn add_tray(app: &App) {
    unsafe {
        let dpi = GetDpiForWindow(app.hwnd.get());
        let (cx, cy) = (GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi));
        // resource 1 is missing when the build had no .ico
        let mut icon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, cx, cy, LR_SHARED);
        if icon.is_null() {
            icon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let mut data = tray_data(app);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icon;
        copy_to(&mut data.szTip, "KittyKey");
        // fails if the taskbar is not up yet; TaskbarCreated brings us back here
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    }
}

unsafe fn balloon(app: &App, text: &str) {
    unsafe {
        let mut data = tray_data(app);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        copy_to(&mut data.szInfoTitle, "KittyKey");
        copy_to(&mut data.szInfo, text);
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

unsafe fn menu(app: &App, x: i32, y: i32) {
    unsafe {
        let (menu, characters, sizes) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu());
        if menu.is_null() || characters.is_null() || sizes.is_null() {
            return;
        }
        let add = |m: HMENU, flags: u32, id: usize, text: &str| {
            AppendMenuW(m, flags, id, wide(text).as_ptr());
        };
        add(menu, MF_STRING, CMD_TOGGLE, if app.visible.get() { "Hide" } else { "Show" });
        for (i, name) in NAMES.iter().enumerate() {
            add(characters, MF_STRING, CMD_CHARACTER + i, name);
        }
        CheckMenuRadioItem(
            characters,
            CMD_CHARACTER as u32,
            (CMD_CHARACTER + NAMES.len() - 1) as u32,
            CMD_CHARACTER as u32 + app.character.get(),
            MF_BYCOMMAND,
        );
        add(menu, MF_POPUP, characters as usize, "Character");
        add(menu, MF_STRING, CMD_SHORTCUT, "Shortcut settings...");
        for (i, name) in SIZE_NAMES.iter().enumerate() {
            add(sizes, MF_STRING, CMD_SIZE + i, name);
        }
        CheckMenuRadioItem(
            sizes,
            CMD_SIZE as u32,
            (CMD_SIZE + SIZE_NAMES.len() - 1) as u32,
            CMD_SIZE as u32 + app.size_choice.get(),
            MF_BYCOMMAND,
        );
        add(menu, MF_POPUP, sizes as usize, "Size");
        let check = if app.show_text.get() { MF_CHECKED } else { MF_UNCHECKED };
        add(menu, MF_STRING | check, CMD_TEXT, "Show typed text");
        let check = if reg::autostart() { MF_CHECKED } else { MF_UNCHECKED };
        add(menu, MF_STRING | check, CMD_AUTOSTART, "Start with Windows");
        add(menu, MF_SEPARATOR, 0, "");
        add(menu, MF_STRING, CMD_QUIT, "Quit");

        let hwnd = app.hwnd.get();
        let previous = GetForegroundWindow();
        hold_still(app, true);
        // without foreground the menu would not close on an outside click
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, hwnd, null()) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu); // also destroys the submenus
        hold_still(app, false);
        // give focus back, unless the user already clicked somewhere else
        if GetForegroundWindow() == hwnd && !previous.is_null() {
            SetForegroundWindow(previous);
        }
        command(app, cmd);
    }
}

unsafe fn command(app: &App, cmd: usize) {
    unsafe {
        match cmd {
            CMD_TOGGLE => toggle(app, !app.visible.get()),
            CMD_SHORTCUT => shortcut_dialog(app),
            CMD_TEXT => {
                app.show_text.set(!app.show_text.get());
                reg::set_u32("showText", app.show_text.get().into());
                app.bubble.clear(app.hwnd.get());
            }
            CMD_AUTOSTART => {
                if !reg::set_autostart(!reg::autostart()) {
                    balloon(app, "Could not change the Start with Windows setting.");
                }
            }
            CMD_QUIT => {
                PostMessageW(app.hwnd.get(), WM_CLOSE, 0, 0);
            }
            c if (CMD_SIZE..CMD_SIZE + SIZE_NAMES.len()).contains(&c) => {
                resize(app, (c - CMD_SIZE) as u32);
            }
            c if (CMD_CHARACTER..CMD_CHARACTER + NAMES.len()).contains(&c) => {
                app.character.set((c - CMD_CHARACTER) as u32);
                reg::set_u32("character", app.character.get());
                reload(app);
            }
            _ => {}
        }
    }
}

unsafe fn shortcut_dialog(app: &App) {
    unsafe {
        if !app.dialog.get().is_null() {
            SetForegroundWindow(app.dialog.get());
            return;
        }
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_HOTKEY_CLASS,
        };
        InitCommonControlsEx(&icc);
        // released while the dialog is open so the control can capture the current combo
        UnregisterHotKey(app.hwnd.get(), HOTKEY_ID);
        let result = DialogBoxParamW(
            GetModuleHandleW(null()),
            DIALOG as usize as *const u16,
            null_mut(),
            Some(dialog_proc),
            0,
        );
        app.dialog.set(null_mut());
        // OK has already registered the new one
        if result != IDOK as isize && app.hotkey_enabled.get() && !register_hotkey(app, app.hotkey.get()) {
            balloon(app, "The show/hide shortcut is now used by another program.");
        }
    }
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    APP.with(|app| unsafe { app.bubble.clear(app.hwnd.get()) });
}

unsafe extern "system" fn dialog_proc(dlg: HWND, msg: u32, wparam: WPARAM, _: LPARAM) -> isize {
    APP.with(|app| unsafe {
        match msg {
            WM_INITDIALOG => {
                app.dialog.set(dlg);
                CheckDlgButton(dlg, DLG_ENABLE, app.hotkey_enabled.get().into());
                SendDlgItemMessageW(dlg, DLG_HOTKEY, HKM_SETHOTKEY, app.hotkey.get().into(), 0);
                1
            }
            WM_COMMAND if (wparam & 0xFFFF) as i32 == IDOK => {
                let enabled = IsDlgButtonChecked(dlg, DLG_ENABLE) == BST_CHECKED;
                let hotkey = SendDlgItemMessageW(dlg, DLG_HOTKEY, HKM_GETHOTKEY, 0, 0) as u32 & 0xFFFF;
                let error = if !logic::valid_hotkey(hotkey) {
                    if enabled {
                        Some("Use a key together with Ctrl, Alt or Shift.")
                    } else {
                        None // disabled with an empty box: keep the old combo
                    }
                } else if enabled && !register_hotkey(app, hotkey as u16) {
                    Some("That combination is taken by another program. The previous one is kept.")
                } else {
                    app.hotkey.set(hotkey as u16);
                    None
                };
                if let Some(text) = error {
                    MessageBoxW(dlg, wide(text).as_ptr(), wide("KittyKey").as_ptr(), MB_ICONWARNING);
                    SendDlgItemMessageW(dlg, DLG_HOTKEY, HKM_SETHOTKEY, app.hotkey.get().into(), 0);
                } else {
                    app.hotkey_enabled.set(enabled);
                    reg::set_u32("hotkey", app.hotkey.get().into());
                    reg::set_u32("hotkeyEnabled", enabled.into());
                    EndDialog(dlg, IDOK as isize);
                }
                1
            }
            WM_COMMAND if (wparam & 0xFFFF) as i32 == IDCANCEL => {
                EndDialog(dlg, IDCANCEL as isize);
                1
            }
            _ => 0,
        }
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    APP.with(|app| unsafe {
        match msg {
            WM_NCCREATE => app.hwnd.set(hwnd),
            WM_NCHITTEST => return HTCAPTION as LRESULT,
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_NCRBUTTONUP => {
                let (x, y) = point(lparam as usize);
                menu(app, x, y);
                return 0;
            }
            // a no-activate window is not moved live by the drag loop on its own
            WM_MOVING => {
                let r = &*(lparam as *const RECT);
                SetWindowPos(hwnd, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                return 1;
            }
            // the bubble follows the character
            WM_MOVE => {
                app.bubble.draw(hwnd, false);
            }
            WM_WTSSESSION_CHANGE if wparam == WTS_SESSION_LOCK as usize => {
                app.locked.set(true);
                app.keys.borrow_mut().clear();
                app.bubble.clear(hwnd);
                wake(app);
                update_paws(app);
            }
            WM_WTSSESSION_CHANGE if wparam == WTS_SESSION_UNLOCK as usize => {
                app.locked.set(false);
                wake(app);
            }
            WM_TIMER if wparam == TIMER_TEXT => app.bubble.clear(hwnd),
            WM_TIMER if wparam == TIMER_SCROLL => app.bubble.scroll(hwnd),
            WM_ENTERSIZEMOVE => hold_still(app, true),
            WM_EXITSIZEMOVE => {
                reclamp(app);
                hold_still(app, false);
                save_position(hwnd);
            }
            WM_DPICHANGED => {
                let r = &*(lparam as *const RECT);
                SetWindowPos(hwnd, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                set_size(app, (wparam & 0xFFFF) as u32);
                return 0;
            }
            WM_DISPLAYCHANGE => reclamp(app),
            WM_SETTINGCHANGE if is_theme_change(lparam) => {
                if app.dark.replace(reg::dark_mode()) != app.dark.get() {
                    reload(app);
                }
            }
            WM_INPUT => key_input(app, lparam as HRAWINPUT), // falls through for system cleanup
            WM_TIMER if wparam == TIMER_PAWS => update_paws(app),
            WM_TIMER if wparam == TIMER_IDLE => idle_tick(app),
            WM_HOTKEY => toggle(app, !app.visible.get()),
            WM_SHOWME => toggle(app, true),
            WM_TRAY => {
                let event = lparam as u32 & 0xFFFF;
                if event == WM_CONTEXTMENU || event == NIN_SELECT || event == NIN_KEYSELECT_ {
                    let (x, y) = point(wparam);
                    menu(app, x, y);
                }
                return 0;
            }
            WM_CLOSE => {
                EndMenu();
                if !app.dialog.get().is_null() {
                    EndDialog(app.dialog.get(), IDCANCEL as isize);
                }
                DestroyWindow(hwnd);
                return 0;
            }
            WM_DESTROY => {
                app.bubble.clear(hwnd);
                WTSUnRegisterSessionNotification(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &tray_data(app));
                PostQuitMessage(0);
            }
            m if m != 0 && m == app.taskbar_created.get() => add_tray(app),
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    })
}

unsafe fn is_theme_change(lparam: LPARAM) -> bool {
    let name = lparam as *const u16;
    // compare unit by unit, stopping at the first difference so we never read past the end
    !name.is_null()
        && wide("ImmersiveColorSet").iter().enumerate().all(|(i, &c)| unsafe { *name.add(i) } == c)
}

/// Signed x/y packed into the low 32 bits of a message parameter.
fn point(p: usize) -> (i32, i32) {
    ((p as u16 as i16).into(), ((p >> 16) as u16 as i16).into())
}
