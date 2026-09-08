//! The tray icon.
//!
//! For a program that installs a global keyboard hook, a visible and
//! discoverable off switch is a security feature rather than a convenience:
//! anyone running this must be able to see at a glance that it is on, and stop
//! it in one click, without hunting through Task Manager. Until this existed,
//! closing the console window was the only way to stop it and nothing said so.

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, HMENU, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, WM_APP, WM_RBUTTONUP,
};

/// The message the shell sends us for tray events.
pub const WM_TRAY: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;

/// What the user picked. Numbers are menu command ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleMode = 1,
    ToggleAutostart = 2,
    OpenConfig = 3,
    UndoLastChange = 4,
    Quit = 5,
    None = 0,
}

impl Command {
    fn from_id(id: u32) -> Self {
        match id {
            1 => Command::ToggleMode,
            2 => Command::ToggleAutostart,
            3 => Command::OpenConfig,
            4 => Command::UndoLastChange,
            5 => Command::Quit,
            _ => Command::None,
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Tray {
    hwnd: HWND,
}

impl Tray {
    /// Add the icon. Reuses the popup's window for messages, so there is no
    /// second window to keep alive.
    pub fn create(hwnd: HWND, accent_menu_on: bool) -> Result<Self, String> {
        let tray = Self { hwnd };
        unsafe {
            let data = tray.data(accent_menu_on);
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                return Err("could not add the tray icon".into());
            }
        }
        Ok(tray)
    }

    unsafe fn data(&self, accent_menu_on: bool) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = ICON_ID;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);

        // The tooltip states the current mode, so hovering answers "is this
        // thing doing anything right now?" without opening the menu.
        let tip = if accent_menu_on {
            "pressandhold — accent menu on"
        } else {
            "pressandhold — keys repeat (accent menu off)"
        };
        for (i, ch) in wide(tip).into_iter().take(data.szTip.len()).enumerate() {
            data.szTip[i] = ch;
        }
        data
    }

    pub fn update(&self, accent_menu_on: bool) {
        unsafe {
            let data = self.data(accent_menu_on);
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Show the menu and return what was chosen. Called on a tray click.
    pub fn show_menu(&self, accent_menu_on: bool, autostart_on: bool) -> Command {
        unsafe {
            let menu: HMENU = CreatePopupMenu();
            if menu.is_null() {
                return Command::None;
            }

            let flag = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
            AppendMenuW(
                menu,
                flag(accent_menu_on),
                Command::ToggleMode as usize,
                wide("Accent menu when a key is held").as_ptr(),
            );
            AppendMenuW(
                menu,
                flag(autostart_on),
                Command::ToggleAutostart as usize,
                wide("Start with Windows").as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(
                menu,
                MF_STRING,
                Command::OpenConfig as usize,
                wide("Edit settings and key bindings\u{2026}").as_ptr(),
            );
            AppendMenuW(
                menu,
                MF_STRING,
                Command::UndoLastChange as usize,
                wide("Undo my last settings change").as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(
                menu,
                MF_STRING,
                Command::Quit as usize,
                wide("Quit").as_ptr(),
            );

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);

            // Documented Win32 dance: without this the menu refuses to close
            // when the user clicks elsewhere, and sits on screen forever.
            SetForegroundWindow(self.hwnd);

            let chosen = TrackPopupMenu(
                menu,
                TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            Command::from_id(chosen as u32)
        }
    }

    /// Was this message a tray click that should open the menu?
    pub fn is_menu_request(msg: u32, lparam: LPARAM) -> bool {
        msg == WM_TRAY && (lparam as u32 == WM_RBUTTONUP || lparam as u32 == WM_LBUTTONUP)
    }
}

const WM_LBUTTONUP: u32 = 0x0202;

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = self.hwnd;
            data.uID = ICON_ID;
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}

/// Silences an unused-import warning on the non-Windows type-check build.
#[allow(dead_code)]
fn _unused(_: WPARAM, _: LRESULT) {}
