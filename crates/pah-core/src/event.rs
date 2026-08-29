//! The vocabulary shared between the platform backends and the state machine.

/// Modifier keys held at the moment of a key event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    /// Windows key / Super / Command.
    pub meta: bool,
    pub shift: bool,
}

impl Mods {
    /// Modifiers that mean "this is a shortcut, not typing". Shift is
    /// deliberately excluded: Shift+A is still typing an `A`.
    pub fn is_command_chord(&self) -> bool {
        self.ctrl || self.alt || self.meta
    }
}

/// What a key *means*, as classified by the platform backend.
///
/// The backend is responsible for turning a virtual-key code plus the active
/// keyboard layout into a `Char` (on Windows: `ToUnicodeEx`). The core never
/// guesses at layouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySym {
    /// A key that produces text.
    Char(char),
    Left,
    Right,
    Enter,
    Escape,
    Space,
    /// Anything else — F-keys, Backspace, Tab, modifiers on their own, ...
    Other,
}

/// One physical key event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    /// Stable identity of the physical key (a virtual-key code on Windows, an
    /// evdev keycode on Linux). Used to tell "same key still held" from
    /// "a different key was pressed".
    pub code: u32,
    pub sym: KeySym,
    pub mods: Mods,
}

impl KeyEvent {
    pub fn new(code: u32, sym: KeySym) -> Self {
        Self {
            code,
            sym,
            mods: Mods::default(),
        }
    }

    pub fn with_mods(mut self, mods: Mods) -> Self {
        self.mods = mods;
        self
    }
}

/// Input to the machine. `at` is milliseconds from an arbitrary but monotonic
/// origin — the backend supplies it, so tests can supply a fake clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    KeyDown {
        key: KeyEvent,
        at: u64,
    },
    KeyUp {
        key: KeyEvent,
        at: u64,
    },
    /// Called periodically by the backend so the machine can notice that the
    /// hold threshold has elapsed. There is no timer inside the core.
    Tick {
        at: u64,
    },
}

/// Whether the keystroke that produced this response should reach the
/// foreground application.
///
/// This has to be decided synchronously: on Windows the low-level keyboard
/// hook must return before the event is delivered, so the machine cannot
/// "think about it" asynchronously.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Forward,
    Swallow,
}

/// Side effects for the backend to perform, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Show the candidate popup anchored at the text caret.
    ShowMenu {
        candidates: Vec<String>,
        selected: usize,
    },
    /// Highlight a different candidate in an already-visible popup.
    MoveSelection {
        selected: usize,
    },
    HideMenu,
    /// Delete `backspaces` characters, then type `text`.
    ///
    /// The base character was already delivered to the application when the
    /// key first went down (see `docs/ARCHITECTURE.md` — "Why we let the base
    /// character through"), so committing a candidate means replacing it.
    Replace {
        backspaces: u8,
        text: String,
    },
}

/// The machine's answer to one event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub verdict: Verdict,
    pub actions: Vec<Action>,
}

impl Response {
    pub fn forward() -> Self {
        Self {
            verdict: Verdict::Forward,
            actions: Vec::new(),
        }
    }

    pub fn swallow() -> Self {
        Self {
            verdict: Verdict::Swallow,
            actions: Vec::new(),
        }
    }

    pub fn with(mut self, action: Action) -> Self {
        self.actions.push(action);
        self
    }
}
