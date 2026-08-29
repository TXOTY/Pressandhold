# pressandhold

`ApplePressAndHoldEnabled` for Windows and Linux.

Hold a vowel, get the accent menu. Pick one with `1`–`9` or the arrow keys.
Set it the other way and the key repeats instead, exactly like macOS with the
flag turned off.

```
   ┌────┬────┬────┬────┬────┬────┬────┬────┐
   │ à  │ á  │ â  │ ä  │ æ  │ ã  │ å  │ ā  │
   │ 1  │ 2  │ 3  │ 4  │ 5  │ 6  │ 7  │ 8  │
   └────┴────┴────┴────┴────┴────┴────┴────┘
              typing a| ...
```

## Status

| Piece | State |
| --- | --- |
| `pah-core` — behaviour, accent tables, state machine | working, 26 tests green |
| `pah-cli` — the `pah` command | working |
| `pah-win` — Windows daemon | reference implementation, **needs first compile on Windows** |
| Linux IBus/Fcitx5 engine | designed, not started — see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |

## Why

macOS ships this. Windows does not, and on Linux it depends entirely on which
input method you happen to be running. People who move between platforms lose
a reflex they use dozens of times a day. The compose key exists but is a
different gesture with a different mental model — this is specifically the
*hold the key you already pressed* behaviour.

## Try it

Everything except the OS integration builds and runs anywhere:

```sh
cargo test              # the behaviour, exercised without a keyboard
cargo run -p pah-cli -- table us     # what will pop up for each key
cargo run -p pah-cli -- help
```

On Windows:

```sh
cargo build --release
target\release\pressandhold.exe      # the daemon; leave it running
target\release\pah.exe set false     # switch to repeat-character
target\release\pah.exe set true      # back to the accent menu
```

Changes apply within a second. No logout, no restarting the app you are
typing into — the one thing about the macOS original that everybody
complains about.

## The macOS commands, translated

| macOS | here |
| --- | --- |
| `defaults read NSGlobalDomain ApplePressAndHoldEnabled` | `pah get` |
| `defaults write NSGlobalDomain ApplePressAndHoldEnabled -bool false` | `pah set false` |
| `defaults delete NSGlobalDomain ApplePressAndHoldEnabled` | `pah reset` |
| *(restart required)* | *(not required)* |

## Layout

```
crates/pah-core   no OS calls, no clock, no threads — all the behaviour
crates/pah-cli    `pah`, the settings command
crates/pah-win    Windows: keyboard hook, popup, injection
data/*.toml       the accent candidate lists
docs/             architecture and contributor notes
```

The split is the point: the part that decides *what should happen* has no
platform in it, so it can be tested to death on a CI runner with no keyboard,
and the Linux backend gets to reuse it verbatim.

## Help wanted

- **Verify the accent tables against a real Mac.** Membership is believed
  right; ordering of `e`, `s` and `o` is not confirmed. See
  [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md).
- **First Windows compile and shakedown** of `pah-win`.
- **The IBus engine.** The design is written down; nobody has started it.
- **Non-US layouts.** One TOML file each.

## Licence

MIT OR Apache-2.0.
