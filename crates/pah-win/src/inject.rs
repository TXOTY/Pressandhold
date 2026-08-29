//! Sending keystrokes back into the foreground application.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    VK_BACK,
};

/// Stamped into `dwExtraInfo` on everything we synthesise, so the hook can
/// recognise its own output and pass it straight through. Relying on
/// `LLKHF_INJECTED` alone is not enough — other tools inject too, and we must
/// not eat *their* keystrokes either.
pub const SIGNATURE: usize = 0x5048_4F4C_4421;

fn key(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: SIGNATURE,
            },
        },
    }
}

/// Delete `backspaces` characters, then type `text`.
///
/// Sent as one `SendInput` batch so nothing can interleave between the delete
/// and the replacement — otherwise a fast typist can lose a character.
pub fn replace(backspaces: u8, text: &str) {
    let mut inputs: Vec<INPUT> = Vec::with_capacity(backspaces as usize * 2 + text.len() * 2);

    for _ in 0..backspaces {
        inputs.push(key(VK_BACK, 0, 0));
        inputs.push(key(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    // KEYEVENTF_UNICODE takes UTF-16 code units, so anything outside the BMP
    // goes out as a surrogate pair. `encode_utf16` handles that for us.
    for unit in text.encode_utf16() {
        inputs.push(key(0, unit, KEYEVENTF_UNICODE));
        inputs.push(key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }

    if inputs.is_empty() {
        return;
    }
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
