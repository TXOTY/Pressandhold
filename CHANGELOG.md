# Changelog

## 0.1.0-beta.3

### Added

- **An installer.** `pressandhold-setup-<version>.exe`, built with Inno Setup.
  It installs **per-user and never asks for administrator**, which is not a
  stylistic choice: the daemon refuses to run elevated, and a conventional
  Program Files wizard would hand its own elevation to the app it launches at
  the end — producing an installer that appears to work and a program that
  will not start. Optional tasks for autostart, `pah` on PATH, and a desktop
  shortcut. The uninstaller stops the daemon, removes the autostart entry
  (a Run key pointing at a deleted exe would have Windows launching nothing
  every sign-in) and asks before touching your settings.
- CI compiles the installer on every pull request and the release build
  installs it silently, checks the files and registry entry landed, runs
  `pah get`, uninstalls, and checks it cleaned up after itself.
- **The first tests for the Windows backend.** `Focus::still_current` — the
  guard that decides whether a Backspace is safe to send — had its comparison
  split out from the capture it was welded to, and now has nine tests covering
  it, including the deliberate leniency where an app stops publishing a caret
  mid-menu. They run on the Windows CI job; the Linux type-check job cannot
  link against USER32 and so cannot run them.
- **`scripts/shakedown.ps1`**, for the parts that only exist on a real desktop.
  It checks what a machine can check by itself — that `pah` bind/undo
  round-trips, that `pah reset` is undoable, that the autostart Run value
  points at a file that is actually there — and walks through the rest one
  item at a time: each tray entry, autostart appearing in Task Manager, a
  capital A, and a fullscreen game. It backs up your settings first and puts
  them back afterwards, and writes a report to paste into an issue.

### Fixed

- **The hook-path hardening claimed in beta.1 had not actually been applied.**
  A reformat moved the code between writing the patch and applying it, the
  replacement silently matched nothing, and the tests did not cover those
  lines. `machine.rs` still had an `unreachable!` and two direct slice indexes
  on a path compiled with `panic = "abort"`. Applied for real this time.
- **The test that was supposed to cover that hardening did not.** It claimed to
  "bypass the parser's non-empty check" while building a one-element list, and
  exercised a path that was already bounds-checked — it passed identically with
  the hardening reverted. An empty candidate list turns out to be unreachable
  through the public API (the parser rejects one, and an empty override removes
  the key instead), so the real coverage now lives inside the crate where the
  private `State` can be built directly. Reverting either fix now fails four
  tests, at the two lines that were actually unsafe.
- **The tray's "Undo my last settings change" restored the file but the daemon
  kept running the old settings**, because the undo stamped the file's new
  mtime and the reload check compares against exactly that. The user was told
  it worked and nothing changed.
- **`pah reset` is now undoable.** It was the one destructive command that did
  not snapshot first.
- Removed a function whose only purpose was to keep two unused imports alive.
- `ARCHITECTURE.md` no longer lists the tray icon and autostart as deliberately
  not done, and `claim_single_instance` no longer explains itself by saying
  there is no tray icon.
- **`scripts/csp-headers.py` could not run on Windows at all.** It read the
  page with the locale encoding, so on a CP1252 machine it died on the first
  non-ASCII byte — in a script `bootstrap-github.sh` is meant to call from Git
  Bash on Windows. Reading and writing are now explicitly UTF-8, and the
  header is written with LF endings to match `.gitattributes`.
- **`bootstrap-github.sh` picked the first Python it found**, which on a
  machine with 3.8 first on PATH failed with `TypeError: 'type' object is not
  subscriptable` from inside a script the person running it did not write. It
  now looks for 3.9 or newer, falls back to the Windows `py` launcher, and
  says what it found if there is nothing suitable.
- `bootstrap-github.sh` no longer rewrites the placeholders inside
  `DEPLOYING.md`, which documents them — substituting there turned the
  instructions into a sentence about one specific host. Its commit message and
  suggested tag are read from `Cargo.toml` rather than hardcoded, having been
  three releases stale, and its seed issue asking for a tray icon now asks for
  the half that is still missing: a build with no console window, and
  somewhere for diagnostics to go.

## 0.1.0-beta.2

### Fixed

- **Pressing a number typed the digit instead of choosing a candidate.** The
  suspension check ran on every key-down, including the digit that selects from
  an open menu. When it flipped to "suspended" it reset the machine, the menu
  closed, and the digit was forwarded as ordinary text. Suspension is no longer
  re-evaluated while a menu is on screen.
- **The password-field check misfired.** It read the `ES_PASSWORD` style bit on
  whatever window had focus — but the low 16 bits of a window style are
  *class-specific*, so that bit means something else entirely on a button, a
  list box, or any custom control. A false positive silently disabled the whole
  feature. The check now applies only to `Edit` and RichEdit classes, where the
  bit means what we think it means.
- **Committing a candidate could refuse for no good reason.** The target check
  compared the caret position even when one of the two snapshots had no caret to
  report, which some applications do transiently. Caret position is now compared
  only when both snapshots have one; the window checks are unchanged.
- Refusing to commit now says *why* on the console instead of doing nothing.

### Added

- **A tray icon.** Toggle the accent menu, toggle Start with Windows, open the
  settings file, undo your last change, and quit. For a program that reads every
  keystroke, a visible one-click off switch is a security feature, not a
  convenience — SECURITY.md listed its absence as a real gap.
- **Start with Windows**, as a per-user `Run` entry. No elevation, no installer,
  no service, and it shows up in Task Manager's Startup tab so it can be turned
  off without us.
- **Automatic stand-down in fullscreen games and presentations**, via
  `SHQueryUserNotificationState`. Holding a key to move or cast no longer opens
  a popup, without anyone maintaining a list of game executables. Off with
  `pause-in-games = false`.
- **Your own key bindings.** A `[bindings]` section, or `pah bind e é è ê` from
  a terminal. `pah bind a off` switches the menu off for one key while leaving
  the rest alone — which is the belt-and-braces answer for WASD if you would
  rather not rely on game detection.
- **Rollback.** Every settings change snapshots the previous version; `pah
  history` lists them and `pah undo` steps back, including undoing an undo. The
  tray has the same thing. Changing a binding should not feel risky.
- `--debug` explains what the hook decided and why a commit was refused. It
  reports window handles, control classes and decisions — **never a character
  you typed**. The promise in SECURITY.md has no debug-mode exemption.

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
