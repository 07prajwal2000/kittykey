"""KittyKey art: writes svg/, out/*.png, out/kittykey.ico, preview.png, preview-idle.png.

Run: python art/build.py   (needs headless Chrome and ImageMagick's `magick`)
"""
import os
import struct
import subprocess
import sys
import tempfile
import zlib
from collections import Counter
from pathlib import Path

ART = Path(__file__).resolve().parent
SVG, OUT = ART / "svg", ART / "out"
CHROME = os.environ.get("CHROME", r"C:\Program Files\Google\Chrome\Application\chrome.exe")

INK = "#4b3352"  # outline: soft plum, never pure black
W = 6            # outline width, same everywhere
BLUSH = "#ff7f98"


# ---------- primitives ----------
def el(tag, fill="none", stroke=INK, sw=W, extra="", **a):
    attrs = " ".join(f'{k}="{v}"' for k, v in a.items())
    s = f' stroke="{stroke}" stroke-width="{sw}"' if stroke else ""
    return f'<{tag} {attrs} fill="{fill}"{s} {extra}/>'


def oval(cx, cy, rx, ry, fill, stroke=INK, sw=W, rot=0, op=1):
    extra = f'transform="rotate({rot} {cx} {cy})"' if rot else ""
    if op != 1:
        extra += f' opacity="{op}"'
    return el("ellipse", fill, stroke, sw, extra, cx=cx, cy=cy, rx=rx, ry=ry)


def path(d, fill="none", stroke=INK, sw=W, extra=""):
    return el("path", fill, stroke, sw, extra, d=d)


def line(d, sw=W, color=INK):
    return path(d, "none", color, sw)


def both(fn):
    """Draw the left side, mirror it for the right. Light stays put: only shapes mirror."""
    s = fn()
    return s + f'<g transform="translate(256 0) scale(-1 1)">{s}</g>'


def shaded(uid, shape, fill, shade, light, inner=""):
    """Cel-shaded blob, lit from the top left: fill, shadow crescent, highlight, outline."""
    geo = shape.replace("/>", "")
    return (
        f'<clipPath id="{uid}">{geo}/></clipPath>'
        f'{geo} fill="{shade}"/>'
        f'<g clip-path="url(#{uid})">'
        f'<g transform="translate(-7 -9)">{geo} fill="{fill}"/></g>'
        f'{oval(86, 62, 22, 11, light, None, rot=-32)}{inner}</g>'
        f'{geo} fill="none" stroke="{INK}" stroke-width="{W}" stroke-linejoin="round"/>'
    )


HEAD = "M128 40C180 40 207 66 207 105C207 143 176 163 128 163C80 163 49 143 49 105C49 66 76 40 128 40Z"
BODY = "M128 128C172 128 186 160 188 196C190 214 176 218 128 218C80 218 66 214 68 196C70 160 84 128 128 128Z"


# ---------- face ----------
def eye(cx, cy, mode, lid=INK, rx=12.5, ry=15.5):
    if mode == "shut":
        return line(f"M{cx - 13} {cy}Q{cx} {cy + 13} {cx + 13} {cy}", W, lid)
    if mode == "happy":
        return line(f"M{cx - 14} {cy + 6}Q{cx} {cy - 14} {cx + 14} {cy + 6}", 7, lid)
    white = ""
    if mode == "glance":  # side-eye: white shows on the right, pupil and glints slide left
        white = oval(cx, cy, rx + 4, ry + 3, "#fff", INK, 3.5)
        cx, rx, ry = cx - 6, rx - 1.5, ry - 1
    return (
        white + oval(cx, cy, rx, ry, "#3a2342", None)
        + oval(cx - 4, cy - 6, 5.2, 5.8, "#fff", None)
        + oval(cx + (-3 if white else 4.5), cy + 6.5, 2.6, 2.6, "#fff", None)
    )


def eyes(mode, y=104, dx=34, lid=INK):
    return eye(128 - dx, y, mode, lid) + eye(128 + dx, y, mode, lid)


def blush(y=128, dx=54):
    return oval(128 - dx, y, 12, 7, BLUSH, None, op=0.65) + oval(128 + dx, y, 12, 7, BLUSH, None, op=0.65)


def cat_mouth(y):
    return line(f"M115 {y}Q121.5 {y + 9} 128 {y}Q134.5 {y + 9} 141 {y}", 4.5)


def smile(y, hw=13, d=10):
    return line(f"M{128 - hw} {y}Q128 {y + d} {128 + hw} {y}", 5)


# ---------- characters ----------
# Each returns (behind_head, head_inner, face_on_top).
def kitty(c, mode, move):
    ears = both(lambda: path("M58 90Q50 30 66 20Q82 18 116 48Z", c["fill"], extra='stroke-linejoin="round"')
                + path("M68 62Q65 37 71 34Q78 33 94 47Z", "#ffb3b8", None))
    inner = (path("M119 36Q128 34 137 36Q133 66 128 66Q123 66 119 36Z", c["mark"], None)
             + both(lambda: path("M94 40Q104 39 108 41Q108 62 104 62Q99 62 94 40Z", c["mark"], None))
             + oval(128, 134, 31, 21, "#fff0d8", None))
    face = (eyes(mode) + blush()
            + path("M121 119Q128 116 135 119Q133 126 128 127Q123 126 121 119Z", "#e8607a", INK, 3)
            + cat_mouth(130)
            + both(lambda: line("M57 112L36 108M58 126L38 131", 4)))
    return ears, inner, face


def puppy(c, mode, move):
    inner = (oval(162, 100, 27, 29, c["mark"], None, rot=15)
             + oval(128, 138, 35, 26, "#fff6e6", None))
    droop = "M84 46C54 36 24 62 24 100C24 130 40 140 54 132C68 122 70 90 92 66Z"
    perked = "M84 46C62 22 28 12 17 34C8 56 24 82 44 80C62 78 70 62 94 64Z"
    ears = both(lambda: path(perked if move else droop, c["ear"], extra='stroke-linejoin="round"'))
    face = (eyes(mode) + blush(130, 56)
            + path("M128 140V147", "none", INK, 4.5)
            + (path("M115 147Q113 178 128 178Q143 178 141 147Z", "#ff8097", INK, 4.5) + line("M128 152V166", 3.5)
               if move else path("M119 148Q119 161 128 161Q137 161 137 148Z", "#ff8097", INK, 4))
            + line("M113 145Q120 152 128 146Q136 152 143 145", 4.5)
            + oval(128, 128, 12, 9, "#4b3352", None) + oval(124, 125, 3.5, 2.5, "#fff", None))
    return "", inner, ears + face  # floppy ears hang in front of the head


def bunny(c, mode, move):
    def ear():
        return (oval(94, 48, 19, 35, c["fill"], rot=-12)
                + oval(94, 47, 8.5, 24, "#ffb3c4", None, rot=-12))

    ears = both(ear)
    if move:  # right ear: up from the head, then its top flops over and outward
        ears = (ear()
                + path("M146 66C145 38 148 17 168 16C190 15 215 34 216 54C217 70 198 72 192 60C188 50 180 44 172 45"
                       "C171 52 173 60 175 68Z", c["fill"], extra='stroke-linejoin="round"')
                + path("M183 36C194 37 207 48 207 57C206 64 200 63 197 56C194 48 189 42 183 36Z", "#ffb3c4", None)
                + line("M172 45Q164 40 160 32", 4.5))
    up = -5 if move else 0
    nose = (path("M121 121Q128 118 135 121Q132 128 128 128Q124 128 121 121Z", "#ff7f98", INK, 3)
            + path("M122 137H134V146Q134 149 131 149H125Q122 149 122 146Z", "#fff", INK, 3)
            + line("M128 138V148", 2.5) + cat_mouth(131))
    face = eyes(mode) + blush() + f'<g transform="translate(0 {up})">{nose}</g>'
    if move:
        face += both(lambda: line("M104 110L114 117L103 122", 4.5))
    return ears, "", face


def panda(c, mode, move):
    dark = c["paw"]
    ears = both(lambda: oval(70, 50, 28, 28, dark) + oval(71, 52, 11, 11, "#7a6684", None))
    inner = both(lambda: oval(92, 108, 24, 29, dark, None, rot=35))
    face = (eyes(mode, lid="#fff") + blush(137, 56)
            + oval(128, 125, 10, 7, INK, None) + line("M128 130V135", 4)
            + ("" if move else cat_mouth(135)))
    return ears, inner, face


def frog(c, mode, move):
    bumps = both(lambda: oval(84, 58, 34, 34, c["fill"]))
    face = ""
    for x in (84, 172):
        if mode == "shut":
            face += line(f"M{x - 17} 60Q{x} 76 {x + 17} 60")
        elif mode == "happy":
            face += eye(x, 60, mode)
        else:
            look = 9 if mode == "glance" else 0
            face += oval(x, 60, 22, 22, "#fff", INK, 4) + eye(x - look, 62, "open", rx=12, ry=14)
    face += (blush(119, 55)
             + line("M94 122Q128 150 162 122", 5.5)
             + oval(119, 103, 3, 3.5, INK, None) + oval(137, 103, 3, 3.5, INK, None))
    if move:
        face += (path("M104 128Q128 138 152 128C150 142 144 146 144 160C146 190 110 190 112 160C112 146 106 142 104 128Z",
                      "#ff7f98", INK, 5, 'stroke-linejoin="round"')
                 + line("M128 142V168", 4, "#d9526f"))
    lids = both(lambda: oval(84, 58, 31, 31, c["fill"], None))
    return bumps, oval(128, 165, 62, 30, "#e4f7a8", None), lids + face


def cyclops(c, mode, move):
    if move:
        antennae = both(lambda: oval(34, 56, 22, 22, "#ffd83d", None, op=0.75)
                        + path("M94 56Q66 14 36 54", "none", INK, 8)
                        + oval(34, 56, 14, 14, "#fff6a8") + line("M14 30L22 37M36 23V33", 5, "#f2b51d"))
    else:
        antennae = both(lambda: line("M94 56Q82 34 68 27", 8) + oval(65, 25, 13, 13, "#ffe066"))
    if mode == "shut":
        face = oval(128, 96, 35, 35, c["mark"], INK, 5) + line("M103 98Q128 119 153 98")
    elif mode == "happy":
        face = oval(128, 96, 35, 35, c["mark"], INK, 5) + line("M104 106Q128 76 152 106", 8)
    else:
        x = -11 if mode == "glance" else 0
        face = (oval(128, 96, 35, 35, "#fff", INK, 5)
                + oval(128 + x, 99, 23, 24, "#8c5fd6", None)
                + oval(128 + x * 1.2, 100, 14, 15, "#2f1c3c", None)
                + oval(119 + x * 1.4, 88, 8, 8.5, "#fff", None) + oval(138 + x, 110, 4, 4, "#fff", None))
    face += (blush(130, 53)
             + path("M112 141Q128 146 144 141Q140 156 128 156Q116 156 112 141Z", "#7a2f55", INK, 4.5,
                    'stroke-linejoin="round"')
             + path("M119 143L124 150L129 144Z", "#fff", None))
    return antennae, "", face


def tentacle(c, mode, move):
    inner = (oval(166, 62, 11, 9, c["mark"], None, rot=30) + oval(184, 85, 6, 6, c["mark"], None)
             + oval(143, 51, 5, 4, c["mark"], None))
    face = (eyes(mode) + blush()
            + path("M117 128Q128 132 139 128Q137 144 128 144Q119 144 117 128Z", "#7a2f55", INK, 4.5,
                   'stroke-linejoin="round"'))
    return "", inner, face


def c(draw, fill, shade, light, kb, **kw):
    return dict(draw=draw, fill=fill, shade=shade, light=light, kb=kb, paw=fill, **kw)


# kb = (deck, deck side, lit key)
CHARS = {
    "kitty": c(kitty, "#ffa94d", "#f08a3c", "#ffc57e", ("#62b6f0", "#3f86c9", "#fff27a"), mark="#e8742c"),
    "puppy": c(puppy, "#f8d49b", "#e8b878", "#ffe6bd", ("#ff7b72", "#d65560", "#fff27a"),
               mark="#c98a55", ear="#b97848"),
    "bunny": c(bunny, "#fbf6ff", "#dccfee", "#ffffff", ("#f58cc0", "#c9609a", "#fff27a")),
    "panda": c(panda, "#fbfbfd", "#dcd6e2", "#ffffff", ("#7fce6a", "#549f4c", "#fff27a")),
    "frog": c(frog, "#8fd65c", "#6cb947", "#b5ea85", ("#ffc53d", "#d99420", "#fffbe0")),
    "cyclops": c(cyclops, "#5fdcb0", "#3fba96", "#98eecd", ("#a98bf0", "#7a60c4", "#fff27a"), mark="#4cc9a0"),
    "tentacle": c(tentacle, "#b47ce8", "#955dcc", "#cfa4f4", ("#4fd0d6", "#2f9ba8", "#fff27a"), mark="#955dcc"),
}
CHARS["panda"]["paw"] = "#584663"
# Clawd is Anthropic's mascot, drawn here as unofficial fan art. Drawn by clawd_frame().
CHARS["clawd"] = c(None, "#d97757", "#bd5f42", "#eda188", ("#6b6480", "#4d475f", "#fff27a"))


# ---------- keyboard and paws (shared pose logic) ----------
def keyboard(kb, left, right):
    deck, side, lit = kb
    s = (path("M38 184H218Q228 184 230 194L240 232Q242 245 228 245H28Q14 245 16 232L26 194Q28 184 38 184Z",
              side, extra='stroke-linejoin="round"')
         + path("M38 184H218Q228 184 230 194L238 226Q240 234 230 234H26Q16 234 18 226L26 194Q28 184 38 184Z",
                deck, extra='stroke-linejoin="round"'))

    def key(x, y, w, down):
        dy = 2 if down else 0
        return el("rect", lit if down else "#fffaf2", INK, 3, x=x, y=y + dy, width=w, height=15 - dy, rx=5)

    for i in range(6):  # top row
        s += key(35 + i * 32, 192, 26, (left and i in (0, 1)) or (right and i in (4, 5)))
    for x, w, down in ((30, 30, left), (64, 30, left), (98, 60, False), (162, 30, right), (196, 30, right)):
        s += key(x, 213, w, down)
    return s


def paw_arm(ch, down):
    """Left (arm, paw); mirrored for the right."""
    col = ch["paw"]
    d = "M114 140Q58 156 64 200" if down else "M96 214Q56 200 51 154"
    arm = line(d, 30 + 2 * W) + line(d, 30, col)
    toes = "#e4f7a8" if col == CHARS["frog"]["fill"] else "#ff9db0"
    if down:  # squashed flat onto the keys, with impact ticks
        paw = oval(68, 204, 29, 18, col)
        paw += line("M59 213V220M76 213V220", 4)
        paw += line("M32 188L20 180M29 204H15", 5)
    else:  # lifted, beans showing
        paw = oval(50, 148, 22, 22, col) + oval(50, 154, 9, 7.5, toes, None)
        for x, y in ((38, 143), (50, 137), (62, 143)):
            paw += oval(x, y, 4.5, 5, toes, None)
    return arm, paw


def paw_tentacle(ch, down):
    col, sucker = ch["paw"], "#f3d9ff"
    d = "M112 146C62 150 34 204 80 206" if down else "M102 214C64 204 46 182 51 161C54 150 61 147 67 150"
    cap = 'stroke-linecap="round"'
    arm = path(d, "none", INK, 25 + 2 * W, cap) + path(d, "none", col, 25, cap)
    if down:
        paw = ""
        for x, y in ((62, 207), (73, 210), (84, 210)):
            paw += oval(x, y, 4, 3.5, sucker, None)
        paw += line("M32 188L20 180M29 204H15", 5)
    else:
        paw = ""
        for x, y, r in ((53, 173, 4.5), (50, 162, 4.5), (53, 152, 4), (62, 148, 3.5)):
            paw += oval(x, y, r, r, sucker, None)
    return arm, paw


MIRROR = ' transform="translate(256 0) scale(-1 1)"'


def kitty_lick(ch):
    """Left paw up at the mouth, licked. Returns the whole left limb."""
    d = "M96 214Q44 190 92 152"
    paw = (line(d, 30 + 2 * W) + line(d, 30, ch["paw"])
           + oval(98, 148, 22, 21, ch["paw"], rot=25)
           + line("M106 132L102 141M117 142L109 147", 4)
           + path("M122 135C112 132 102 141 106 150C111 159 126 149 132 137Z", "#ff8097", INK, 4,
                  'stroke-linejoin="round"'))
    return f'<g clip-path="url(#kitty6k)">{paw}</g>'


def panda_munch(ch):
    """Both paws hold a bamboo stick across the mouth."""
    stick = "M48 160L206 132"
    s = ""
    for mirror in ("", MIRROR):
        d = "M96 214Q52 196 74 160"
        s += f'<g{mirror}><g clip-path="url(#panda6k)">{line(d, 30 + 2 * W)}{line(d, 30, ch["paw"])}</g></g>'
    cap = 'stroke-linecap="round"'
    s += (path("M201 131Q206 104 232 102Q228 128 201 131Z", "#7cc242", INK, 4.5, 'stroke-linejoin="round"')
          + path("M204 135Q228 130 242 148Q218 160 204 135Z", "#9bd653", INK, 4.5, 'stroke-linejoin="round"')
          + path(stick, "none", INK, 26, cap) + path(stick, "none", "#b5de55", 15, cap)
          + line("M107 141L111 157M164 131L168 147", 4.5))
    s += oval(76, 158, 21, 19, ch["paw"], rot=-10) + oval(178, 140, 21, 19, ch["paw"], rot=-10)
    s += line("M70 154V169M82 152V167M172 136V151M184 134V149", 3.5, "#2f2038")
    return s


def tentacle_wave(ch):
    """Left tentacle reaching high, with motion arcs."""
    col, cap = ch["paw"], 'stroke-linecap="round"'
    d = "M102 214C50 206 24 170 36 122C42 98 66 98 66 116"
    s = path(d, "none", INK, 25 + 2 * W, cap) + path(d, "none", col, 25, cap)
    for x, y, r in ((47, 170, 4.5), (41, 152, 4.5), (41, 134, 4), (46, 118, 3.5), (56, 112, 3)):
        s += oval(x, y, r, r, "#f3d9ff", None)
    return f'<g clip-path="url(#tentacle6k)">{s}</g>' + line("M16 116Q16 90 38 80M31 122Q31 105 42 97", 5)


def box(x, y, w, h, rx, fill, stroke=INK, sw=W):
    return el("rect", fill, stroke, sw, x=x, y=y, width=w, height=h, rx=rx)


def clawd_frame(n):
    ch = CHARS["clawd"]
    col = ch["fill"]
    left, right = n in (1, 3), n in (2, 3)
    move = n == 6

    body = shaded(f"clawd{n}b", '<rect x="42" y="60" width="172" height="96" rx="7"/>', col, ch["shade"], "none",
                  box(54, 70, 34, 8, 4, ch["light"], None))
    eyes_ = ""
    dx = -15 if n == 5 else 0
    for x, s in ((90 + dx, 1), (166 + dx, -1)):
        if n == 4:
            eyes_ += box(x - 14, 102, 28, 8, 2, "#3a2342", None)
        elif move:  # > <
            eyes_ += line(f"M{x - 11 * s} 91L{x + 10 * s} 104L{x - 11 * s} 117", 9, "#3a2342")
        else:
            eyes_ += box(x - 9, 82, 18, 36, 2, "#3a2342", None)
    face = "".join(box(x, 126, 20, 9, 3, BLUSH, None) for x in (60, 176))
    # four little legs, standing behind the keyboard
    behind, over = "".join(box(x, 140, 22, 60, 3, ch["shade"]) for x in (54, 88, 146, 180)), ""
    for down, mirror in ((left, ""), (right, MIRROR)):
        if down:  # a square arm reaching down onto the keys
            over += (f"<g{mirror}>" + box(36, 140, 42, 79, 6, col)
                     + line("M32 188L20 180M29 204H15", 5) + "</g>")
        elif move:  # thrown up
            behind += f"<g{mirror}>" + box(12, 34, 40, 76, 6, col) + "</g>"
        else:
            behind += f"<g{mirror}>" + box(12, 94, 46, 38, 6, col) + "</g>"
    return behind + body + face + eyes_ + keyboard(ch["kb"], left, right) + over


def frame(cid, n):
    """0-3 paws by bitmask, 4 blink, 5 glance, 6 signature move."""
    if cid == "clawd":
        return clawd_frame(n)
    ch = CHARS[cid]
    left, right = n in (1, 3), n in (2, 3)
    move = n == 6
    mode = {4: "shut", 5: "glance"}.get(n, "open")
    if move and cid != "puppy":
        mode = "happy"
    uid = f"{cid}{n}"
    behind, inner, face = ch["draw"](ch, mode, move)
    limb = paw_tentacle if cid == "tentacle" else paw_arm
    under, over = "", ""  # pressed arms reach out from under the chin; raised ones go on top
    for down, mirror, is_left in ((left, "", True), (right, MIRROR, False)):
        if move and (cid == "panda" or (is_left and cid in ("kitty", "tentacle"))):
            continue
        arm, paw = limb(ch, down)
        if down:
            under += f"<g{mirror}>{arm}</g>"
            over += f"<g{mirror}>{paw}</g>"
        else:  # clipped at the keyboard's back edge, so the arm rises from behind it
            over += f'<g{mirror}><g clip-path="url(#{uid}k)">{arm}</g>{paw}</g>'
    if move:
        over += {"kitty": kitty_lick, "panda": panda_munch, "tentacle": tentacle_wave}.get(cid, lambda _: "")(ch)
    body_fill = ch["paw"] if cid == "panda" else ch["fill"]
    body_shade = "#453650" if cid == "panda" else ch["shade"]
    return (
        f'<clipPath id="{uid}k"><rect width="256" height="182"/></clipPath>' + behind
        + shaded(uid + "b", f'<path d="{BODY}"/>', body_fill, body_shade, "none")
        + keyboard(ch["kb"], left, right) + under
        + shaded(uid + "h", f'<path d="{HEAD}"/>', ch["fill"], ch["shade"], ch["light"], inner)
        + face + over
    )


def icon(n_small):
    """Kitty face only; the small variant drops fine detail and enlarges the eyes."""
    ch = CHARS["kitty"]
    ears, inner, face = ch["draw"](ch, "open", False)
    if n_small:
        inner = oval(128, 134, 36, 24, "#fff0d8", None)
        face = (oval(92, 103, 19, 23, "#3a2342", None) + oval(164, 103, 19, 23, "#3a2342", None)
                + oval(86, 95, 7, 7, "#fff", None) + oval(158, 95, 7, 7, "#fff", None)
                + oval(128, 128, 12, 8, "#c23f60", None))
        ears = ears.replace(f'stroke-width="{W}"', 'stroke-width="13"')
    head = shaded(f"ico{n_small}", f'<path d="{HEAD}"/>', ch["fill"], ch["shade"], ch["light"], inner)
    if n_small:
        head = head.replace(f'stroke-width="{W}"', 'stroke-width="13"')
    box = "40 8 176 164" if n_small else "30 8 196 164"
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}" width="256" height="256">{ears}{head}{face}</svg>'


def wrap(body, x=0, y=0):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" x="{x}" y="{y}" width="256" height="256" '
            f'viewBox="0 0 256 256">{body}</svg>')


# ---------- render ----------
def run(*args):
    subprocess.run([str(a) for a in args], check=True, timeout=120, capture_output=True)


def write_png8(rgba, dest, side=256):
    """256-colour palette PNG with per-entry alpha (magick's PNG8 would cut alpha to on/off)."""
    pixels = [bytes(rgba[i:i + 4]) if rgba[i + 3] else bytes(4) for i in range(0, len(rgba), 4)]
    count = Counter(pixels)

    def premul(p):  # compare colours the way they look: faint pixels matter less
        a = p[3]
        return (p[0] * a // 255, p[1] * a // 255, p[2] * a // 255, a)

    pts = {p: premul(p) for p in count}
    exact = [p for p, _ in count.most_common(64)]  # flat fills stay exactly as drawn
    rest = [p for p in count if p not in set(exact)]
    boxes = [rest] if rest else []
    while boxes and len(boxes) < 256 - len(exact):  # median cut
        def spread(box):
            return max((max(v) - min(v), ch) for ch, v in enumerate(zip(*(pts[p] for p in box))))
        i, (_, ch) = max(((i, spread(b)) for i, b in enumerate(boxes) if len(b) > 1),
                         key=lambda t: t[1][0] * sum(count[p] for p in boxes[t[0]]) ** 0.5, default=(None, (0, 0)))
        if i is None:
            break
        box = sorted(boxes[i], key=lambda p: pts[p][ch])
        half, seen, cut = sum(count[p] for p in box) / 2, 0, 1
        for cut, p in enumerate(box, 1):
            seen += count[p]
            if seen >= half:
                break
        cut = min(cut, len(box) - 1)
        boxes[i:i + 1] = [box[:cut], box[cut:]]
    palette = list(exact)
    for box in boxes:
        total = sum(count[p] for p in box)
        a = round(sum(p[3] * count[p] for p in box) / total)
        rgb = (sum(p[c] * p[3] * count[p] for p in box) for c in range(3))
        weight = sum(p[3] * count[p] for p in box) or 1
        palette.append(bytes([*(round(v / weight) for v in rgb), a]))
    pal = [premul(p) for p in palette]
    index = {}
    for p, (r, g, b, a) in pts.items():
        d = [(r - q[0]) ** 2 + (g - q[1]) ** 2 + (b - q[2]) ** 2 + (a - q[3]) ** 2 for q in pal]
        index[p] = d.index(min(d))

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    raw = b"".join(b"\0" + bytes(index[p] for p in pixels[y * side:(y + 1) * side]) for y in range(side))
    dest.write_bytes(b"\x89PNG\r\n\x1a\n"
                     + chunk(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 3, 0, 0, 0))
                     + chunk(b"PLTE", b"".join(p[:3] for p in palette))
                     + chunk(b"tRNS", bytes(p[3] for p in palette))
                     + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def write_ico(pngs, dest):
    """ICO with PNG entries (Vista+); magick would store them as bulky bitmaps."""
    blobs = [p.read_bytes() for p in pngs]
    head, offset = struct.pack("<HHH", 0, 1, len(blobs)), 6 + 16 * len(blobs)
    for b in blobs:
        side = int.from_bytes(b[16:20], "big") % 256  # 256 is written as 0
        head += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(b), offset)
        offset += len(b)
    dest.write_bytes(head + b"".join(blobs))


def main():
    SVG.mkdir(exist_ok=True)
    OUT.mkdir(exist_ok=True)
    cells = []
    for row, cid in enumerate(CHARS):
        for n in range(7):
            body = frame(cid, n)
            (SVG / f"{cid}_{n}.svg").write_text(wrap(body), encoding="utf-8")
            cells.append((f"{cid}_{n}", n * 256, row * 256, wrap(body, n * 256, row * 256)))
    icon_y = len(CHARS) * 256
    for i, small in enumerate((False, True)):
        inner = icon(small).replace("<svg ", f'<svg x="{i * 256}" y="{icon_y}" ', 1)
        cells.append((f"icon{i}", i * 256, icon_y, inner))

    width, height = 7 * 256, icon_y + 256
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        tmp = Path(tmp)
        sheet = tmp / "sheet.svg"
        sheet.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
                         + "".join(c[3] for c in cells) + "</svg>", encoding="utf-8")
        shot = tmp / "sheet.png"
        run(CHROME, "--headless", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
            f"--screenshot={shot}", "--default-background-color=00000000",
            f"--user-data-dir={tmp / 'profile'}", f"--window-size={width},{height + 200}", sheet.as_uri())

        raw = subprocess.run(["magick", str(shot), "-depth", "8", "RGBA:-"], check=True, timeout=120,
                             capture_output=True).stdout
        for name, x, y, _ in cells:
            if not name.startswith("icon"):
                rows = (raw[((y + r) * width + x) * 4:((y + r) * width + x + 256) * 4] for r in range(256))
                write_png8(b"".join(rows), OUT / f"{name}.png")
                continue
            dest = tmp / f"{name}.png"
            run("magick", shot, "-crop", f"256x256+{x}+{y}", "+repage", "-strip",
                "-channel", "RGBA", "-dither", "None", "-posterize", "24", "+channel",  # size
                "-define", "png:compression-level=9", f"PNG32:{dest}")

        sizes = []
        for s in (16, 24, 32, 48, 256):
            dest = tmp / f"k{s}.png"
            run("magick", tmp / f"icon{int(s < 32)}.png", "-resize", f"{s}x{s}", f"PNG32:{dest}")
            sizes.append(dest)
        write_ico(sizes, OUT / "kittykey.ico")

        grid = tmp / "grid.png"
        run("magick", shot, "-crop", f"1280x{icon_y}+0+0", "+repage", "-resize", "50%", f"PNG32:{grid}")
        halves = []
        for i, bg in enumerate(("#f4f4f6", "#1e1f26")):
            halves.append(tmp / f"half{i}.png")
            run("magick", grid, "-background", bg, "-flatten", "-bordercolor", bg, "-border", "8", halves[i])
        run("magick", *halves, "+append", "-strip", ART / "preview.png")

        idle = [OUT / f"{cid}_{n}.png" for cid in CHARS for n in (0, 5, 6)]
        for i, bg in enumerate(("#f4f4f6", "#1e1f26")):
            run("magick", "montage", *idle, "-tile", "3x", "-geometry", "180x180+6+6", "-background", bg, halves[i])
        run("magick", *halves, "+append", "-strip", ART / "preview-idle.png")

        row = [OUT / "kitty_0.png"] + [OUT / f"clawd_{n}.png" for n in range(7)]
        for i, bg in enumerate(("#f4f4f6", "#1e1f26")):
            run("magick", "montage", *row, "-tile", "8x", "-geometry", "180x180+6+6", "-background", bg, halves[i])
        run("magick", *halves, "-append", "-strip", ART / "preview-clawd.png")

    big = {p.name: p.stat().st_size for p in OUT.glob("*.png")}
    print(f"{len(big)} PNGs, {min(big.values())}-{max(big.values())} bytes")
    over = [n for n, s in big.items() if s >= 15 * 1024]
    if len(big) != 56 or over:
        sys.exit(f"check failed: count={len(big)} over 15 KB={over}")


if __name__ == "__main__":
    main()
