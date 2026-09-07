#!/usr/bin/env python3
"""Render the social preview card (docs/og.png).

A link to this project without a preview image gets a blank grey box on
Twitter, Slack, Discord, LinkedIn and Mastodon — which is most of how anyone
would first see it. The card shows the one thing that explains the project
without any words: the accent popup itself.

Run:  python3 scripts/make-og-image.py
"""
from PIL import Image, ImageDraw, ImageFont

W, H = 1200, 630
BG        = (19, 19, 24)
SURFACE   = (27, 27, 34)
LINE      = (50, 50, 62)
INK       = (237, 236, 243)
MUTED     = (133, 131, 154)
ACCENT    = (110, 155, 255)

SERIF = "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"
MONO  = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
MONOB = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"

CANDIDATES = ["à", "á", "â", "ä", "æ", "ã", "å", "ā"]
SELECTED = 1  # highlight á, so the card shows a choice being made

img = Image.new("RGB", (W, H), BG)
d = ImageDraw.Draw(img)

f_glyph = ImageFont.truetype(SERIF, 54)
f_index = ImageFont.truetype(MONO, 18)
f_mark  = ImageFont.truetype(MONOB, 44)
f_sub   = ImageFont.truetype(SERIF, 34)
f_foot  = ImageFont.truetype(MONO, 21)


def centred(text, font, cx, cy, fill):
    l, t, r, b = d.textbbox((0, 0), text, font=font)
    d.text((cx - (r - l) / 2 - l, cy - (b - t) / 2 - t), text, font=font, fill=fill)


# --- the popup, drawn the way the program draws it ---
cell_w, cell_h, pad = 108, 128, 16
menu_w = cell_w * len(CANDIDATES) + pad * 2
menu_h = cell_h + pad * 2
mx, my = (W - menu_w) // 2, 128

d.rounded_rectangle([mx, my, mx + menu_w, my + menu_h], radius=22,
                    fill=SURFACE, outline=LINE, width=2)

for i, ch in enumerate(CANDIDATES):
    x = mx + pad + i * cell_w
    if i == SELECTED:
        d.rounded_rectangle([x + 4, my + pad, x + cell_w - 4, my + pad + cell_h],
                            radius=12, fill=ACCENT)
    fg = BG if i == SELECTED else INK
    sub = BG if i == SELECTED else MUTED
    centred(ch, f_glyph, x + cell_w / 2, my + pad + cell_h * 0.42, fg)
    centred(str(i + 1), f_index, x + cell_w / 2, my + pad + cell_h * 0.82, sub)

# --- the caret line, sat under the highlighted cell so the eye connects
# --- "pick this one" with "and caf| becomes café"
caret_y = my + menu_h + 46
sel_cx = mx + pad + SELECTED * cell_w + cell_w / 2
centred("caf", ImageFont.truetype(SERIF, 40), sel_cx - 14, caret_y, MUTED)
d.rectangle([sel_cx + 18, caret_y - 22, sel_cx + 21, caret_y + 18], fill=ACCENT)

# --- wordmark and line ---
centred("pressandhold", f_mark, W / 2, 452, INK)
centred("Hold a key for accents on Windows", f_sub, W / 2, 516, MUTED)
d.line([(W / 2 - 150, 556), (W / 2 + 150, 556)], fill=LINE, width=1)
centred("free · open source · the macOS behaviour, rebuilt", f_foot, W / 2, 585, MUTED)

img.save("docs/og.png", optimize=True)
print("wrote docs/og.png", img.size)
