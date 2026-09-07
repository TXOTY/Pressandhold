# Changelog

## 0.1.0-beta.1

First public build. Windows only; Linux is designed but not started.

### Works

- Hold a key with accents, get a popup; choose with `1`–`9`, arrow keys, Enter
  or Space; the base character is replaced with the accented one.
- `pah set true|false` switches between the accent menu and plain key repeat,
  the direct analogue of `ApplePressAndHoldEnabled`. Unlike macOS, it takes
  effect within a second — no logout, no restarting the app you are typing in.
- Auto-repeat of a held accent key is suppressed while the menu is pending.
- Per-application exclusions by executable name.

### Security work in this release

The Windows backend went through a full review before this build. See
[SECURITY.md](SECURITY.md). Fixed here:

- **Commits are verified against their origin.** Committing a candidate sends
  Backspace before the accent; if the foreground window, caret owner or caret
  position changed while the menu was open, nothing is injected. Previously a
  click elsewhere — or an active selection — could have had a keypress delete
  text the user never selected.
- **Menus time out** after five seconds, so one cannot sit open (for instance
  while an elevated window has focus and the hook is not being called) waiting
  to commit into whatever is focused next.
- **Password fields suppress the feature** where Windows exposes them
  (`ES_PASSWORD`), and the popup is excluded from screen capture with
  `WDA_EXCLUDEFROMCAPTURE`. Coverage is partial and the limits are documented.
- **The daemon refuses to run elevated** unless explicitly forced.
- **Single instance enforced** with a named mutex; two copies would have
  deleted an extra character on every commit.
- **An invalid config stands the daemon down** to plain key repeat instead of
  silently reverting to defaults and re-enabling behaviour the user turned off.
- **`GetAsyncKeyState` replaces `GetKeyState`** when decoding characters.
  `GetKeyState` reads the calling thread's message queue, and the hook thread
  never receives key messages, so Shift was invisible: holding `A` would have
  opened the lowercase menu and replaced the capital with `á`.
- **Popup state moved out of `GWLP_USERDATA`** into a thread-local. The old
  pointer was aliasing UB, and `GWLP_USERDATA` on a fixed window class name
  handed any process on the desktop a heap address out of this one.
- `WM_PAINT` now always validates its update region — the previous null-state
  path would have spun the message loop at 100% CPU.
- Long executable paths no longer silently defeat exclusions; foreground
  caching no longer trusts recyclable window handles.
- `ToUnicodeEx` is no longer called on key-up, halving its disturbance of the
  layout's dead-key state.
- The config file is written atomically, so the daemon's once-a-second poll
  cannot read a half-written file.
- Config path unified: the daemon previously fell back to the current working
  directory, which would have let a config file next to the exe drive a global
  keyboard hook.

### Known problems

- Never used in anger. This is the first build anyone has run.
- The accent table's ordering is unverified against a real Mac — help wanted.
- No tray icon, so closing the console window is the only way to stop it.
- Password detection does not cover Chromium, Electron, Firefox, WPF, Qt or
  terminals.
- `ToUnicodeEx` still perturbs dead-key state on international layouts.
- The hook callback does more work inline than it should; a slow foreground
  process can push it toward the 300 ms `LowLevelHooksTimeout`.
- Binaries are unsigned, so SmartScreen will warn.
