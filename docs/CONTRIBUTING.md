# Contributing

## Getting oriented

```sh
cargo test                    # everything that does not need Windows
cargo clippy --all-targets    # kept at zero warnings
cargo fmt
```

`cargo test` runs on Linux, macOS and Windows and covers all of the actual
behaviour. If you are changing what press-and-hold *does*, you should be able
to express it as a test in `crates/pah-core/tests/machine.rs` first.

## Verifying a layout

This is the single most useful thing anyone with a Mac can do.

1. Make sure the flag is on: `defaults read NSGlobalDomain ApplePressAndHoldEnabled`
   (absent or `1` both mean on).
2. Open TextEdit, select the layout you are documenting.
3. For each key, hold it and write down the candidates **in the order they
   appear left to right**. The order is what the `1`–`9` shortcuts map to, so
   it matters as much as the membership.
4. Compare against `data/accents.<layout>.toml` and open a PR with the
   corrections, saying which macOS version you were on.

Currently unconfirmed and specifically worth checking on the U.S. layout:
`e`, `s`, `o`.

To add a new layout, copy `data/accents.us.toml`, change `meta.id` and
`meta.windows_klids`, and add it to the `bundled` match in
`crates/pah-core/src/table.rs`.

Two rules the tests enforce:

- No key may have more than nine candidates while `1`–`9` is the selection
  mechanism.
- Every lowercase key with candidates needs an uppercase counterpart, or
  holding Shift does nothing.

## Working on the Windows backend

You do not need a Windows machine to work on the Windows backend:

```sh
cargo clippy -p pah-win --features portable-check --all-targets
```

`windows-sys` is nothing but type declarations, so the whole backend
type-checks on Linux and macOS. That catches every signature and arity mistake;
what it cannot catch is linking, and whether the thing actually behaves. CI runs
both the type-check and a real Windows build on every PR.

Things to know before you dig in:

- The hook procedure must return fast. Anything slow in there is felt as input
  lag across the entire desktop.
- Never swallow a keystroke you did not fully understand. When in doubt,
  forward it.
- A daemon running at normal privilege cannot see keystrokes going into an
  elevated window. That is Windows working as intended, not a bug to fix.
- Test in Notepad, a browser, VS Code and a terminal. They fail differently.

## Working on the Linux engine

Start with `docs/ARCHITECTURE.md` — "Linux: why an input method engine".
The IBus backend reuses `pah-core` unchanged; the work is the engine
plumbing and the popup, not the behaviour.

## Anything that touches keystrokes

Read [SECURITY.md](../SECURITY.md) first. Three rules that are not negotiable,
because they are the basis on which anyone agrees to run this:

1. **No keystroke may be logged, stored, or transmitted.** Not to a file, not to
   stdout, not to a crash reporter, not "just in debug builds". A CI job fails
   the build if a networking symbol or crate appears anywhere in the tree; do not
   work around it.
2. **Never inject without verifying the target.** `App::replace` re-checks the
   window and caret before sending a `Backspace`. A change that bypasses that
   check is a change that deletes users' text.
3. **The hook callback must stay fast.** Windows removes a hook that exceeds
   `LowLevelHooksTimeout` (300 ms), and until it does, every keystroke on the
   machine waits for us. No blocking cross-process calls, no I/O, no COM.

Two more that will bite you in review:

- **Do not panic on the hook path.** Release sets `panic = "abort"`, and
  unwinding out of `extern "system"` aborts anyway — so an `unwrap` in the wrong
  place takes the process down mid-keystroke and the user's keyboard goes strange
  with no explanation. Prefer `get()` and a graceful fallback over indexing.
- **Fail closed.** When something is unknown — an unparseable config, an app we
  cannot inspect — the safe answer is "do nothing", not "do the intrusive thing".

## Style

- Comments explain *why*, not *what*. If a line needs a comment saying what it
  does, rewrite the line.
- Every non-obvious decision that someone might later "fix" gets a comment
  saying why it is that way. The backspace-replace design and the
  forward-the-first-keystroke rule are both examples.
