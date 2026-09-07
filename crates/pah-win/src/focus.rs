//! Who has the keyboard right now, and is it safe to type into?
//!
//! Two jobs, both feeding decisions that must be cheap enough to run inside a
//! low-level keyboard hook.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, GUITHREADINFO, GWL_STYLE,
};

/// Edit-control style bit. Not re-exported by `windows-sys` under a name we
/// can import, and it is a stable Win32 constant.
const ES_PASSWORD: isize = 0x0020;

/// A snapshot of where typing is going.
///
/// The point of capturing this is that committing a candidate is a
/// **destructive** edit: it sends Backspace before it sends the accent. If
/// anything about the target moved between opening the menu and choosing from
/// it, that Backspace lands on text the user never meant to delete — the worst
/// case being an active selection, where one keypress eats a whole paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub foreground: HWND,
    pub caret_owner: HWND,
    /// Screen position of the caret, or `None` when the app does not publish
    /// one (Chromium, Electron, Qt — most of what people actually type into).
    pub caret: Option<(i32, i32)>,
}

impl Focus {
    pub fn capture() -> Self {
        unsafe {
            let foreground = GetForegroundWindow();
            let info = gui_thread_info(foreground);
            let (caret_owner, caret) = match info {
                Some(info) if !info.hwndCaret.is_null() => {
                    let r: RECT = info.rcCaret;
                    let mut pt = POINT {
                        x: r.left,
                        y: r.top,
                    };
                    if ClientToScreen(info.hwndCaret, &mut pt) != 0 {
                        (info.hwndCaret, Some((pt.x, pt.y)))
                    } else {
                        (info.hwndCaret, None)
                    }
                }
                Some(info) => (info.hwndFocus, None),
                None => (std::ptr::null_mut(), None),
            };
            Self {
                foreground,
                caret_owner,
                caret,
            }
        }
    }

    /// Is it still safe to inject into this target?
    ///
    /// Conservative on purpose. When the caret position is unknown we can only
    /// compare windows, so a mouse click that moves the caret *within* the same
    /// control is undetectable — that limitation is documented in SECURITY.md
    /// rather than papered over here.
    pub fn still_current(&self) -> bool {
        let now = Focus::capture();
        self.foreground == now.foreground
            && self.caret_owner == now.caret_owner
            && self.caret == now.caret
    }

    /// Where to anchor the popup, in screen coordinates.
    pub fn anchor(&self) -> (i32, i32) {
        if let Some(pt) = self.caret {
            return pt;
        }
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut pt) != 0 {
                return (pt.x, pt.y);
            }
            let mut r: RECT = std::mem::zeroed();
            if !self.foreground.is_null() && GetWindowRect(self.foreground, &mut r) != 0 {
                return ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            }
        }
        (100, 100)
    }
}

/// Does the focused control look like a password box?
///
/// This catches classic Win32 and WinForms edit controls, which is a real
/// slice of Windows but nowhere near all of it: Chromium, Electron, Firefox,
/// WPF and Qt draw their own text and expose nothing here, and a terminal at a
/// `sudo` prompt is undetectable by any means at all. Treat a `false` as
/// "unknown", not "safe" — see SECURITY.md.
pub fn focused_field_is_password() -> bool {
    unsafe {
        let Some(info) = gui_thread_info(GetForegroundWindow()) else {
            return false;
        };
        if info.hwndFocus.is_null() {
            return false;
        }
        // A cross-process read of a window style. Cheap, and allowed by UIPI
        // in this direction.
        GetWindowLongPtrW(info.hwndFocus, GWL_STYLE) & ES_PASSWORD != 0
    }
}

unsafe fn gui_thread_info(foreground: HWND) -> Option<GUITHREADINFO> {
    if foreground.is_null() {
        return None;
    }
    let tid = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(tid, &mut info) == 0 {
        return None;
    }
    Some(info)
}
