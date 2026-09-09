//! Wiring: hook -> state machine -> popup and injection.

use std::cell::RefCell;

use pah_core::{Action, Config, Event, Machine, Mode, Verdict};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Security::GetTokenInformation;
use windows_sys::Win32::Security::{TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KillTimer, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, SW_SHOWNORMAL, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER,
};

use crate::autostart;
use crate::focus::{self, Focus};
use crate::inject;
use crate::keys;
use crate::popup::Popup;
use crate::settings::Settings;
use crate::tray::{Command, Tray};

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
    /// open a process handle on every keystroke. The PID is cached alongside
    /// the HWND because Windows recycles window handles: without it, a new
    /// window inheriting a closed excluded app's handle value would keep the
    /// stale suspension state.
    last_foreground: (HWND, u32),
    /// Where the base character was typed, captured when the menu opened.
    /// Committing sends a Backspace, so it must not fire if the target moved.
    menu_origin: Option<Focus>,
    /// Cached per foreground window; the password check is not cached.
    excluded_app: bool,
    tray: Option<Tray>,
    hold_timer_armed: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Whether `--debug` was passed. Read on the hook path, so it is an atomic
/// rather than anything that could block.
static DEBUG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn debug_enabled() -> bool {
    DEBUG.load(std::sync::atomic::Ordering::Relaxed)
}

/// Verbose diagnostics, off unless `--debug` is passed.
///
/// **Never pass a typed character to this.** SECURITY.md promises that no
/// keystroke reaches a print or logging call, and a debug mode does not get an
/// exemption — window handles, control classes and decisions only.
pub fn debug(msg: &str) {
    if debug_enabled() {
        note(&format!("[debug] {msg}"));
    }
}

/// Diagnostics that must never take the process down.
///
/// `eprintln!` panics when the write fails, and `panic = "abort"` turns that
/// into a dead keyboard hook. A windowless build (which the module docs invite)
/// has no stderr at all.
pub fn note(msg: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "pressandhold: {msg}");
}

/// Refuse to run with administrator rights.
///
/// Elevated, the hook would see and be able to inject into *everything* at
/// high integrity, including credential prompts inside elevated apps. The
/// natural reason someone would try this — "it doesn't work in my admin
/// console" — is precisely the case where the extra reach is dangerous, and
/// the same instinct leads to `uiAccess="true"`, which is a UIPI bypass.
fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut core::ffi::c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Two instances would each open a menu and each inject on commit — two
/// backspaces and two accents, so one extra character deleted from the
/// document every single time. The tray icon makes a running instance visible,
/// but it does not prevent one: autostart and a double-click on the exe land
/// in exactly this case.
fn claim_single_instance() -> bool {
    unsafe {
        let name: Vec<u16> = "Local\\pressandhold-singleton\0".encode_utf16().collect();
        let handle = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        // Deliberately leaked: the mutex must outlive this function and is
        // released by the OS when the process exits.
        !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

pub fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--debug") {
        DEBUG.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "pressandhold {}\n\n\
             USAGE:\n    pressandhold [--debug] [--allow-elevated]\n\n\
             --debug            explain what the hook decides, and why a commit was refused\n\
             --allow-elevated   run as administrator anyway (read SECURITY.md first)\n\n\
             Settings live in the tray icon, or run `pah` to change them from a terminal.",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    if is_elevated() && !std::env::args().any(|a| a == "--allow-elevated") {
        return Err(
            "refusing to run as administrator. An elevated keyboard hook can \
                    read and inject into elevated windows, including credential prompts. \
                    Run it as your normal user; pass --allow-elevated only if you have \
                    read SECURITY.md and mean it."
                .into(),
        );
    }
    if !claim_single_instance() {
        return Err(
            "another copy of pressandhold is already running. Two hooks would \
                    each inject on commit, deleting an extra character every time."
                .into(),
        );
    }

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
    let tray = match Tray::create(timer_hwnd, config.mode.as_bool()) {
        Ok(t) => Some(t),
        Err(e) => {
            // Not fatal — the daemon still works from the CLI — but say so,
            // because without the tray there is no visible off switch.
            note(&format!("{e}; running without a tray icon"));
            None
        }
    };

    APP.with(|slot| {
        *slot.borrow_mut() = Some(App {
            machine,
            popup,
            settings,
            config,
            last_foreground: (std::ptr::null_mut(), 0),
            menu_origin: None,
            excluded_app: false,
            tray,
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
            if Tray::is_menu_request(msg.message, msg.lParam) {
                if on_tray_click() {
                    break;
                }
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

/// Handle a click on the tray icon. Returns true when the user chose Quit.
fn on_tray_click() -> bool {
    APP.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(app) = guard.as_mut() else {
            return false;
        };
        let Some(tray) = app.tray.as_ref() else {
            return false;
        };

        let autostart_on = autostart::is_enabled();
        match tray.show_menu(app.config.mode.as_bool(), autostart_on) {
            Command::ToggleMode => {
                let mode = Mode::from_bool(!app.config.mode.as_bool());
                app.config.mode = mode;
                let actions = app.machine.set_config(app.config.clone());
                app.apply(actions);
                if let Some(t) = app.tray.as_ref() {
                    t.update(mode.as_bool());
                }
                // Persist, so the choice survives a restart. The daemon's own
                // file watcher will see this write and reload; that is
                // harmless, it lands on the same values.
                if let Err(e) = app.settings.save(&app.config) {
                    note(&e);
                }
                false
            }
            Command::ToggleAutostart => {
                if let Err(e) = autostart::set(!autostart_on) {
                    note(&e);
                }
                false
            }
            Command::OpenConfig => {
                app.settings.ensure_exists(&app.config);
                open_in_editor(app.settings.path());
                false
            }
            Command::UndoLastChange => {
                match app.settings.undo() {
                    Ok(from) => note(&format!("settings restored from {from}")),
                    Err(e) => note(&e),
                }
                false
            }
            Command::Quit => true,
            Command::None => false,
        }
    })
}

/// A NUL-terminated UTF-16 path.
///
/// `std::os::windows` does not exist when this crate is type-checked on Linux,
/// so the conversion is behind a cfg. Windows paths really are UTF-16, hence
/// `encode_wide` there rather than a lossy round-trip through `String`.
#[cfg(windows)]
fn wide_path(path: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(not(windows))]
fn wide_path(path: &std::path::Path) -> Vec<u16> {
    path.to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// Open the config in whatever the user's `.toml` association is. Uses the
/// shell rather than hard-coding an editor.
fn open_in_editor(path: &std::path::Path) {
    let file = wide_path(path);
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

impl App {
    fn apply(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::ShowMenu {
                    candidates,
                    selected,
                } => {
                    let origin = Focus::capture();
                    let anchor = origin.anchor();
                    self.menu_origin = Some(origin);
                    self.popup.show(candidates, selected, anchor);
                }
                Action::MoveSelection { selected } => self.popup.set_selected(selected),
                Action::HideMenu => {
                    self.menu_origin = None;
                    self.popup.hide();
                }
                Action::Replace { backspaces, text } => self.replace(backspaces, &text),
            }
        }
        self.sync_hold_timer();
    }

    /// Commit a candidate — but only into the thing that produced the base
    /// character.
    ///
    /// This is the guard that keeps a feature from becoming a data-loss bug.
    /// `Replace` sends a Backspace before it sends the accent, and between the
    /// menu opening and the user choosing, they may have clicked elsewhere,
    /// selected a paragraph, or switched application entirely. Blind
    /// injection there deletes text nobody asked to delete — a whole selection,
    /// in the worst case — and drops the accent into the wrong window.
    fn replace(&mut self, backspaces: u8, text: &str) {
        match self.menu_origin.take() {
            Some(origin) => match origin.still_current() {
                Ok(()) => {
                    debug("committing into the original target");
                    inject::replace(backspaces, text);
                }
                Err(reason) => {
                    // Refusing beats destroying text in a window the user never
                    // pointed us at — but this is also the most likely thing to
                    // misfire, so say so loudly enough to be diagnosable.
                    note(&format!(
                        "nothing inserted: {reason} while the menu was open. \
                         If this happens every time, run with --debug and open an issue."
                    ));
                    debug(&format!("origin at open: {origin:?}"));
                    debug(&format!("focus now:      {}", focus::describe()));
                }
            },
            None => debug("commit with no recorded origin; ignored"),
        }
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

    /// Suspend the machine while an excluded application is in front, while a
    /// fullscreen game or presentation is running, or while the focused control
    /// looks like a password box.
    fn refresh_suspension(&mut self) {
        // Never re-evaluate while a menu is on screen. Suspending mid-flight
        // resets the machine, so the next keypress — the digit the user is
        // pressing to choose a candidate — gets forwarded and typed as a plain
        // character instead of selecting anything. The menu is already open;
        // let the user finish with it.
        if self.machine.is_menu_open() {
            return;
        }

        let hwnd = unsafe { GetForegroundWindow() };
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };

        if (hwnd, pid) != self.last_foreground {
            self.last_foreground = (hwnd, pid);
            self.excluded_app = foreground_exe(hwnd)
                .map(|exe| self.config.excludes(&exe))
                .unwrap_or(false);
        }

        // Checked every key-down rather than cached: focus moves between
        // controls inside one window without the foreground window changing,
        // which is exactly how you get from a username box to a password box.
        let password = focus::focused_field_is_password();
        let fullscreen = self.config.pause_in_games && focus::should_stand_down();
        let excluded = self.excluded_app || password || fullscreen;
        if excluded != self.machine.is_suspended() {
            debug(&format!(
                "suspended={excluded} (excluded-app={} password-field={password} \
                 fullscreen-or-presenting={fullscreen}) {}",
                self.excluded_app,
                focus::describe()
            ));
        }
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
        // Windows paths can exceed MAX_PATH. A short buffer here fails, and
        // the caller reads that as "not excluded" — so a game installed deep
        // in a long path would silently lose its exclusion, which is the one
        // case exclusions exist for.
        let mut buf = vec![0u16; 512];
        let mut path = None;
        for _ in 0..2 {
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0 {
                path = Some(String::from_utf16_lossy(&buf[..len as usize]));
                break;
            }
            buf = vec![0u16; 32_768];
        }
        CloseHandle(handle);
        path?.rsplit(['\\', '/']).next().map(|s| s.to_string())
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

    let key = keys::classify(info.vkCode, info.scanCode, is_down);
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
