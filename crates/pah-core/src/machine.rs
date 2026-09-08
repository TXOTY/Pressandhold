//! The press-and-hold state machine.
//!
//! ```text
//!                 key down (has candidates)
//!    Idle ───────────────────────────────────► Holding
//!      ▲                                          │
//!      │ key up / Esc / unrelated key             │ tick, held >= hold_ms
//!      │                                          ▼
//!      └──────────── commit or cancel ────────  Menu
//! ```
//!
//! Two rules carry most of the behaviour:
//!
//! 1. The *first* key-down is always forwarded. Typing must not get slower
//!    because a feature might trigger 500 ms later.
//! 2. Every *subsequent* auto-repeat of that same key is swallowed. That is
//!    what stops `aaaaaaa` from appearing while the menu is on its way.

use crate::config::{Config, Mode};
use crate::event::{Action, Event, KeyEvent, KeySym, Response, Verdict};
use crate::table::AccentTable;

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Idle,
    Holding {
        code: u32,
        base: char,
        since: u64,
    },
    Menu {
        code: u32,
        candidates: Vec<String>,
        selected: usize,
        opened_at: u64,
    },
}

pub struct Machine {
    config: Config,
    table: AccentTable,
    state: State,
    /// Set by the backend when the foreground window changes. When true the
    /// machine forwards everything untouched.
    suspended: bool,
}

impl Machine {
    pub fn new(config: Config, table: AccentTable) -> Self {
        Self {
            config,
            table,
            state: State::Idle,
            suspended: false,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Replace the configuration at runtime. The CLI uses this so that
    /// toggling the mode takes effect immediately — unlike macOS, which needs
    /// you to restart the application or log out.
    pub fn set_config(&mut self, config: Config) -> Vec<Action> {
        self.config = config;
        self.reset()
    }

    /// Suspend for excluded applications (games, remote desktop clients).
    pub fn set_suspended(&mut self, suspended: bool) -> Vec<Action> {
        if self.suspended == suspended {
            return Vec::new();
        }
        self.suspended = suspended;
        self.reset()
    }

    /// When the pending hold will mature, if a key is currently being held.
    ///
    /// Backends use this to arm a one-shot timer instead of polling: there is
    /// no reason to wake up 40 times a second when nothing is held.
    pub fn pending_hold_deadline(&self) -> Option<u64> {
        match self.state {
            State::Holding { since, .. } => Some(since + self.config.hold_ms),
            State::Menu { opened_at, .. } if self.config.menu_timeout_ms > 0 => {
                Some(opened_at + self.config.menu_timeout_ms)
            }
            _ => None,
        }
    }

    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    pub fn is_menu_open(&self) -> bool {
        matches!(self.state, State::Menu { .. })
    }

    fn reset(&mut self) -> Vec<Action> {
        let was_open = self.is_menu_open();
        self.state = State::Idle;
        if was_open {
            vec![Action::HideMenu]
        } else {
            Vec::new()
        }
    }

    pub fn handle(&mut self, event: Event) -> Response {
        if self.suspended || self.config.mode == Mode::RepeatCharacter {
            // Nothing to do: this is exactly the stock OS behaviour, which is
            // the whole point of `ApplePressAndHoldEnabled = false`.
            let actions = self.reset();
            return Response {
                verdict: Verdict::Forward,
                actions,
            };
        }
        match event {
            Event::KeyDown { key, at } => self.on_key_down(key, at),
            Event::KeyUp { key, .. } => self.on_key_up(key),
            Event::Tick { at } => {
                let actions = self.on_tick(at);
                Response {
                    verdict: Verdict::Forward,
                    actions,
                }
            }
        }
    }

    fn on_key_down(&mut self, key: KeyEvent, at: u64) -> Response {
        match &self.state {
            State::Menu { code, .. } if *code == key.code => {
                // Auto-repeat of the key that opened the menu. Swallow it so
                // the app does not accumulate a row of base characters behind
                // the popup.
                Response::swallow()
            }
            State::Menu { .. } => self.on_key_down_in_menu(key, at),
            State::Holding { code, .. } if *code == key.code => {
                // OS auto-repeat while we are waiting for the hold threshold.
                Response::swallow()
            }
            _ => self.begin(key, at),
        }
    }

    fn on_key_down_in_menu(&mut self, key: KeyEvent, at: u64) -> Response {
        let State::Menu {
            candidates,
            selected,
            ..
        } = &mut self.state
        else {
            unreachable!("checked by caller");
        };
        let len = candidates.len();

        // Digit selection: 1..9 pick directly, matching macOS.
        if let KeySym::Char(c @ '1'..='9') = key.sym {
            let idx = (c as usize) - ('1' as usize);
            if idx < len {
                let text = candidates[idx].clone();
                self.state = State::Idle;
                return Response::swallow()
                    .with(Action::HideMenu)
                    .with(Action::Replace {
                        backspaces: 1,
                        text,
                    });
            }
            // Out of range: macOS ignores the keystroke and keeps the menu up.
            return Response::swallow();
        }

        match key.sym {
            KeySym::Left | KeySym::Right => {
                let forward = key.sym == KeySym::Right;
                let next = step(*selected, len, forward, self.config.wrap_selection);
                if next == *selected {
                    return Response::swallow();
                }
                *selected = next;
                Response::swallow().with(Action::MoveSelection { selected: next })
            }
            KeySym::Enter | KeySym::Space => {
                let text = candidates[*selected].clone();
                self.state = State::Idle;
                Response::swallow()
                    .with(Action::HideMenu)
                    .with(Action::Replace {
                        backspaces: 1,
                        text,
                    })
            }
            KeySym::Escape => {
                // Cancel. The base character stays — it was already typed.
                self.state = State::Idle;
                Response::swallow().with(Action::HideMenu)
            }
            _ => {
                // Any other key dismisses the menu and is then handled as a
                // completely normal keystroke.
                self.state = State::Idle;
                let mut response = self.begin(key, at);
                response.actions.insert(0, Action::HideMenu);
                response
            }
        }
    }

    /// A fresh keystroke with no menu open.
    fn begin(&mut self, key: KeyEvent, at: u64) -> Response {
        self.state = State::Idle;
        if key.mods.is_command_chord() {
            return Response::forward();
        }
        let KeySym::Char(base) = key.sym else {
            return Response::forward();
        };
        if self.table.candidates(base).is_some() {
            self.state = State::Holding {
                code: key.code,
                base,
                since: at,
            };
        }
        // Always forwarded — see rule 1 in the module docs.
        Response::forward()
    }

    fn on_key_up(&mut self, key: KeyEvent) -> Response {
        match &self.state {
            State::Holding { code, .. } if *code == key.code => {
                // Released before the threshold: an ordinary keystroke.
                self.state = State::Idle;
                Response::forward()
            }
            // Releasing the key does NOT close the menu; macOS leaves it up so
            // you can take your time choosing. The key-up itself still goes
            // through, otherwise the app thinks the key is stuck.
            _ => Response::forward(),
        }
    }

    fn on_tick(&mut self, at: u64) -> Vec<Action> {
        if let State::Menu { opened_at, .. } = self.state {
            let timeout = self.config.menu_timeout_ms;
            if timeout > 0 && at.saturating_sub(opened_at) >= timeout {
                self.state = State::Idle;
                return vec![Action::HideMenu];
            }
            return Vec::new();
        }
        let State::Holding { code, base, since } = self.state else {
            return Vec::new();
        };
        if at.saturating_sub(since) < self.config.hold_ms {
            return Vec::new();
        }
        // Re-read the table rather than caching it in the state: a config
        // reload mid-hold should take effect, not resurrect a stale list.
        let Some(candidates) = self.table.candidates(base).map(<[String]>::to_vec) else {
            self.state = State::Idle;
            return Vec::new();
        };
        self.state = State::Menu {
            code,
            candidates: candidates.clone(),
            selected: 0,
            opened_at: at,
        };
        vec![Action::ShowMenu {
            candidates,
            selected: 0,
        }]
    }
}

fn step(selected: usize, len: usize, forward: bool, wrap: bool) -> usize {
    if len == 0 {
        return 0;
    }
    match (forward, wrap) {
        (true, true) => (selected + 1) % len,
        (true, false) => (selected + 1).min(len - 1),
        (false, true) => (selected + len - 1) % len,
        (false, false) => selected.saturating_sub(1),
    }
}
