# pressandhold

**Hold a key on Windows and get the accent menu — à á â ä — the way macOS has
done it since 2011.**

An open-source recreation of macOS's `ApplePressAndHoldEnabled` for Windows,
with Linux planned. No alt codes, no character map, nothing to memorise: hold
the letter you already pressed and pick from what appears.

```
   ┌────┬────┬────┬────┬────┬────┬────┬────┐
   │ à  │ á  │ â  │ ä  │ æ  │ ã  │ å  │ ā  │
   │ 1  │ 2  │ 3  │ 4  │ 5  │ 6  │ 7  │ 8  │
   └────┴────┴────┴────┴────┴────┴────┴────┘
              typing a| ...
```

**[Download the beta](../../releases/latest)** ·
**[Setup guide](https://pressandhold.anthonyacevedo.dev/)** ·
**[Security](SECURITY.md)** ·
**[Architecture](docs/ARCHITECTURE.md)**

> **v0.1.0-beta.3.** The behaviour is tested and the Windows backend has been
> through a security review, but hardly anyone has run it yet. Read
> [SECURITY.md](SECURITY.md) before you do — this program reads every keystroke,
> and you should know exactly what it does with them.

---

## Why

macOS ships this. Windows does not, and on Linux it depends entirely on which
input method you happen to be running. People who move between platforms lose a
reflex they use dozens of times a day, and the Windows alternatives ask you to
memorise something first: `Alt+0233` for é, or a compose sequence, or a trip to
the character map.

Holding the key you already pressed asks you to memorise nothing.

## Install

Windows 10 or 11, 64-bit. Full walkthrough at **[pressandhold.anthonyacevedo.dev](https://pressandhold.anthonyacevedo.dev/)**.

```powershell
# Build it yourself — about 90 seconds, and you never have to trust a binary
git clone https://github.com/TXOTY/pressandhold
cd pressandhold
cargo build --release

.\target\release\pressandhold.exe    # the daemon; leave it running
```

Then hold `a` in Notepad. Or [download a build](../../releases/latest) — note
that it is unsigned, so SmartScreen will warn you, and it is right to.

## The macOS commands, translated

| macOS | here |
| --- | --- |
| `defaults read NSGlobalDomain ApplePressAndHoldEnabled` | `pah get` |
| `defaults write NSGlobalDomain ApplePressAndHoldEnabled -bool false` | `pah set false` |
| `defaults delete NSGlobalDomain ApplePressAndHoldEnabled` | `pah reset` |
| *(log out and back in)* | *(nothing — it already applied)* |

That last row is the one improvement over the original.

## Status

| Piece | State |
| --- | --- |
| `pah-core` — behaviour, tables, state machine | Working; 30 tests, no OS involved |
| `pah-cli` — the `pah` command | Working |
| `pah-win` — Windows daemon | Builds and runs; barely used |
| Linux IBus/Fcitx5 engine | Designed, not started |
| Tray icon, start-with-Windows | Working |
| Installer (per-user, no admin) | Working |
| Code signing | Not done — SmartScreen will warn |

Known rough edges are listed honestly in [CHANGELOG.md](CHANGELOG.md) and on the
[setup page](https://pressandhold.anthonyacevedo.dev/#status). Terminals are the worst of them.

## Help wanted

The behaviour lives in a crate with no operating system in it, and the Windows
backend type-checks on Linux and macOS. **You do not need a PC to work on the PC
part, and you do not need Rust to make the biggest contribution.**

- **[Verify the accent order on a real Mac](../../issues)** — ten minutes, no code.
  The candidate lists are right; the left-to-right order of `e`, `s` and `o` is
  not confirmed, and order is what the number keys map to.
- **Add your keyboard layout** — one TOML file. Spanish, French, German,
  Portuguese and the Nordic layouts are all unwritten.
- **Replace `ToUnicodeEx`** — it disturbs dead-key state, so `´` then `e` can
  break on international layouts. One function, clear test.
- **Build the Linux engine** — the largest open piece. The design is settled and
  the logic already passes its tests; what is missing is the IBus plumbing.

```sh
cargo test                                              # behaviour, no keyboard needed
cargo clippy -p pah-win --features portable-check --all-targets   # type-check Windows anywhere
cargo run -p pah-cli -- table us                        # every candidate list
```

## How it is put together

```
crates/pah-core   no OS calls, no clock, no threads — all the behaviour
crates/pah-cli    `pah`, the settings command
crates/pah-win    Windows: keyboard hook, popup, injection
data/*.toml       the accent candidate lists
docs/             architecture, contributing, and the site
scripts/          publish, generate the social card, build the CSP header
```

The site in `docs/` is static and deploys to Cloudflare Pages or GitHub Pages —
[DEPLOYING.md](DEPLOYING.md) covers both, and why running only one of them
matters.

The split is the point: the part that decides *what should happen* has no
platform in it, so it can be tested to death on a CI runner with no keyboard,
and the Linux backend reuses it verbatim.

Two decisions worth knowing before reading the code, both explained in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the base character is typed
immediately and *replaced* when you choose an accent (the alternative puts half a
second of latency on every vowel), and auto-repeat suppression is both the
mechanism behind the menu and — inverted — the entire implementation of the
`false` setting.

## Not affiliated with Apple

An independent reimplementation of a behaviour, written from scratch. No Apple
code involved; macOS is referenced only as the thing being matched.

## Licence

MIT OR Apache-2.0.
