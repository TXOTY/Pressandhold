#!/usr/bin/env python3
"""Serve docs/ with its real _headers and drive the page in headless Chromium.

A Content-Security-Policy that names inline scripts by hash is exactly the sort
of thing that looks right in review and silently kills the page: the layout is
untouched, the keycap just stops responding. So this serves the site with the
headers it will actually be served with, holds the key, picks a candidate, and
asserts the field reads "café".

Note: if the machine running this cannot reach fonts.googleapis.com, the page
falls back to system fonts and the font-src part of the policy goes untested.
Everything else still is.

Needs Playwright:  pip install playwright && playwright install chromium
Run:               python3 scripts/verify-page.py
"""
import http.server, re, socketserver, threading, functools, pathlib, sys

hdrs = pathlib.Path("docs/_headers").read_text(encoding="utf-8")
CSP = re.search(r"Content-Security-Policy: (.+)", hdrs).group(1).strip()
EXTRA = {}
for line in hdrs.splitlines():
    m = re.match(r"\s{2}([A-Za-z-]+): (.+)", line)
    if m and m.group(1) != "Cache-Control":
        EXTRA[m.group(1)] = m.group(2).strip()

class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        for k, v in EXTRA.items():
            self.send_header(k, v)
        super().end_headers()
    def log_message(self, *a): pass

handler = functools.partial(H, directory="docs")
# Port 0: let the OS pick. A fixed port collides with a leftover server from a
# previous run and with parallel CI jobs.
socketserver.TCPServer.allow_reuse_address = True
srv = socketserver.TCPServer(("127.0.0.1", 0), handler)
PORT = srv.server_address[1]
BASE = f"http://127.0.0.1:{PORT}"
threading.Thread(target=srv.serve_forever, daemon=True).start()

from playwright.sync_api import sync_playwright

problems, console = [], []
with sync_playwright() as p:
    b = p.chromium.launch()
    page = b.new_page()
    page.on("console", lambda m: console.append((m.type, m.text)))
    page.on("pageerror", lambda e: problems.append(("pageerror", str(e))))
    page.goto(BASE + "/", wait_until="networkidle")

    # The demo JS builds the candidate cells. If CSP blocked the script, this is 0.
    cells = page.locator(".menu__cell").count()
    print("candidate cells built by inline JS:", cells)

    # Exercise the hold interaction end to end.
    page.hover("#key")
    page.mouse.down()
    page.wait_for_timeout(800)
    menu_open = page.locator("#menu.is-open").count()
    page.mouse.up()
    page.keyboard.press("2")
    field = page.locator("#field").inner_text()
    print("menu opened on hold:", bool(menu_open))
    print("field after pressing 2:", repr(field))

    # 404 handling
    r = page.goto(BASE + "/nope", wait_until="domcontentloaded")
    print("missing path status:", r.status if r else None)
    b.close()
srv.shutdown()

csp_errors = [t for lvl, t in console if "Content Security Policy" in t or "Refused to" in t]
print("CSP violations:", csp_errors if csp_errors else "none")
print("page errors:", problems if problems else "none")
ok = cells == 7 and menu_open and field.startswith("café") and not csp_errors and not problems
print("RESULT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
