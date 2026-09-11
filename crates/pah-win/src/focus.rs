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
        self.compare_to(&now)
    }

    /// The decision half of [`Focus::still_current`], against a supplied
    /// snapshot rather than the live desktop.
    ///
    /// Separated so it can be tested at all. [`Focus::capture`] needs a real
    /// foreground window, a real focused control and a real caret, none of
    /// which exist on a CI runner — but the rules above are the part that can
    /// actually be got wrong, and getting them wrong is what sends a Backspace
    /// into the wrong window.
    pub fn compare_to(&self, now: &Focus) -> Result<(), &'static str> {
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

#[cfg(test)]
mod tests {
    //! Tests for [`Focus::compare_to`] — the guard that decides whether a
    //! Backspace is safe to send.
    //!
    //! This is the one piece of `pah-win` that is pure comparison and needs no
    //! Windows API at all, so it is the one piece that can be covered. The
    //! `HWND`s below are never dereferenced; they stand in for window handles
    //! only as identities to compare.

    use super::Focus;
    use windows_sys::Win32::Foundation::HWND;

    fn hwnd(n: usize) -> HWND {
        n as HWND
    }

    fn focus(fg: usize, owner: usize, caret: Option<(i32, i32)>) -> Focus {
        Focus {
            foreground: hwnd(fg),
            caret_owner: hwnd(owner),
            caret,
        }
    }

    #[test]
    fn nothing_moved_is_safe_to_commit() {
        let f = focus(1, 2, Some((10, 20)));
        assert_eq!(f.compare_to(&f), Ok(()));
    }

    #[test]
    fn a_different_foreground_window_refuses() {
        let before = focus(1, 2, Some((10, 20)));
        let after = focus(9, 2, Some((10, 20)));
        assert_eq!(
            before.compare_to(&after),
            Err("the foreground window changed")
        );
    }

    #[test]
    fn focus_moving_to_another_control_refuses() {
        let before = focus(1, 2, Some((10, 20)));
        let after = focus(1, 7, Some((10, 20)));
        assert_eq!(
            before.compare_to(&after),
            Err("keyboard focus moved to another control")
        );
    }

    #[test]
    fn a_moved_caret_refuses() {
        let before = focus(1, 2, Some((10, 20)));
        let after = focus(1, 2, Some((10, 44)));
        assert_eq!(before.compare_to(&after), Err("the text cursor moved"));
    }

    /// The documented leniency, and the reason this function is worth testing:
    /// an app that stops publishing a caret between the menu opening and the
    /// choice being made has not moved. Treating it as a move refuses a good
    /// commit, which the user experiences as the feature not working.
    #[test]
    fn a_caret_that_stops_being_published_is_not_a_move() {
        let before = focus(1, 2, Some((10, 20)));
        let after = focus(1, 2, None);
        assert_eq!(before.compare_to(&after), Ok(()));
    }

    #[test]
    fn a_caret_that_appears_late_is_not_a_move() {
        let before = focus(1, 2, None);
        let after = focus(1, 2, Some((10, 20)));
        assert_eq!(before.compare_to(&after), Ok(()));
    }

    /// Chromium, Electron and Qt never publish one. The window checks still
    /// apply; the caret check simply has nothing to compare.
    #[test]
    fn two_snapshots_without_a_caret_compare_on_the_windows_alone() {
        assert_eq!(focus(1, 2, None).compare_to(&focus(1, 2, None)), Ok(()));
        assert_eq!(
            focus(1, 2, None).compare_to(&focus(1, 3, None)),
            Err("keyboard focus moved to another control")
        );
    }

    /// When several things moved at once, the message names the outermost one.
    /// It is what `--debug` prints, and "the foreground window changed" is the
    /// useful half of "everything changed".
    #[test]
    fn the_outermost_change_is_the_one_reported() {
        let before = focus(1, 2, Some((10, 20)));
        let after = focus(9, 8, Some((30, 40)));
        assert_eq!(
            before.compare_to(&after),
            Err("the foreground window changed")
        );
    }

    /// A null handle is what `capture` stores when there is no focused control
    /// at all. It must compare like any other handle, not match everything.
    #[test]
    fn a_null_caret_owner_is_still_an_identity() {
        let before = focus(1, 0, None);
        assert_eq!(before.compare_to(&focus(1, 0, None)), Ok(()));
        assert_eq!(
            before.compare_to(&focus(1, 2, None)),
            Err("keyboard focus moved to another control")
        );
    }
}
