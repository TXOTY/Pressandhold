#!/usr/bin/env bash
# Publish the repo, fill in the placeholders, and open the issues that make it
# contributable.
#
# Needs the GitHub CLI, authenticated:  gh auth login
# Usage:  scripts/bootstrap-github.sh <owner>/<repo> [site-host]
#
# site-host is where the page will actually live, e.g. pressandhold.dev or
# pressandhold.pages.dev. It ends up in the canonical URL, the sitemap, the
# social-card URLs and the JSON-LD, so getting it wrong means search engines
# crawl the wrong address. Defaults to GitHub Pages.
set -euo pipefail

REPO="${1:?usage: bootstrap-github.sh <owner>/<repo> [site-host]}"
OWNER="${REPO%%/*}"
NAME="${REPO##*/}"
SITE="${2:-${OWNER}.github.io/${NAME}}"
SITE="${SITE#https://}"
SITE="${SITE%/}"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"

# Windows installs Python as `python`, not `python3`, and often has several
# versions with an old one first on PATH. The site scripts use `list[str]`
# annotations and so need 3.9 or newer; picking the first interpreter that
# merely exists produces `TypeError: 'type' object is not subscriptable` from
# inside a script the person running this did not write and has no reason to
# debug. Find one that is actually new enough, and say so plainly if there
# isn't one.
# An array, not a string: the winner may be two words (`py -3`) or a path with
# a space in it (`/c/Program Files/...`), and neither survives a bare "$PY".
PY=()
VERSION_OK='import sys; sys.exit(0 if sys.version_info >= (3, 9) else 1)'
for candidate in python3 python; do
  path="$(command -v "$candidate" || true)"
  [ -n "$path" ] || continue
  if "$path" -c "$VERSION_OK" 2>/dev/null; then
    PY=("$path")
    break
  fi
done
# The Windows launcher can produce a newer one when PATH cannot.
if [ ${#PY[@]} -eq 0 ] && command -v py >/dev/null 2>&1; then
  if py -3 -c "$VERSION_OK" 2>/dev/null; then
    PY=(py -3)
  fi
fi
if [ ${#PY[@]} -eq 0 ]; then
  echo "Python 3.9 or newer is needed to rebuild the site's security header." >&2
  echo "Found:" >&2
  for candidate in python3 python; do
    path="$(command -v "$candidate" || true)"
    if [ -n "$path" ]; then
      echo "  $candidate -> $path ($("$path" --version 2>&1))" >&2
    fi
  done
  echo "Install a newer Python, or put one earlier on PATH, and run this again." >&2
  exit 1
fi
echo "==> Using ${PY[*]} ($("${PY[@]}" --version 2>&1))"

echo "==> Filling in placeholders for ${REPO} (pages at ${SITE})"
# __REPO__ and __SITE__ are placeholders so the tree can live anywhere until it
# has a home. Everything else in the repo is real.
#
# This script excludes itself. Bash reads a script incrementally as it runs, so
# rewriting it in place mid-execution can corrupt what runs next — and the
# placeholders it would rewrite are the ones inside these very sed expressions.
# DEPLOYING.md is skipped for a different reason: it *documents* the
# placeholders ("bootstrap-github.sh rewrites __REPO__ and __SITE__"), so
# substituting them there rewrites the instructions into a sentence about
# this one specific host, and the next person cannot tell what to pass.
SELF="./scripts/bootstrap-github.sh"
SKIP="./DEPLOYING.md"
grep -rl -e '__REPO__' -e '__SITE__' \
  --exclude-dir=.git --exclude-dir=target . |
  while read -r f; do
    case "$f" in "$SELF"|"$SKIP") continue ;; esac
    sed -i.bak -e "s|__REPO__|${REPO}|g" -e "s|__SITE__|${SITE}|g" "$f"
    rm -f "$f.bak"
  done
sed -i.bak "s|https://github.com/REPLACE-ME/pressandhold|https://github.com/${REPO}|" Cargo.toml
rm -f Cargo.toml.bak

echo "==> Regenerating the CSP header for the site"
# The CSP names each inline script by hash, so it has to be rebuilt whenever
# the page changes — including the placeholder substitution just done above.
"${PY[@]}" scripts/csp-headers.py

echo "==> Verifying before publishing"
cargo fmt --check
cargo test --locked -p pah-core -p pah-cli
cargo clippy --locked -p pah-win --features portable-check --all-targets -- -D warnings

echo "==> Publishing"
if git remote get-url origin >/dev/null 2>&1; then
  # The repository already exists. Graft onto whatever history is up there
  # rather than force-pushing over it — someone (probably you) has pushed
  # before, and a force-push would silently discard it.
  echo "    origin is already $(git remote get-url origin)"
  git fetch origin --quiet || true

  BRANCH="$(git symbolic-ref --short HEAD 2>/dev/null || echo main)"
  if git rev-parse --verify --quiet "origin/${BRANCH}" >/dev/null; then
    if ! git rev-parse --verify --quiet HEAD >/dev/null; then
      # Local branch has no commits of its own: adopt the remote history so
      # this becomes an ordinary commit on top instead of an unrelated one.
      echo "    local branch has no commits; basing on origin/${BRANCH}"
      git update-ref "refs/heads/${BRANCH}" "$(git rev-parse "origin/${BRANCH}")"
      git reset --mixed --quiet
    elif ! git merge-base HEAD "origin/${BRANCH}" >/dev/null 2>&1; then
      # Local and remote share no ancestor at all. This happens when the
      # working copy was committed before it was ever connected to the remote —
      # git then reports the branch as "behind" and refuses the push, which is
      # a confusing way to describe two unrelated histories.
      #
      # Move the branch pointer onto the remote history and keep the working
      # tree exactly as it is, so everything here lands as one ordinary commit
      # on top. Nothing on the remote is discarded and no file here changes.
      echo "    local history is unrelated to origin/${BRANCH}; re-basing onto it"
      echo "    (working tree untouched; the previous local commit is replaced"
      echo "     by one commit on top of the remote history)"
      git reset --mixed --quiet "origin/${BRANCH}"
    fi
  fi

  git add -A
  git diff --cached --quiet || git commit -m "pressandhold ${VERSION}"
  git push -u origin "HEAD:${BRANCH}"
else
  git add -A
  git diff --cached --quiet || git commit -m "pressandhold ${VERSION}"

  echo "==> Creating the repository"
  gh repo create "$REPO" --public --source=. --remote=origin --push \
    --description "Hold a key for accents on Windows — the macOS press-and-hold menu, rebuilt"
fi

# Topics are how people find a project on GitHub. They matter considerably more
# than any meta tag on the site.
# Also sets the description: on the already-exists path above, `gh repo create`
# never runs, so without this the repository keeps whatever blurb it was made
# with.
gh repo edit "$REPO" \
  --description "Hold a key for accents on Windows — the macOS press-and-hold menu, rebuilt" \
  --homepage "https://${SITE}/" \
  --add-topic keyboard --add-topic accents --add-topic diacritics \
  --add-topic windows --add-topic linux --add-topic rust \
  --add-topic input-method --add-topic keyboard-layout \
  --add-topic macos --add-topic unicode --add-topic productivity \
  --enable-issues --enable-discussions

if [ "$SITE" = "${OWNER}.github.io/${NAME}" ]; then
  echo "==> Turning on GitHub Pages"
  gh api -X POST "repos/${REPO}/pages" -f "build_type=workflow" 2>/dev/null \
    || echo "    (Pages may already be enabled, or needs enabling by hand in Settings → Pages)"
else
  echo "==> Site host is ${SITE}, not GitHub Pages."
  echo "    Leaving GitHub Pages off. If you are deploying to Cloudflare Pages,"
  echo "    delete .github/workflows/pages.yml so the same content is not live"
  echo "    on two domains — see DEPLOYING.md."
fi

label() { gh label create "$1" --repo "$REPO" --color "$2" --description "$3" --force; }
label "good first issue" "7057ff" "Small, self-contained, well described"
label "help wanted"      "008672" "We would love someone to pick this up"
label "needs-a-mac"      "d4c5f9" "Requires a macOS machine to verify"
label "no-rust-needed"   "fbca04" "Contributable without writing Rust"
label "windows"          "1d76db" "Windows backend"
label "linux"            "0e8a16" "Linux backend"
label "security"         "b60205" "Security or privacy"

EXISTING="$(gh issue list --repo "$REPO" --state all --limit 1 --json number --jq 'length' 2>/dev/null || echo 0)"
if [ "$EXISTING" != "0" ]; then
  echo "==> This repository already has issues; not opening the seed set again."
  echo "    Done. Site: https://${SITE}/   Repo: https://github.com/${REPO}"
  exit 0
fi

echo "==> Opening the seed issues"
issue() { gh issue create --repo "$REPO" --title "$1" --label "$2" --body "$3"; }

issue "Verify the U.S. accent ordering against a real Mac" "good first issue,help wanted,needs-a-mac,no-rust-needed" \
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

issue "Add your keyboard layout" "good first issue,help wanted,no-rust-needed" \
"Only the U.S. layout ships today. Adding another is one TOML file — no Rust needed
beyond one line.

1. Copy \`data/accents.us.toml\` to \`data/accents.<id>.toml\`
2. Set \`meta.id\`, \`meta.name\` and \`meta.windows_klids\` (the layout's KLID hex, e.g.
   \`0000040A\` for Spanish)
3. Fill in the candidates as macOS shows them for that layout
4. Register the id in the \`bundled\` match in \`crates/pah-core/src/table.rs\`
5. \`cargo test\` — the table tests will tell you if a list is too long or an
   uppercase counterpart is missing

Wanted: Spanish, French, German, Portuguese, Italian, Polish, Turkish, Nordic.
Comment with the layout you are taking so two people don't do the same one."

issue "Replace ToUnicodeEx with direct layout table reads" "help wanted,windows" \
"\`crates/pah-win/src/keys.rs\` calls \`ToUnicodeEx\` inside the keyboard hook to ask the
active layout what a key would type. That call **consumes pending dead-key state**, so on
layouts where \`´\` then \`e\` produces \`é\`, probing the \`´\` breaks the sequence.

We apply the usual call-it-twice mitigation, which is mostly-but-not-fully correct: it
restores state when a dead key was *pressed*, but not when a base character *consumes*
a pending one.

The real fix is to read the layout's own tables (\`KBDTABLES\` from the layout DLL) and never
call \`ToUnicodeEx\` in the hook path at all. Self-contained: it touches one function and has
a clear correctness test (type \`´e\` on US-International and get \`é\`).

Bonus: it also removes the largest chunk of work from the hook callback, which helps with
the \`LowLevelHooksTimeout\` concern below."

issue "Detect password fields in browsers and Electron apps" "help wanted,windows,security" \
"Today we suppress press-and-hold when the focused control is a classic Win32
\`ES_PASSWORD\` edit box (\`crates/pah-win/src/focus.rs\`). That covers Win32 and WinForms
and nothing else — Chromium, Electron, Firefox, WPF and Qt all draw their own text and
expose nothing to a window-style query.

The general mechanism is UI Automation: an \`IUIAutomationFocusChangedEventHandler\`
checking \`UIA_IsPasswordPropertyId\`.

Constraints that shape the design:

- UIA calls are cross-process COM and take tens to hundreds of milliseconds. They
  **cannot** run inside the hook callback. The handler must run on its own thread and
  publish a result the hook reads from an atomic.
- Chromium only builds its accessibility tree when a client asks for it, which imposes a
  real performance cost on the user's browser. That is a trade to document, not to make
  silently.
- Fail closed: an app that exposes no UIA tree is *unknown*, not *safe*.

Terminals remain undetectable by any means — echo-off is invisible from outside the
process. See SECURITY.md."

issue "Move work out of the keyboard hook callback" "help wanted,windows" \
"\`hook_proc\` in \`crates/pah-win/src/app.rs\` currently does all of this synchronously
before returning: character decoding via \`ToUnicodeEx\`, \`OpenProcess\` +
\`QueryFullProcessImageNameW\` on foreground change, \`GetGUIThreadInfo\` against the
*foreground* thread, popup show/hide/move, timer management, and \`SendInput\`.

Windows enforces \`LowLevelHooksTimeout\` (default 300 ms). Exceed it and the OS silently
stops calling the hook — the daemon looks dead for no reason. Worse, while we are near
the limit, **every keystroke on the machine waits for this process**. A hung foreground
app or a paging stall on \`OpenProcess\` turns into a system-wide input stall.

The hook should read cached state and return a verdict, nothing more. Everything else
moves behind a \`PostMessage\` to the existing message loop, with foreground and focus
state maintained by a \`SetWinEventHook\` on another thread."

issue "Run without a console window, and give diagnostics somewhere to go" "good first issue,help wanted,windows" "The tray icon landed in 0.1.0-beta.3, so there is now a visible, discoverable off
switch — which for software that installs a global keyboard hook is a **security**
feature, not a convenience.

The other half is still missing. The daemon is built as a console application, so a
console window is still part of the program and closing it still stops it.

Wanted: a \`#![windows_subsystem = \"windows\"]\` build so it needs no console at all.
The blocker is that diagnostics go to stderr today — see \`app::note\` in
\`crates/pah-win/src/app.rs\` — and with no console attached they would go nowhere.
They need a destination first: a log file under \`%LOCALAPPDATA%\`, the event log, or a
tray balloon for the few a user should actually see."

issue "Shake down the Windows daemon in real applications" "windows,help wanted" \
"The daemon builds and runs, but it has had very little real use. Known-different
behaviours to check, each in its own comment:

- Notepad and WordPad (plain Win32 caret — should be the happy path)
- Chrome / Edge / Firefox address bar and a textarea
- VS Code (Electron: no published caret, popup falls back to the mouse pointer)
- Windows Terminal / PowerShell (backspace semantics differ — likely needs an \`excluded-apps\` entry)
- Word and Outlook
- A mixed-DPI multi-monitor setup (there is no DPI-awareness manifest yet, so the popup
  is expected to land in the wrong place — confirming *how* wrong is useful)

Report: app, Windows version, what you held, what appeared, what got typed."

issue "Build the Linux IBus/Fcitx5 engine" "help wanted,linux" \
"The design is settled and written up in docs/ARCHITECTURE.md -> \"Linux: why an input
method engine\". Nobody has started the code.

The engine reuses \`pah-core\` **unchanged** — the behaviour is already implemented and
tested. The work is the engine plumbing and the popup, not the logic.

Notably, the IBus side does not need the \`Replace { backspaces }\` action at all: hold the
character in a preedit buffer and commit once. That means the entire class of
destructive-backspace problems documented in SECURITY.md simply does not exist on Linux.

This is the largest open piece of the project. Comment here if you want to lead it."

issue "Reproducible builds and code signing" "help wanted,security" \
"For software that is structurally indistinguishable from a keylogger, **reproducibility is
the highest-value trust investment available** — it is what converts \"trust the maintainer\"
into \"verify this binary matches the source you just read\".

Steps:

- \`[profile.release] trim-paths = \"all\"\`, an exact pinned toolchain in
  \`rust-toolchain.toml\`, \`--locked\` everywhere (done), and
  \`-Clink-arg=/Brepro\` so the MSVC linker stops embedding a timestamp
- A documented containerised build recipe so a third party can produce a byte-identical
  binary
- Pin GitHub Actions to commit SHAs rather than mutable tags
- \`cargo audit\` / \`cargo deny\` in CI, plus an SBOM

Separately: Authenticode signing. Unsigned means SmartScreen warns every downloader
forever with no reputation accruing, which for this project is close to fatal. Azure
Trusted Signing is the cheap route that satisfies the post-2023 hardware-key requirement.
Build provenance attestation is already wired up in \`.github/workflows/release.yml\`."

echo
echo "Done."
echo "  Site:   https://${SITE}/"
echo "  Repo:   https://github.com/${REPO}"
echo
echo "Next: pin the layout-verification issue, then tag the release:"
echo "  git tag \"v${VERSION}\" && git push origin \"v${VERSION}\""
