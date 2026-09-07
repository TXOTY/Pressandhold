# Architecture

## The shape

```
        ┌──────────────────────────────────────────────┐
        │                  pah-core                     │
        │   Event ──► Machine ──► (Verdict, [Action])   │
        │   no OS, no clock, no threads, no I/O         │
        └───────▲──────────────────────┬────────────────┘
                │                      │
    KeyDown/KeyUp/Tick        ShowMenu/MoveSelection/
                │             HideMenu/Replace
        ┌───────┴──────────────────────▼────────────────┐
        │  pah-win (WH_KEYBOARD_LL, GDI popup, SendInput)│
        │  pah-ibus  (planned: IBus engine, GTK popup)   │
        └───────────────────────────────────────────────┘
```

A backend does three things and nothing else: classify a raw key event,
hand it to the machine, and carry out the actions it gets back. Every
decision — when the menu opens, what is in it, what a keystroke means while
it is open — lives in `pah-core` where it can be tested.

## Why we let the base character through

The first press of `a` is **forwarded immediately**, so an `a` appears in the
document. Only when a candidate is chosen do we send `Backspace` and then the
accented character.

The alternative — swallow the keystroke, wait 500 ms, then type either the
base or the accent — is what people usually reach for first, and it is wrong.
It puts half a second of latency on every single vowel. Typing must never get
slower because a feature *might* trigger later.

macOS does the same thing: hold `a` and you can see the plain `a` sitting
there under the popup.

The cost is that committing a candidate means a `Backspace`, which is
destructive in the wrong place. Three consequences:

- Auto-repeats of the held key must be swallowed, or there is more than one
  character to delete and we would only remove one.
- In an application that treats `Backspace` specially (a vim-mode editor in
  normal mode, a terminal at a shell prompt with no line editing), the replace
  can misfire. That is what `excluded-apps` is for.
- **The target must be re-verified before injecting.** Between the menu opening
  and the user choosing, they can click elsewhere, select a paragraph, or switch
  application. A blind `Backspace` there deletes text nobody asked to delete —
  an entire selection, in the worst case — and drops the accent into the wrong
  window. `focus.rs` snapshots the foreground window, the caret-owning window
  and the caret's screen position when the menu opens, and `App::replace`
  injects nothing if any of them moved.

  This is the single most important safety property in the Windows backend, and
  it is the one that does not exist on Linux at all: an IBus engine commits from
  a preedit buffer, so there is no destructive edit to guard.

## Auto-repeat suppression

Windows delivers held keys as a stream of `WM_KEYDOWN` with no flag saying
"this is a repeat". The machine infers it: a key-down for the key it already
believes is held *is* a repeat, and gets swallowed. The key-up resets it.

This is also the entire implementation of the `false` setting, seen from the
other side — in `RepeatCharacter` mode nothing is swallowed at all and the OS
behaves exactly as it did before the daemon was running.

## Timing

There is no timer in the core. `Machine::pending_hold_deadline()` reports when
the current hold will mature and the backend arms a one-shot OS timer for
precisely that long. Nothing wakes up while you are not holding a key, which
matters for a process that is running all day on a laptop.

## Layout matching

`data/*.toml` carries `windows_klids` so a future version can pick the right
table from the active keyboard layout instead of trusting the config file.
Not wired up yet: v0.1 loads whatever `tables` says.

## The dead-key problem

`ToUnicodeEx` is how we ask the active layout what a virtual-key code would
type. It has a well-known flaw: calling it consumes any pending dead-key
state, so on layouts where `´` then `e` produces `é`, probing the `´` breaks
the sequence. `keys.rs` applies the usual mitigation (call it again to push
the dead key back), which is *mostly* right and definitely not fully right.

The real fix is to read the layout's own tables (`KBDTABLES` via the layout
DLL) and never call `ToUnicodeEx` in the hook at all. That is a meaty,
self-contained contribution for someone who enjoys this sort of thing.

## Linux: why an input method engine

Three approaches were considered.

**X11 only (`XInput2` + `XTEST`).** Easiest to write, and it can find the
caret. It also abandons every Wayland user, which in 2026 is most of them.
Rejected.

**A root daemon on `evdev` + `uinput`.** Display-server agnostic, works under
Wayland, needs no per-app cooperation. But it needs root or membership of the
`input` group, it sees scancodes rather than characters (so it has to
reimplement layout handling), and it has no idea where the text caret is, so
the popup can only appear near the mouse. Kept as a fallback for kiosk and
embedded setups.

**An IBus/Fcitx5 engine.** The engine sits in the text input path itself. It
receives key events *before* the application, can suppress them cleanly, can
commit arbitrary text without synthesising `Backspace`, gets told where the
caret is, and works identically on X11 and Wayland across GNOME and KDE. It
is the only approach that gets all of those.

The cost is real: the user has to add the input method and select it, which
is a worse first-run experience than "run this binary". That is the trade we
are making, and it is why Windows came first — a working Windows build proves
the behaviour is right before anyone spends weeks inside IBus.

The engine will not use the `Replace { backspaces }` action at all: on that
side we can hold the character in a preedit buffer and commit once. The
action stays in the vocabulary because Windows needs it; the IBus backend
simply implements it as "replace the preedit".

## Things deliberately not done in v0.1

- No tray icon, no installer, no autostart. A single binary you run.
- No per-application tables.
- No mouse interaction with the popup — keyboard only, like macOS.
- No IME/preedit awareness on Windows. Holding a vowel while composing CJK
  text will misbehave.
