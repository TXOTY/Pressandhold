//! Wiring: hook -> state machine -> popup and injection.

use std::cell::RefCell;

use pah_core::{Action, Config, Event, Machine, Verdict};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KillTimer, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER,
};

use crate::inject;
use crate::keys;
use crate::popup::Popup;
use crate::settings::Settings;

const TIMER_HOLD: usize = 1;
const TIMER_CONFIG: usize = 2;
const CONFIG_POLL_MS: u32 = 1_000;

// Timers are hung off the popup window rather than created with a null HWND.
// `SetTimer(NULL, id, ..)` ignores the id you pass and mints a fresh timer
// every call, so re-arming the hold timer would quietly leak one timer per
// keystroke and `KillTimer` would never match.

struct App {
    machine: Machine,
    popup: Popup,
    settings: Settings,
    config: Config,
    /// Foreground window we last resolved to an executable name, so we do not
    /// open a process handle on every keystroke.
    last_foreground: HWND,
    hold_timer_armed: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn run() -> Result<(), String> {
    let mut settings = Settings::new();
    let config = settings.load();
    let table = Settings::table_for(&config);

    println!("pressandhold {}", env!("CARGO_PKG_VERSION"));
    println!("config: {}", settings.path().display());
    println!(
        "mode:   {}",
        if config.mode.as_bool() {
            "accent menu"
        } else {
            "repeat character"
        }
    );
    println!("Hold a key with accents (a, e, i, o, u, n, c, s, y, z) to try it.");
    println!("Change it any time with `pah set true|false` — no restart needed.");

    let popup = Popup::create()?;
    let timer_hwnd = popup.hwnd();
    let machine = Machine::new(config.clone(), table);

    APP.with(|slot| {
        *slot.borrow_mut() = Some(App {
            machine,
            popup,
            settings,
            config,
            last_foreground: std::ptr::null_mut(),
            hold_timer_armed: false,
        });
    });

    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0);
        if hook.is_null() {
            return Err(
                "could not install the keyboard hook. Another tool may already own it, \
                 or this process needs the same privilege level as the app you type into."
                    .into(),
            );
        }

        SetTimer(timer_hwnd, TIMER_CONFIG, CONFIG_POLL_MS, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                on_timer(msg.wParam);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        UnhookWindowsHookEx(hook);
    }
    Ok(())
}

fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

fn on_timer(id: WPARAM) {
    APP.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(app) = guard.as_mut() else { return };
        match id {
            TIMER_HOLD => {
                app.disarm_hold_timer();
                let actions = app.machine.handle(Event::Tick { at: now_ms() }).actions;
                app.apply(actions);
            }
            TIMER_CONFIG => {
                if let Some(config) = app.settings.reload_if_changed() {
                    let table = Settings::table_for(&config);
                    app.machine = Machine::new(config.clone(), table);
                    app.config = config;
                    // Whatever was on screen belonged to the old settings.
                    app.popup.hide();
                    app.disarm_hold_timer();
                }
            }
            _ => {}
        }
    });
}

impl App {
    fn apply(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::ShowMenu {
                    candidates,
                    selected,
                } => self.popup.show(candidates, selected),
                Action::MoveSelection { selected } => self.popup.set_selected(selected),
                Action::HideMenu => self.popup.hide(),
                Action::Replace { backspaces, text } => inject::replace(backspaces, &text),
            }
        }
        self.sync_hold_timer();
    }

    /// Arm a one-shot timer for exactly as long as the pending hold needs,
    /// rather than waking up on a fixed interval forever.
    fn sync_hold_timer(&mut self) {
        match self.machine.pending_hold_deadline() {
            Some(deadline) => {
                let remaining = deadline.saturating_sub(now_ms()).max(1) as u32;
                unsafe {
                    // Same id every time, so this resets the timer instead of
                    // adding another one.
                    SetTimer(self.popup.hwnd(), TIMER_HOLD, remaining, None);
                }
                self.hold_timer_armed = true;
            }
            None => self.disarm_hold_timer(),
        }
    }

    fn disarm_hold_timer(&mut self) {
        if self.hold_timer_armed {
            unsafe {
                KillTimer(self.popup.hwnd(), TIMER_HOLD);
            }
            self.hold_timer_armed = false;
        }
    }

    /// Suspend the machine while an excluded application is in front.
    fn refresh_suspension(&mut self) {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd == self.last_foreground {
            return;
        }
        self.last_foreground = hwnd;
        let excluded = foreground_exe(hwnd)
            .map(|exe| self.config.excludes(&exe))
            .unwrap_or(false);
        let actions = self.machine.set_suspended(excluded);
        for action in actions {
            if let Action::HideMenu = action {
                self.popup.hide();
            }
        }
    }
}

fn foreground_exe(hwnd: HWND) -> Option<String> {
    unsafe {
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().map(|s| s.to_string())
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let info = &*(lparam as *const KBDLLHOOKSTRUCT);

    // Never react to our own injected keystrokes, and never swallow anyone
    // else's: an on-screen keyboard or a text expander has as much right to
    // type as the user does.
    if info.dwExtraInfo == inject::SIGNATURE || (info.flags & LLKHF_INJECTED) != 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let is_down = wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN;
    let is_up = wparam as u32 == WM_KEYUP || wparam as u32 == WM_SYSKEYUP;
    if !is_down && !is_up {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let key = keys::classify(info.vkCode, info.scanCode);
    let at = now_ms();

    let verdict = APP.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            // Re-entered while we were already handling an event. Stay out of
            // the way rather than deadlocking the whole desktop's input.
            return Verdict::Forward;
        };
        let Some(app) = guard.as_mut() else {
            return Verdict::Forward;
        };

        if is_down {
            app.refresh_suspension();
        }
        let event = if is_down {
            Event::KeyDown { key, at }
        } else {
            Event::KeyUp { key, at }
        };
        let response = app.machine.handle(event);
        app.apply(response.actions);
        response.verdict
    });

    if verdict == Verdict::Swallow {
        return 1;
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}
