"""PROTOTYPE: derive prototype-light.html from the dark prototype.html by colour mapping.

Usage: python3 prototype/make-light.py prototype/prototype.html prototype/prototype-light.html
"""
import re, sys

src, dst = sys.argv[1], sys.argv[2]
html = open(src).read()

# 1. Targeted edits where one dark hex plays two roles (fill vs text) in light.
targeted = [
    # amber stays the fill colour; text/links use a darker amber for contrast on white
    ("a{color:var(--amber)} a:hover{color:#FFC56B}", "a{color:var(--amber-t)} a:hover{color:#7A4A00}"),
    ("--amber:#F2A93B; --amber-ink:#1A1204;", "--amber:#F2A93B; --amber-t:#9A5F00; --amber-ink:#1A1204;"),
    ("input:{c:'#F2A93B',t:'#F2A93B',l:'Needs input'}", "input:{c:'#E39A22',t:'#9A5F00',l:'Needs input'}"),
    (".sess.on{background:#25262B;color:#fff}", ".sess.on{background:#E1E3E8;color:var(--text)}"),
    (".seg button.on{background:#2B2C32;color:#fff}", ".seg button.on{background:#FFFFFF;color:var(--text);box-shadow:0 1px 2px rgba(0,0,0,.12)}"),
    ("box-shadow:0 24px 64px rgba(0,0,0,.5)", "box-shadow:0 24px 64px rgba(0,0,0,.18)"),
    # icons whose stroke is amber: darker amber reads on light backgrounds
    ('stroke="#F2A93B" stroke-width="1.8"', 'stroke="#D18A16" stroke-width="1.8"'),
    ('stroke="#F2A93B" stroke-width="2"', 'stroke="#C27C0E" stroke-width="2"'),
    ("<title>Dailies — Prototype</title>", "<title>Dailies — Prototype (light)</title>"),
]
for old, new in targeted:
    if old not in html:
        sys.exit(f"missing: {old}")
    html = html.replace(old, new)

# 2. Every remaining dark hex -> its light counterpart (single pass, no chaining).
M = {
    # surfaces
    "#111214": "#F5F5F7", "#141518": "#EDEEF1", "#18191C": "#FFFFFF", "#1F2024": "#EEEFF2",
    "#0D0E10": "#FBFBFC", "#16171A": "#FAFAFB", "#0A0A0C": "#D3D5DA",
    "#1D1E22": "#E8E9EC", "#222328": "#EEEFF2", "#232429": "#FFF5E3",
    # lines
    "#26272C": "#E3E4E8", "#2E2F35": "#D9DADF", "#34353B": "#CBCDD3", "#2A2B30": "#DCDDE2",
    "#212227": "#ECEDF0", "#3A3B42": "#CBCDD3", "#5A5C64": "#A9ACB4",
    # text
    "#ECECEE": "#1C1D21", "#C9CBD1": "#3B3E46", "#A0A3AB": "#5F636C", "#8A8E97": "#73777F",
    "#B5B8BF": "#3B3E46", "#9DA1AA": "#6F737C", "#6B6F78": "#9A9EA6",
    # accents
    "#F2A93B": "#F2A93B", "#FFB955": "#E89A25", "#1A1204": "#1A1204",
    "#F2C77E": "#9A5F00", "#E39A5B": "#B85A16",
    "#6AA5FF": "#2F6FDB", "#8DBBFF": "#1F5FC4",
    "#46D39A": "#178A5C", "#FF8A8A": "#C93338", "#FF9A9A": "#C4363B",
    # boxes
    "#261D0E": "#FFF5E3", "#5A4419": "#EDCF94", "#F2D9A6": "#6B4A0F", "#4A3A22": "#EBD3A8", "#3A2C12": "#EBCB8B",
    "#221214": "#FDEDED", "#5A2A2C": "#EFB9BB", "#F5C6C6": "#8E2A2E", "#1E1314": "#FDF2F2", "#4A2A2C": "#EDC4C5",
    "#13281E": "#E7F6EE", "#22513A": "#A9DCC2", "#7BE3B5": "#157A50", "#2F6A4D": "#8FCDB0", "#B9E8D2": "#146B46",
    "#15233A": "#E6EFFF", "#27406A": "#B9D0F5",
    # diff
    "#12291C": "#E6F6EC", "#CDEFD9": "#1E5A3A", "#2E1517": "#FCEAEA", "#111A28": "#EEF4FF",
}
# light-only colours from the targeted edits pass through unchanged
for c in ["#7A4A00","#9A5F00","#C27C0E","#D18A16","#E1E3E8","#E39A22","#FFFFFF"]:
    M.setdefault(c, c)
upper = {k.upper(): v for k, v in M.items()}
pat = re.compile(r"#[0-9A-Fa-f]{6}\b")
missing = set()
def sub(m):
    k = m.group(0).upper()
    if k not in upper:
        missing.add(k)
        return m.group(0)
    return upper[k]
html = pat.sub(sub, html)
if missing:
    sys.exit(f"unmapped colours: {sorted(missing)}")

# 3. Banner so nobody mistakes it for the source of truth.
html = html.replace("<body>", "<body>\n<!-- PROTOTYPE: generated light variant of prototype.html. Do not edit by hand. -->", 1)
open(dst, "w").write(html)
print("wrote", dst)
