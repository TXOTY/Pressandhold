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
            // Unreachable given the caller's match — but this runs inside a
            // low-level keyboard hook built with `panic = "abort"`, where a
            // panic kills the process mid-keystroke and the user's keyboard
            // just goes strange with no message. Degrade instead of asserting.
            return Response::forward();
        };
        let len = candidates.len();

        // Digit selection: 1..9 pick directly, matching macOS.
        if let KeySym::Char(c @ '1'..='9') = key.sym {
            let idx = (c as usize) - ('1' as usize);
            if let Some(text) = candidates.get(idx).cloned() {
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
                let Some(text) = candidates.get(*selected).cloned() else {
                    self.state = State::Idle;
                    return Response::swallow().with(Action::HideMenu);
                };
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

#[cfg(test)]
mod unconstructible_states {
    //! Coverage for the defensive branches in [`Machine::on_key_down_in_menu`].
    //!
    //! These branches cannot be reached through the public API. `State` is
    //! private, and the only route into `State::Menu` is [`Machine::on_tick`],
    //! which fills `candidates` from [`AccentTable::candidates`] — which never
    //! yields an empty slice, because `merge_toml` rejects an empty list and
    //! `apply_overrides` *removes* the key rather than storing one. `selected`
    //! starts at 0 and only moves through `step`, which stays inside `0..len`.
    //!
    //! The branches stay in anyway: this code runs inside a low-level keyboard
    //! hook built with `panic = "abort"`, where an out-of-bounds index takes
    //! the whole process down mid-keystroke and the user's keyboard simply
    //! stops behaving, with nothing on screen to say why. That is worth a
    //! bounds check. But "defends against the impossible" is a claim like any
    //! other, so these tests reach past the public API and actually run it.

    use super::*;

    fn machine() -> Machine {
        Machine::new(Config::default(), AccentTable::new())
    }

    fn key(code: u32, sym: KeySym) -> KeyEvent {
        KeyEvent::new(code, sym)
    }

    /// Put the machine in a Menu state the public API cannot produce.
    fn with_menu(candidates: &[&str], selected: usize) -> Machine {
        let mut m = machine();
        m.state = State::Menu {
            code: 0x41,
            candidates: candidates.iter().map(|s| s.to_string()).collect(),
            selected,
            opened_at: 0,
        };
        m
    }

    #[test]
    fn enter_on_an_empty_menu_closes_it_instead_of_panicking() {
        let mut m = with_menu(&[], 0);
        let r = m.handle(Event::KeyDown {
            key: key(0x0D, KeySym::Enter),
            at: 100,
        });
        assert_eq!(r.verdict, Verdict::Swallow);
        // Closed, and crucially no Replace action with nothing to replace by.
        assert_eq!(r.actions, vec![Action::HideMenu]);
        assert_eq!(m.state, State::Idle);
    }

    #[test]
    fn space_on_an_empty_menu_closes_it_instead_of_panicking() {
        let mut m = with_menu(&[], 0);
        let r = m.handle(Event::KeyDown {
            key: key(0x20, KeySym::Space),
            at: 100,
        });
        assert_eq!(r.actions, vec![Action::HideMenu]);
        assert_eq!(m.state, State::Idle);
    }

    /// `selected` past the end of a non-empty list — the other way the commit
    /// path could have indexed out of bounds.
    #[test]
    fn enter_with_a_stale_selection_closes_the_menu() {
        let mut m = with_menu(&["à", "á"], 7);
        let r = m.handle(Event::KeyDown {
            key: key(0x0D, KeySym::Enter),
            at: 100,
        });
        assert_eq!(r.verdict, Verdict::Swallow);
        assert_eq!(r.actions, vec![Action::HideMenu]);
        assert_eq!(m.state, State::Idle);
    }

    #[test]
    fn a_digit_on_an_empty_menu_is_ignored_and_the_menu_stays() {
        let mut m = with_menu(&[], 0);
        let r = m.handle(Event::KeyDown {
            key: key(0x31, KeySym::Char('1')),
            at: 100,
        });
        assert_eq!(r.verdict, Verdict::Swallow);
        assert!(r.actions.is_empty());
        assert!(
            m.is_menu_open(),
            "an ignored keystroke must not close the menu"
        );
    }

    #[test]
    fn arrows_on_an_empty_menu_do_not_move_or_panic() {
        for sym in [KeySym::Left, KeySym::Right] {
            let mut m = with_menu(&[], 0);
            let r = m.handle(Event::KeyDown {
                key: key(0x25, sym),
                at: 100,
            });
            assert_eq!(r.verdict, Verdict::Swallow);
            assert!(r.actions.is_empty());
            assert!(m.is_menu_open());
        }
    }

    /// The `let ... else` guard at the top of `on_key_down_in_menu`. Its caller
    /// has already matched `State::Menu`, so only a direct call can get here.
    #[test]
    fn the_menu_handler_forwards_when_called_without_a_menu() {
        let mut m = machine();
        assert_eq!(m.state, State::Idle);
        let r = m.on_key_down_in_menu(key(0x0D, KeySym::Enter), 100);
        assert_eq!(r.verdict, Verdict::Forward);
        assert!(r.actions.is_empty());
    }
}
