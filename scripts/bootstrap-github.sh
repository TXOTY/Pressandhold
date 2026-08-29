#!/usr/bin/env bash
# Publish the repo and open the issues that make it contributable.
#
# Needs the GitHub CLI, authenticated:  gh auth login
# Usage:  scripts/bootstrap-github.sh <owner>/<repo>
set -euo pipefail

REPO="${1:?usage: bootstrap-github.sh <owner>/<repo>}"

git add -A
git diff --cached --quiet || git commit -m "pressandhold: initial public release"

gh repo create "$REPO" --public --source=. --remote=origin --push \
  --description "macOS-style press-and-hold accent menu for Windows and Linux"

gh repo edit "$REPO" --add-topic keyboard --add-topic accents --add-topic windows \
  --add-topic linux --add-topic rust --add-topic input-method --add-topic macos-parity

label() { gh label create "$1" --repo "$REPO" --color "$2" --description "$3" --force; }
label "good first issue" "7057ff" "Small, self-contained, well described"
label "help wanted"      "008672" "We would love someone to pick this up"
label "needs-a-mac"      "d4c5f9" "Requires a macOS machine to verify"
label "windows"          "1d76db" "Windows backend"
label "linux"            "0e8a16" "Linux backend"

issue() { gh issue create --repo "$REPO" --title "$1" --label "$2" --body "$3"; }

issue "Verify the U.S. accent ordering against a real Mac" "good first issue,help wanted,needs-a-mac" \
"\`data/accents.us.toml\` has the right *members* for each key, but the left-to-right
**order** of \`e\`, \`s\` and \`o\` is unconfirmed. Order is what the 1-9 shortcuts map to,
so it matters as much as membership — someone migrating from macOS will have the
positions in muscle memory.

**What to do**

1. On a Mac, confirm the flag is on: \`defaults read NSGlobalDomain ApplePressAndHoldEnabled\`
2. In TextEdit with the U.S. (ABC) layout, hold each of \`a c e i l n o s u y z\` and the
   uppercase forms.
3. Write down the candidates **in the order shown**.
4. Compare to \`data/accents.us.toml\` and open a PR with corrections.

Please say which macOS version you tested on. See docs/CONTRIBUTING.md -> \"Verifying a layout\"."

issue "Replace ToUnicodeEx with direct layout table reads" "help wanted,windows" \
"\`crates/pah-win/src/keys.rs\` calls \`ToUnicodeEx\` inside the keyboard hook to ask the
active layout what a key would type. That call **consumes pending dead-key state**, so on
layouts where \`´\` then \`e\` produces \`é\`, probing the \`´\` breaks the sequence.

We apply the usual call-it-twice mitigation, which is mostly-but-not-fully correct.

The real fix is to read the layout's own tables (\`KBDTABLES\` from the layout DLL) and never
call \`ToUnicodeEx\` in the hook path at all. Self-contained: it touches one function and has
a clear correctness test (type \`´e\` on a US-International layout and get \`é\`)."

issue "Add your keyboard layout" "good first issue,help wanted" \
"Only the U.S. layout ships today. Adding another is one TOML file.

1. Copy \`data/accents.us.toml\` to \`data/accents.<id>.toml\`
2. Set \`meta.id\`, \`meta.name\` and \`meta.windows_klids\` (the layout's KLID hex, e.g.
   \`0000040A\` for Spanish)
3. Fill in the candidates as macOS shows them for that layout
4. Register the id in the \`bundled\` match in \`crates/pah-core/src/table.rs\`
5. \`cargo test\` — the table tests will tell you if a list is too long or an
   uppercase counterpart is missing

Comment here with the layout you are taking so two people don't do the same one."

issue "Build the Linux IBus/Fcitx5 engine" "help wanted,linux" \
"The design is settled and written up in docs/ARCHITECTURE.md -> \"Linux: why an input
method engine\". Nobody has started the code.

The engine reuses \`pah-core\` **unchanged** — the behaviour is already implemented and
tested. The work is the engine plumbing and the popup, not the logic.

Notably, the IBus side does not need the \`Replace { backspaces }\` action at all: hold the
character in a preedit buffer and commit once, so there is no destructive backspace.

This is the largest open piece of the project. Comment here if you want to lead it."

issue "Shake down the Windows daemon in real applications" "windows,help wanted" \
"The backend type-checks and builds, but it has had very little real use. Known-different
behaviours to check, each in its own comment:

- Notepad and WordPad (plain Win32 caret — should be the happy path)
- Chrome / Edge / Firefox address bar and a textarea
- VS Code (Electron: no published caret, popup falls back to the mouse pointer)
- Windows Terminal / PowerShell (backspace semantics differ — may need an \`excluded-apps\` entry)
- Word and Outlook
- A game (should be excluded, or the held key must still repeat)

Report: app, Windows version, what you held, what appeared, what got typed."

echo
echo "Done. Next: open the repo and pin the layout-verification issue."
