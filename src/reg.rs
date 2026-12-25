//! The few registry calls we need, all under HKCU.

use crate::wide;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

pub const SETTINGS: &str = r"Software\KittyKey";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "KittyKey";

pub fn get_u32(name: &str) -> Option<u32> {
    read_u32(SETTINGS, name)
}

/// The taskbar's theme; a missing value means light.
pub fn dark_mode() -> bool {
    read_u32(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme") == Some(0)
}

fn read_u32(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut len) = (0u32, 4u32);
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut len,
        )
    };
    (err == 0).then_some(value)
}

/// Best effort: a failed write only means the setting is not remembered.
pub fn set_u32(name: &str, value: u32) {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(SETTINGS).as_ptr(),
            wide(name).as_ptr(),
            REG_DWORD,
            (&raw const value).cast(),
            4,
        );
    }
}

pub fn autostart() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

pub fn set_autostart(on: bool) -> bool {
    let (key, name) = (wide(RUN), wide(NAME));
    if !on {
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) == 0 };
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut data: Vec<u16> = vec![u16::from(b'"')];
    data.extend(std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()));
    data.extend([u16::from(b'"'), 0]);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        ) == 0
    }
}
