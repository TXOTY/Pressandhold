# Security

This program installs a global keyboard hook. Structurally, it is
indistinguishable from a keylogger: it observes every keystroke you type into
every non-elevated window, and it can inject keystrokes of its own.

You should not run it because a README told you it was fine. This document
exists so you can check.

## What it does with your keystrokes

**Nothing is logged, buffered, persisted, or transmitted.** Concretely:

- There is no network code in the project. No socket, no HTTP client, no
  telemetry, no crash reporter, no update check. The dependency tree
  (`Cargo.lock`, 30 entries) contains serde, toml and `windows-sys` and nothing
  else that could open a connection.
- The process reads and writes exactly one file:
  `%APPDATA%\pressandhold\config.toml`.
- The most keystroke data held at once is **one character** — the base letter
  of a hold in progress — plus the candidate list currently on screen, which is
  cleared as soon as the popup hides.
- No keystroke is ever passed to a print or logging call.

You can verify all of this from outside: run it under Process Monitor and
Wireshark and you will see one file and zero packets. The claims above are the
kind that break loudly if they ever stop being true, which is the point of
stating them precisely.

## What it does *not* protect you from

**It sees your passwords as you type them.** It does not keep them. But it
decodes each keystroke into a character, and if you hold a key that has accents
(`a c e i l n o s u y z` and their capitals) it will draw a popup showing that
character's accent set — over a masked password field, in front of anyone
looking at your screen.

We suppress this where Windows lets us detect a password field:

| Context | Detected? |
| --- | --- |
| Win32 / WinForms password boxes (`ES_PASSWORD`) | Yes |
| Chromium, Electron, Firefox, WPF, Qt | **No** — they draw their own text and expose nothing to a window-style query |
| Terminals at a `sudo` or SSH prompt | **No** — echo-off is invisible from outside the process |
| UAC prompts, lock screen, Ctrl+Alt+Del, Windows Hello | Not applicable — these run on the secure desktop, where the hook is never called |
| Any elevated window | Not applicable — UIPI blocks the hook |
| Fullscreen games and presentations | Stood down entirely (`SHQueryUserNotificationState`) |

A `false` from our check means *unknown*, not *safe*. Full coverage needs UI
Automation focus events, which is tracked as an open issue.

Regardless of detection, the popup is created with
`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`, so it does not appear in
screen shares, recordings, or screenshots on Windows 10 2004 and later.

## Committing a candidate is a destructive edit

The base character is typed immediately and replaced later — see
`docs/ARCHITECTURE.md`, "Why we let the base character through". Choosing a
candidate therefore sends **Backspace** and then the accent.

If the target moved between the menu opening and your choice, that Backspace
would land on text you never meant to delete. So before injecting, we re-check
the foreground window, the caret-owning window, and the caret's screen
position; if any of them changed, nothing is injected at all.

The residual gap: when an application does not publish a caret position
(Chromium, Electron, Qt), a mouse click that moves the caret *within the same
control* is not detectable, and a commit will delete the character to the left
of the new position. If a selection is active, Backspace deletes the whole
selection. Do not choose from an accent menu after clicking somewhere else.

An abandoned menu closes itself after five seconds (`menu-timeout-ms`), so it
cannot sit waiting to commit into whatever you focus next.

## Deliberate limits

- **The daemon refuses to run as administrator.** Elevated, the hook would see
  and be able to inject into high-integrity windows, including credential
  prompts inside elevated applications. `--allow-elevated` exists but you
  should not use it, and the project will never ship an installer that
  elevates, a service, or a manifest with `uiAccess="true"` — that last one is
  a UIPI bypass, and it is the natural "make it work everywhere" answer.
- **One instance only**, enforced with a named mutex. Two hooks would each
  inject on commit, deleting an extra character from your document every time.
- **An unparseable config stands the daemon down** to plain key repeat rather
  than falling back to defaults, so a typo can never silently re-enable
  behaviour you turned off.
- `dwExtraInfo` carries a fixed signature on input we inject. It is a **hint,
  not a trust signal** — the constant is in public source and any process can
  stamp it. Nothing security-relevant is gated on it, and nothing should be.

## Things you should know before running it

- **Anti-cheat.** Kernel anti-cheat (EAC, BattlEye, Vanguard) treats a process
  that installs a keyboard hook *and* calls `SendInput` as an input-automation
  vector. You can be flagged or banned. Do not run this while playing
  competitive games.
- **Antivirus and SmartScreen** will flag an unsigned binary that hooks the
  keyboard, and they are not wrong to. Builds are not yet code-signed.
- **The tray icon is the off switch.** Right-click it to turn the accent menu
  off or quit entirely. It also shows the current mode in its tooltip, so
  "is this thing doing anything right now?" is answerable at a glance. If the
  tray fails to load, the daemon says so and keeps running — `pah set false`
  still works, and closing the console window still stops it.
- **`--debug` never logs keystrokes.** It reports window handles, focused
  control classes, and the decisions the hook made. The promise above has no
  debug-mode exemption, and the one place it would have been tempting — saying
  which character failed to commit — deliberately prints the reason instead.

## Verifying a build

Releases are built by GitHub Actions from a tagged commit with `--locked`, so
the dependency versions are the ones in the committed `Cargo.lock`.

Not yet done, and tracked as issues: Authenticode signing, build provenance
attestation, and a reproducible build recipe. **Reproducibility is the highest
value item on that list** — it is what turns "trust the maintainer" into
"verify this binary matches the source you just read", and for software of this
shape that difference is the whole argument.

Until then, the honest recommendation is: build it yourself. It takes one
command and about ninety seconds.

## Reporting a vulnerability

Open a GitHub security advisory on the repository (Security → Report a
vulnerability), which keeps the report private until a fix ships. Please do not
open a public issue for anything that lets a third party read keystrokes,
inject input, or escalate privilege.

Expect a first response within a week. This is a volunteer project; there is no
bounty.
