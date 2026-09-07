//! Turning Windows virtual-key codes into the core's `KeySym`.

use pah_core::{KeyEvent, KeySym, Mods};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, ToUnicodeEx, VK_CONTROL, VK_LMENU, VK_LWIN, VK_MENU,
    VK_RETURN, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_ESCAPE: u32 = 0x1B;

pub fn current_mods() -> Mods {
    unsafe {
        Mods {
            ctrl: down(VK_CONTROL as i32),
            // AltGr arrives as Ctrl+Alt. Treating that as a command chord
            // would break every layout where AltGr types real characters, so
            // only a *lone* Alt counts.
            alt: down(VK_MENU as i32) && !down(VK_CONTROL as i32),
            meta: down(VK_LWIN as i32) || down(VK_RWIN as i32),
            shift: down(VK_SHIFT as i32),
        }
    }
}

unsafe fn down(vk: i32) -> bool {
    (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
}

/// Classify a key event for the state machine.
///
/// `decode_char` should be false for key-up: the machine only uses `code`
/// there, and every `ToUnicodeEx` call perturbs the layout's dead-key state,
/// so probing on release doubles the damage for no benefit.
pub fn classify(vk: u32, scan: u32, decode_char: bool) -> KeyEvent {
    let sym = match vk {
        VK_LEFT => KeySym::Left,
        VK_RIGHT => KeySym::Right,
        v if v == VK_RETURN as u32 => KeySym::Enter,
        VK_ESCAPE => KeySym::Escape,
        v if v == VK_SPACE as u32 => KeySym::Space,
        _ if !decode_char => KeySym::Other,
        _ => match to_char(vk, scan) {
            Some(c) => KeySym::Char(c),
            None => KeySym::Other,
        },
    };
    KeyEvent {
        code: vk,
        sym,
        mods: current_mods(),
    }
}

/// Ask the active keyboard layout what this key would type.
///
/// KNOWN LIMITATION: `ToUnicodeEx` consumes any pending dead-key state, which
/// can break sequences like `´` + `e` on international layouts. The usual
/// mitigation is to call it a second time to push the dead key back into the
/// layout's buffer; we do that below, but the correct long-term fix is to stop
/// using `ToUnicodeEx` entirely and read the layout tables directly.
/// See docs/ARCHITECTURE.md — "The dead-key problem".
fn to_char(vk: u32, scan: u32) -> Option<char> {
    unsafe {
        let hwnd = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        let layout = GetKeyboardLayout(tid);

        let mut state = [0u8; 256];
        // `GetAsyncKeyState`, not `GetKeyState`. `GetKeyState` reports the
        // state as of the last message the *calling thread* pulled from its
        // queue — and the hook thread never receives keyboard messages, so it
        // reads zero for everything. Shift would be invisible here: holding
        // `A` would decode as `a`, open the lowercase menu, and replace the
        // user's capital with `á`.
        state[VK_SHIFT as usize] = if down(VK_SHIFT as i32) { 0x80 } else { 0 };
        state[VK_CONTROL as usize] = if down(VK_CONTROL as i32) { 0x80 } else { 0 };
        state[VK_LMENU as usize] = if down(VK_LMENU as i32) { 0x80 } else { 0 };

        let mut buf = [0u16; 8];
        let n = ToUnicodeEx(
            vk,
            scan,
            state.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            0,
            layout,
        );
        if n < 0 {
            // Dead key. Call again with the same input to restore the layout's
            // internal state, then report "not a character we handle".
            let mut discard = [0u16; 8];
            ToUnicodeEx(
                vk,
                scan,
                state.as_ptr(),
                discard.as_mut_ptr(),
                discard.len() as i32,
                0,
                layout,
            );
            return None;
        }
        if n != 1 {
            return None;
        }
        char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
    }
}
