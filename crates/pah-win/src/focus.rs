//! Who has the keyboard right now, and is it safe to type into?
//!
//! Two jobs, both feeding decisions that must be cheap enough to run inside a
//! low-level keyboard hook.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, GUITHREADINFO, GWL_STYLE,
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
    /// Returns `Ok(())` or the reason it refused, so `--debug` can say which
    /// check failed instead of leaving a silent no-op.
    ///
    /// The window checks are hard requirements. The caret position is compared
    /// **only when both snapshots have one**: an application can stop
    /// publishing a caret between the menu opening and the choice being made
    /// (a blink, a repaint, a control that recreates its caret), and treating
    /// that as "the target moved" refuses a perfectly good commit — which the
    /// user experiences as the feature simply not working.
    ///
    /// The cost is that when an app never publishes a caret (Chromium,
    /// Electron, Qt), a mouse click that moves the caret *within the same
    /// control* is undetectable. That is documented in SECURITY.md.
    pub fn still_current(&self) -> Result<(), &'static str> {
        let now = Focus::capture();
        if self.foreground != now.foreground {
            return Err("the foreground window changed");
        }
        if self.caret_owner != now.caret_owner {
            return Err("keyboard focus moved to another control");
        }
        match (self.caret, now.caret) {
            (Some(a), Some(b)) if a != b => Err("the text cursor moved"),
            _ => Ok(()),
        }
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
///
/// The class-name check is not decoration. The low 16 bits of a window's style
/// are **class-specific**: `ES_PASSWORD` is `0x0020` for an edit control, but
/// that same bit means something else entirely on a button, a list box, or any
/// custom class. Reading it blind produces false positives, and a false
/// positive here silently disables the whole feature for that window — which
/// looks exactly like the program being broken.
pub fn focused_field_is_password() -> bool {
    unsafe {
        let Some(info) = gui_thread_info(GetForegroundWindow()) else {
            return false;
        };
        if info.hwndFocus.is_null() {
            return false;
        }
        if !is_edit_class(info.hwndFocus) {
            return false;
        }
        // A cross-process read of a window style. Cheap, and allowed by UIPI
        // in this direction.
        GetWindowLongPtrW(info.hwndFocus, GWL_STYLE) & ES_PASSWORD != 0
    }
}

/// True for the window classes where the low style bits really do mean the
/// edit-control styles: `Edit`, and the RichEdit family.
unsafe fn is_edit_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&buf[..n as usize]);
    class.eq_ignore_ascii_case("Edit") || class.to_ascii_uppercase().starts_with("RICHEDIT")
}

/// Is the machine in a state where a popup would be unwelcome — a fullscreen
/// game, or a presentation?
///
/// This is what makes games work without anyone maintaining a list of game
/// executables. Holding `a` or `e` to move or cast in a fullscreen game must
/// never open a menu or swallow the key repeat, and the shell already knows
/// when something is running fullscreen Direct3D.
///
/// It also covers presentations, screen shares and Focus Assist, which is the
/// same instinct: the user is doing something where a popup appearing over
/// their screen is at best an embarrassment.
pub fn should_stand_down() -> bool {
    unsafe {
        let mut state = 0;
        if SHQueryUserNotificationState(&mut state) != 0 {
            // S_OK is 0; anything else means we could not tell. Do not guess.
            return false;
        }
        matches!(
            state,
            QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_BUSY
        )
    }
}

/// A short, non-identifying description of the current focus, for `--debug`.
///
/// Deliberately reports window handles and the focused control's class — never
/// any character the user typed. SECURITY.md promises no keystroke reaches a
/// logging call, and a debug mode is not an exception to that.
pub fn describe() -> String {
    unsafe {
        let fg = GetForegroundWindow();
        let (focus, class) = match gui_thread_info(fg) {
            Some(info) if !info.hwndFocus.is_null() => {
                let mut buf = [0u16; 64];
                let n = GetClassNameW(info.hwndFocus, buf.as_mut_ptr(), buf.len() as i32);
                let class = if n > 0 {
                    String::from_utf16_lossy(&buf[..n as usize])
                } else {
                    "?".to_string()
                };
                (info.hwndFocus, class)
            }
            _ => (std::ptr::null_mut(), "none".to_string()),
        };
        let caret = Focus::capture().caret;
        format!(
            "foreground={fg:?} focus={focus:?} class={class} caret={}",
            match caret {
                Some((x, y)) => format!("{x},{y}"),
                None => "not published".to_string(),
            }
        )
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
