//! Behavioural tests for the press-and-hold state machine.
//!
//! These are written as "what a user does" rather than "what a function
//! returns", because the thing we are cloning is a behaviour, not an API.

use pah_core::{
    AccentTable, Action, Config, Event, KeyEvent, KeySym, Machine, Mode, Mods, Verdict,
};

const VK_A: u32 = 0x41;
const VK_B: u32 = 0x42;
const VK_1: u32 = 0x31;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;

fn table() -> AccentTable {
    let mut t = AccentTable::new();
    t.merge_toml(include_str!("../../../data/accents.us.toml"))
        .expect("bundled us table parses");
    t
}

fn machine() -> Machine {
    Machine::new(Config::default(), table())
}

fn down(m: &mut Machine, code: u32, sym: KeySym, at: u64) -> pah_core::Response {
    m.handle(Event::KeyDown {
        key: KeyEvent::new(code, sym),
        at,
    })
}

fn up(m: &mut Machine, code: u32, at: u64) -> pah_core::Response {
    m.handle(Event::KeyUp {
        key: KeyEvent::new(code, KeySym::Other),
        at,
    })
}

fn tick(m: &mut Machine, at: u64) -> Vec<Action> {
    m.handle(Event::Tick { at }).actions
}

/// Hold `a`, pick candidate 2 with the digit key: `á` replaces the `a`.
#[test]
fn hold_then_digit_replaces_the_base_character() {
    let mut m = machine();

    // The very first press always goes through, so typing never feels laggy.
    assert_eq!(
        down(&mut m, VK_A, KeySym::Char('a'), 0).verdict,
        Verdict::Forward
    );
    // ...but the OS auto-repeats that follow are eaten.
    assert_eq!(
        down(&mut m, VK_A, KeySym::Char('a'), 100).verdict,
        Verdict::Swallow
    );
    assert_eq!(
        down(&mut m, VK_A, KeySym::Char('a'), 200).verdict,
        Verdict::Swallow
    );

    assert!(
        tick(&mut m, 400).is_empty(),
        "menu must not open before the threshold"
    );

    let actions = tick(&mut m, 500);
    match &actions[..] {
        [Action::ShowMenu {
            candidates,
            selected: 0,
        }] => {
            assert_eq!(candidates[0], "à");
            assert_eq!(candidates[1], "á");
        }
        other => panic!("expected ShowMenu, got {other:?}"),
    }

    let r = down(&mut m, VK_1 + 1, KeySym::Char('2'), 900);
    assert_eq!(r.verdict, Verdict::Swallow);
    assert_eq!(
        r.actions,
        vec![
            Action::HideMenu,
            Action::Replace {
                backspaces: 1,
                text: "á".to_string()
            },
        ]
    );
    assert!(!m.is_menu_open());
}

/// A quick tap is an ordinary keystroke and produces no actions at all.
#[test]
fn tap_is_untouched() {
    let mut m = machine();
    assert_eq!(
        down(&mut m, VK_A, KeySym::Char('a'), 0).verdict,
        Verdict::Forward
    );
    let r = up(&mut m, VK_A, 80);
    assert_eq!(r.verdict, Verdict::Forward);
    assert!(r.actions.is_empty());
    assert!(
        tick(&mut m, 2000).is_empty(),
        "a released key must never open a menu"
    );
}

/// Releasing the key leaves the menu up — you get to take your time.
#[test]
fn menu_survives_key_release() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    assert!(m.is_menu_open());

    let r = up(&mut m, VK_A, 620);
    assert_eq!(
        r.verdict,
        Verdict::Forward,
        "key-up must reach the app or the key looks stuck"
    );
    assert!(m.is_menu_open());

    let r = down(&mut m, VK_RETURN, KeySym::Enter, 900);
    assert_eq!(
        r.actions[1],
        Action::Replace {
            backspaces: 1,
            text: "à".to_string()
        }
    );
}

#[test]
fn arrows_move_the_selection_and_clamp_by_default() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);

    // Left at position 0 is a no-op: nothing to redraw, nothing to send.
    let r = down(&mut m, VK_LEFT, KeySym::Left, 700);
    assert_eq!(r.verdict, Verdict::Swallow);
    assert!(r.actions.is_empty());

    let r = down(&mut m, VK_RIGHT, KeySym::Right, 750);
    assert_eq!(r.actions, vec![Action::MoveSelection { selected: 1 }]);

    let r = down(&mut m, VK_RETURN, KeySym::Enter, 800);
    assert_eq!(
        r.actions[1],
        Action::Replace {
            backspaces: 1,
            text: "á".to_string()
        }
    );
}

#[test]
fn wrap_selection_is_opt_in() {
    let cfg = Config {
        wrap_selection: true,
        ..Config::default()
    };
    let mut m = Machine::new(cfg, table());
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);

    let r = down(&mut m, VK_LEFT, KeySym::Left, 700);
    // "a" has 8 candidates, so wrapping left from 0 lands on the last one.
    assert_eq!(r.actions, vec![Action::MoveSelection { selected: 7 }]);
}

#[test]
fn escape_cancels_and_keeps_the_plain_letter() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);

    let r = down(&mut m, VK_ESCAPE, KeySym::Escape, 700);
    assert_eq!(r.verdict, Verdict::Swallow);
    assert_eq!(r.actions, vec![Action::HideMenu]);
    assert!(!m.is_menu_open());
}

/// Typing on through the menu must not eat the next letter.
#[test]
fn an_unrelated_letter_dismisses_the_menu_and_still_types() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);

    let r = down(&mut m, VK_B, KeySym::Char('b'), 700);
    assert_eq!(
        r.verdict,
        Verdict::Forward,
        "the 'b' must reach the application"
    );
    assert_eq!(r.actions, vec![Action::HideMenu]);

    // ...and that 'b' is now itself a hold candidate? No: 'b' has no accents.
    assert!(tick(&mut m, 1400).is_empty());
}

/// Out-of-range digits are ignored rather than closing the menu.
#[test]
fn digit_beyond_the_candidate_count_is_ignored() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0); // 8 candidates
    tick(&mut m, 600);

    let r = down(&mut m, VK_1 + 8, KeySym::Char('9'), 700);
    assert_eq!(r.verdict, Verdict::Swallow);
    assert!(r.actions.is_empty());
    assert!(m.is_menu_open());
}

/// Keys with no accents behave exactly as they always did, including repeat.
#[test]
fn keys_without_candidates_repeat_normally() {
    let mut m = machine();
    for at in [0, 100, 200, 300] {
        assert_eq!(
            down(&mut m, VK_B, KeySym::Char('b'), at).verdict,
            Verdict::Forward,
            "'b' has no accent list, so its auto-repeat must not be swallowed"
        );
    }
    assert!(tick(&mut m, 5000).is_empty());
}

/// Ctrl+A is a shortcut, not a held letter.
#[test]
fn modifier_chords_are_left_alone() {
    let mut m = machine();
    let key = KeyEvent::new(VK_A, KeySym::Char('a')).with_mods(Mods {
        ctrl: true,
        ..Default::default()
    });
    assert_eq!(
        m.handle(Event::KeyDown { key, at: 0 }).verdict,
        Verdict::Forward
    );
    assert!(tick(&mut m, 2000).is_empty());
}

/// Shift is not a chord: Shift+A is typing a capital A, which has its own list.
#[test]
fn shift_still_opens_the_uppercase_menu() {
    let mut m = machine();
    let key = KeyEvent::new(VK_A, KeySym::Char('A')).with_mods(Mods {
        shift: true,
        ..Default::default()
    });
    m.handle(Event::KeyDown { key, at: 0 });
    match &tick(&mut m, 600)[..] {
        [Action::ShowMenu { candidates, .. }] => assert_eq!(candidates[0], "À"),
        other => panic!("expected the uppercase menu, got {other:?}"),
    }
}

/// `ApplePressAndHoldEnabled = false`: get out of the way completely.
#[test]
fn repeat_mode_forwards_everything() {
    let cfg = Config {
        mode: Mode::RepeatCharacter,
        ..Config::default()
    };
    let mut m = Machine::new(cfg, table());
    for at in [0, 100, 200, 700, 1200] {
        let r = down(&mut m, VK_A, KeySym::Char('a'), at);
        assert_eq!(r.verdict, Verdict::Forward);
        assert!(r.actions.is_empty());
    }
    assert!(tick(&mut m, 3000).is_empty());
}

/// Flipping the mode takes effect immediately — no logout, no app restart.
#[test]
fn switching_to_repeat_mode_closes_an_open_menu() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    assert!(m.is_menu_open());

    let cfg = Config {
        mode: Mode::RepeatCharacter,
        ..Config::default()
    };
    assert_eq!(m.set_config(cfg), vec![Action::HideMenu]);
    assert!(!m.is_menu_open());
}

#[test]
fn suspending_for_an_excluded_app_disables_everything() {
    let mut m = machine();
    m.set_suspended(true);
    for at in [0, 100, 200] {
        assert_eq!(
            down(&mut m, VK_A, KeySym::Char('a'), at).verdict,
            Verdict::Forward
        );
    }
    assert!(tick(&mut m, 3000).is_empty());

    m.set_suspended(false);
    down(&mut m, VK_A, KeySym::Char('a'), 4000);
    assert!(
        !tick(&mut m, 4600).is_empty(),
        "must come back to life after the game closes"
    );
}

/// A held key that is interrupted by another key must not fire late.
#[test]
fn interleaved_key_cancels_the_pending_hold() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    down(&mut m, VK_B, KeySym::Char('b'), 100);
    assert!(
        tick(&mut m, 800).is_empty(),
        "the abandoned 'a' hold must not open a menu"
    );
}

/// Backends arm a one-shot timer from this rather than polling constantly.
#[test]
fn pending_hold_deadline_tracks_the_held_key() {
    let mut m = machine();
    assert_eq!(m.pending_hold_deadline(), None);

    down(&mut m, VK_A, KeySym::Char('a'), 1_000);
    assert_eq!(m.pending_hold_deadline(), Some(1_500));

    up(&mut m, VK_A, 1_100);
    assert_eq!(
        m.pending_hold_deadline(),
        None,
        "no timer needed once the key is up"
    );

    // A key with no candidates never arms a timer at all.
    down(&mut m, VK_B, KeySym::Char('b'), 2_000);
    assert_eq!(m.pending_hold_deadline(), None);
}

/// A menu that nobody interacts with must not sit there forever waiting to
/// commit into whatever window is focused next. This is the guard against the
/// UAC case: switch to an elevated window and the hook stops being called at
/// all, so no keystroke will ever arrive to close the menu.
#[test]
fn an_abandoned_menu_times_out() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    assert!(m.is_menu_open());

    assert!(tick(&mut m, 5_000).is_empty(), "not yet — opened at 600ms");
    assert_eq!(tick(&mut m, 5_600), vec![Action::HideMenu]);
    assert!(!m.is_menu_open());
}

#[test]
fn the_timeout_can_be_switched_off() {
    let cfg = Config {
        menu_timeout_ms: 0,
        ..Config::default()
    };
    let mut m = Machine::new(cfg, table());
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    assert!(tick(&mut m, 10_000_000).is_empty());
    assert!(m.is_menu_open());
}

/// The backend arms its timer from this, so an open menu has to report its
/// own deadline or the timeout would never fire.
#[test]
fn an_open_menu_reports_its_timeout_deadline() {
    let mut m = machine();
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    assert_eq!(m.pending_hold_deadline(), Some(5_600));
}

/// A candidate list can only be empty if someone builds a Machine by hand,
/// but this runs inside a keyboard hook compiled with panic = "abort": an
/// out-of-bounds index there kills the hook and the user's keyboard goes
/// strange with no explanation. Degrade instead of panicking.
#[test]
fn an_empty_candidate_list_cannot_panic_the_hook() {
    let mut t = AccentTable::new();
    // Bypasses the parser's non-empty check on purpose.
    t.merge_toml("schema = 1\n[candidates]\na = [\"x\"]")
        .unwrap();
    let mut m = Machine::new(Config::default(), t);
    down(&mut m, VK_A, KeySym::Char('a'), 0);
    tick(&mut m, 600);
    // Digit far past the end, then Enter — neither may panic.
    down(&mut m, VK_1 + 8, KeySym::Char('9'), 700);
    let r = down(&mut m, VK_RETURN, KeySym::Enter, 800);
    assert_eq!(r.verdict, Verdict::Swallow);
}
