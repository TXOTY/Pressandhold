#!/usr/bin/env bash
# Change the site's address after the fact.
#
# The hostname is baked into the canonical link, the sitemap, robots.txt and the
# social-card URLs, so it cannot just live in one place. This rewrites all of
# them together and regenerates the security header, which depends on the page
# contents.
#
# Usage:  scripts/set-site-host.sh <old-host> <new-host>
#   e.g.  scripts/set-site-host.sh pressandhold.pages.dev pressandhold.example.com
set -euo pipefail

OLD="${1:?usage: set-site-host.sh <old-host> <new-host>}"
NEW="${2:?usage: set-site-host.sh <old-host> <new-host>}"
for v in OLD NEW; do
  eval "val=\$$v"
  val="${val#https://}"
  val="${val#http://}"
  eval "$v=\"\${val%/}\""
done

# Windows installs Python as `python`, not `python3`. Find whichever exists so
# this runs the same in Git Bash on Windows as it does on Linux and macOS.
PY="$(command -v python3 || command -v python || true)"
if [ -z "$PY" ]; then
  echo "Python is needed to rebuild the site's security header, but neither" >&2
  echo "python3 nor python is on PATH. Install Python and run this again." >&2
  exit 1
fi

# Only the places where the hostname is a real URL. DEPLOYING.md and the
# scripts mention hostnames as examples; rewriting those would quietly turn
# generic documentation into one person's setup.
FOUND=0
while read -r f; do
  sed -i.bak "s|${OLD}|${NEW}|g" "$f"
  rm -f "$f.bak"
  echo "  updated $f"
  FOUND=1
done < <(grep -rl "$OLD" docs README.md 2>/dev/null || true)

if [ "$FOUND" -eq 0 ]; then
  echo "Nothing mentioned ${OLD}. Check the spelling, or the site may still be"
  echo "on placeholders — run scripts/bootstrap-github.sh instead."
  exit 1
fi

# The security header names each inline script by fingerprint, and the page just
# changed, so the old fingerprints no longer match.
"$PY" scripts/csp-headers.py

echo
echo "Site is now ${NEW}. Commit and push, and the host redeploys."
echo "If the old address is still live, point it at the new one so links keep working."
