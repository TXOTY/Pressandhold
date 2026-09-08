//! Start with Windows.
//!
//! One value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! Deliberately not a scheduled task, not a service, and not a machine-wide
//! `HKLM` entry: all three need administrator rights, and the daemon refuses to
//! run elevated on purpose (see SECURITY.md). A per-user Run value needs no
//! elevation, is visible to the user in Task Manager's Startup tab, and can be
//! turned off there as well as here — which matters for a program that reads
//! every keystroke. Nobody should have to trust us for the off switch.

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, MAX_PATH};
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "pressandhold";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Full path of the running executable, quoted so a path with spaces survives.
fn command_line() -> Option<String> {
    unsafe {
        let mut buf = [0u16; MAX_PATH as usize];
        let n = GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32);
        if n == 0 || n as usize >= buf.len() {
            return None;
        }
        Some(format!(
            "\"{}\"",
            String::from_utf16_lossy(&buf[..n as usize])
        ))
    }
}

unsafe fn open(access: u32) -> Option<HKEY> {
    let mut key: HKEY = std::ptr::null_mut();
    let path = wide(RUN_KEY);
    if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key) != ERROR_SUCCESS {
        return None;
    }
    Some(key)
}

pub fn is_enabled() -> bool {
    unsafe {
        let Some(key) = open(KEY_QUERY_VALUE) else {
            return false;
        };
        let name = wide(VALUE_NAME);
        let mut size = 0u32;
        let rc = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        );
        RegCloseKey(key);
        rc == ERROR_SUCCESS
    }
}

pub fn enable() -> Result<(), String> {
    let command = command_line().ok_or("could not work out where this executable lives")?;
    unsafe {
        let key = open(KEY_SET_VALUE).ok_or("could not open the Run key for writing")?;
        let name = wide(VALUE_NAME);
        let value = wide(&command);
        let bytes = std::mem::size_of_val(&value[..]) as u32;
        let rc = RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr() as *const u8,
            bytes,
        );
        RegCloseKey(key);
        if rc != ERROR_SUCCESS {
            return Err(format!("could not write the Run value (error {rc})"));
        }
    }
    Ok(())
}

pub fn disable() -> Result<(), String> {
    unsafe {
        let key = open(KEY_SET_VALUE).ok_or("could not open the Run key for writing")?;
        let name = wide(VALUE_NAME);
        let rc = RegDeleteValueW(key, name.as_ptr());
        RegCloseKey(key);
        // Already absent is success, not failure — "make sure this is off" is
        // the same request whether or not it was on.
        if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
            return Err(format!("could not remove the Run value (error {rc})"));
        }
    }
    Ok(())
}

pub fn set(enabled: bool) -> Result<(), String> {
    if enabled {
        enable()
    } else {
        disable()
    }
}
