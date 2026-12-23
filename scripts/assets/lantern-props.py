#!/usr/bin/env python3
"""Draw the widget props of the lantern skin and render them to PNG.

Original vector illustration, CC0-1.0. Development tool only: needs
`rsvg-convert` and ImageMagick. The app reads the PNGs, never the SVG.

    python3 scripts/assets/lantern-props.py [--svg DIR]
"""
import math
import pathlib
import random
import subprocess
import sys
import tempfile

OUT = pathlib.Path(__file__).resolve().parents[2] / "crates/skin/builtin/lantern/props"
DEFS = """
<linearGradient id="gold" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#FBE9B8"/><stop offset=".32" stop-color="#DDB568"/><stop offset=".62" stop-color="#B48340"/><stop offset="1" stop-color="#7E5526"/></linearGradient>
<linearGradient id="goldh"><stop stop-color="#8A5F2C"/><stop offset=".28" stop-color="#F5DC9E"/><stop offset=".5" stop-color="#CFA152"/><stop offset="1" stop-color="#74491F"/></linearGradient>
<linearGradient id="lacq"><stop stop-color="#5A1517"/><stop offset=".25" stop-color="#D05A49"/><stop offset=".4" stop-color="#B23A35"/><stop offset=".75" stop-color="#7E2022"/><stop offset="1" stop-color="#3E0D10"/></linearGradient>
<linearGradient id="beam" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#D65F4C"/><stop offset=".3" stop-color="#A93431"/><stop offset="1" stop-color="#5E1719"/></linearGradient>
<linearGradient id="wood" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#A33A33"/><stop offset=".5" stop-color="#842726"/><stop offset="1" stop-color="#601819"/></linearGradient>
<linearGradient id="night" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#38201A"/><stop offset="1" stop-color="#1D0F0C"/></linearGradient>
<linearGradient id="bamboo" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#A88950"/><stop offset=".22" stop-color="#8A6C38"/><stop offset=".7" stop-color="#6B5029"/><stop offset="1" stop-color="#463216"/></linearGradient>
<filter id="fiber" x="0" y="0" width="1" height="1"><feTurbulence type="fractalNoise" baseFrequency=".012 .55" numOctaves="3" seed="4"/><feColorMatrix values="0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  .9 0 0 0 -.38"/></filter>
<filter id="fibre2" x="0" y="0" width="1" height="1"><feTurbulence type="fractalNoise" baseFrequency=".02 .9" numOctaves="2" seed="11"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 .86  0 0 0 0 .62  .8 0 0 0 -.36"/></filter>
<filter id="paper" x="0" y="0" width="1" height="1"><feTurbulence type="fractalNoise" baseFrequency=".35" numOctaves="3" seed="7"/><feColorMatrix values="0 0 0 0 1  0 0 0 0 .8  0 0 0 0 .6  .5 0 0 0 -.21"/></filter>
<filter id="soft" x="-.3" y="-.3" width="1.6" height="1.6"><feGaussianBlur stdDeviation="2.2"/></filter>
<filter id="wide" x="-.5" y="-.5" width="2" height="2"><feGaussianBlur stdDeviation="6"/></filter>
"""


def p(d, fill="none", stroke="none", w=1.0, o=1.0, extra=""):
    return (
        f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" opacity="{o}" '
        f'stroke-linecap="round" stroke-linejoin="round" {extra}/>'
    )


def rect(x, y, w, h, fill, r=0, extra=""):
    return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{fill}" {extra}/>'


def circ(x, y, r, fill="none", stroke="none", w=1.0, extra=""):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" {extra}/>'


def at(x, y, body, s=1.0, r=0.0, sx=None):
    return f'<g transform="translate({x:.2f} {y:.2f}) rotate({r:.2f}) scale({sx if sx is not None else s} {s})">{body}</g>'


def clip(name, d, body):
    return f'<clipPath id="{name}"><path d="{d}"/></clipPath><g clip-path="url(#{name})">{body}</g>'


def key(x, y, s, color="#DDB568", w=0.7, o=1.0):
    """One square of the meander pattern."""
    a = s / 6
    pts = [(0, 6), (0, 0), (5, 0), (5, 4), (2, 4), (2, 2), (3.5, 2)]
    return p("M" + " L".join(f"{x + a * i:.2f} {y + a * j:.2f}" for i, j in pts), stroke=color, w=w, o=o)


def cloud(s=1.0, color="#DDB568", w=0.9, o=0.9):
    """An auspicious cloud scroll, about 40 by 16."""
    d = ("M0 12 H34 C40 12 40 4 34 4 C30 4 29 9 33 9 M34 4 C33 -3 22 -4 21 3 C20 8 27 8 26 4 "
         "M21 3 C18 -2 9 0 10 6 C10 10 16 9 15 5.5 M10 6 C6 4 1 7 4 12")
    return p(d, stroke=color, w=w / s, o=o)


def blossom(r, petal="#F6DDA8", edge="#C99448", core="#A5402F"):
    out = ""
    for k in range(5):
        out += (f'<g transform="rotate({k * 72})">' + p(
            f"M0 0 C{-r * .75:.2f} {-r * .2:.2f} {-r * .7:.2f} {-r:.2f} {-r * .1:.2f} {-r * .98:.2f} "
            f"L0 {-r * .86:.2f} L{r * .1:.2f} {-r * .98:.2f} C{r * .7:.2f} {-r:.2f} {r * .75:.2f} {-r * .2:.2f} 0 0Z",
            petal, edge, r * .05) + p(f"M0 {-r * .16:.2f} V{-r * .55:.2f}", stroke=core, w=r * .045, o=.8)
            + circ(0, -r * .58, r * .055, core) + "</g>")
    return out + circ(0, 0, r * .15, core) + circ(0, 0, r * .07, "#F9E8BF")


def bud(r):
    return p(f"M0 {r} C{-r} {r * .5} {-r * .8} {-r} 0 {-r} C{r * .8} {-r} {r} {r * .5} 0 {r}Z", "#F0CF92", "#C99448", r * .12) + p(
        f"M{-r * .5} {r * .7} Q0 {r * .2} {r * .5} {r * .7}", stroke="#7E3A28", w=r * .3)


def branch(flip=1):
    b = p("M0 0 C14 -4 22 -14 36 -17 C50 -20 58 -30 74 -32", stroke="#D9AE62", w=1.7)
    b += p("M20 -9 C22 -20 30 -25 33 -34 M48 -20.5 C56 -16 62 -17 69 -12 M58 -27 C60 -34 66 -38 67 -44", stroke="#D9AE62", w=1.1)
    for x, y, r, a in ((33, -36, 7.5, 10), (50, -22, 9, -20), (72, -12, 6.5, 30), (76, -34, 7, 0)):
        b += at(x, y, blossom(r), 1, a)
    for x, y, a in ((67, -47, 20), (13, -8, -40), (62, -20, 120)):
        b += at(x, y, bud(2.6), 1, a)
    return f'<g transform="scale({flip} 1)">{b}</g>'


def tassel(length=34, seed=1):
    rnd = random.Random(seed)
    out = p("M0 0 V7", stroke="#B83B38", w=1.3) + circ(0, 9.5, 2.8, "url(#gold)", "#7E5526", .4)
    out += p("M0 13 l-5.2 6 5.2 6 5.2 -6Z", "url(#beam)", "#DDB568", .8) + p("M0 16 l-2.7 3 2.7 3 2.7 -3Z", stroke="#F1D596", w=.5)
    out += p("M-4 27 Q0 24.6 4 27 V31.5 H-4Z", "#9C2B2C", "#DDB568", .6) + p("M-3.8 28.8 H3.8 M-3.8 30.3 H3.8", stroke="#F1D596", w=.45)
    for k in range(17):
        x = -3.7 + k * 7.4 / 16
        end = x * 1.55 + rnd.uniform(-.7, .7)
        out += p(f"M{x:.2f} 31.5 C{x * 1.1:.2f} {31.5 + length * .4:.1f} {end * 1.1:.2f} {31.5 + length * .7:.1f} {end:.2f} {31.5 + length - rnd.uniform(0, 4):.1f}",
                 stroke=("#D4624A", "#B83B38", "#8D282D")[k % 3], w=.62)
    return out


def scroll():
    w, h = 500, 128
    body = "M26 11 H474 V117 H26Z"
    b = p("M30 15 H470 V121 H30Z", "#000000", o=.35, extra='filter="url(#soft)"')
    inner = rect(26, 11, 448, 106, "url(#night)") + rect(26, 11, 448, 106, "#fff", extra='filter="url(#fibre2)" opacity=".10"')
    for y in range(13, 117, 2):
        inner += p(f"M64 {y} H436", stroke="#E9C48A", w=.3, o=.05)
    for flip in (1, -1):
        g = rect(26, 11, 34, 106, "#7E2022") + rect(26, 11, 34, 106, "#fff", extra='filter="url(#fibre2)" opacity=".16"')
        for i in range(3):
            for j in range(9):
                cx, cy = 32.5 + i * 10.4, 17 + j * 11.75
                g += p(f"M{cx} {cy - 5} L{cx + 4.4} {cy} L{cx} {cy + 5} L{cx - 4.4} {cy}Z", stroke="#DDB568", w=.55, o=.8)
                g += p(f"M{cx} {cy - 2.4} L{cx + 2.1} {cy} L{cx} {cy + 2.4} L{cx - 2.1} {cy}Z", "#DDB568", o=.75)
        g += p("M61.2 11 V117", stroke="#E6C176", w=1.5) + p("M64 11 V117", stroke="#8A5F2C", w=.6)
        g += rect(24, 11, 10, 106, "url(#shade)")
        g += at(72, 19, cloud(), .62) + at(72, 109, cloud(), .62, 0, None).replace("scale(0.62 0.62)", "scale(0.62 -0.62)")
        inner += g if flip == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g}</g>'
    inner += p("M64 14.2 H436 M64 113.8 H436", stroke="#DDB568", w=1.0) + p("M64 16.4 H436 M64 111.6 H436", stroke="#DDB568", w=.4, o=.7)
    b += clip("sheet", body, inner)
    for flip in (1, -1):
        r = rect(11, 7, 17, 114, "url(#lacq)", 2.2, 'stroke="#2E090B" stroke-width=".5"')
        for y in (22, 40, 58, 76, 94, 108):
            r += p(f"M12 {y} C16 {y - 2} 22 {y + 3} 27.5 {y - 1}", stroke="#3E0D10", w=.4, o=.35)
        for y, k in ((7, 1), (113, -1)):
            r += rect(9.6, y, 19.8, 8, "url(#goldh)", 1.4, 'stroke="#5E3C17" stroke-width=".5"')
            r += p(f"M10 {y + 2.2} H29 M10 {y + 5.8} H29", stroke="#6A431B", w=.5, o=.8)
        for y0, s in ((7, 1), (121, -1)):
            r += at(19.5, y0, p("M-7 0 C-7 -2 -4.5 -2 -4 -3 C-6.5 -4 -5 -6.6 0 -6.6 C5 -6.6 6.5 -4 4 -3 C4.5 -2 7 -2 7 0Z", "url(#goldh)", "#5E3C17", .5)
                    + p("M-3.8 -3 H3.8", stroke="#6A431B", w=.5), 1, 0, 1).replace("scale(1 1)", f"scale(1 {s})")
        b += r if flip == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{r}</g>'
    extra = '<linearGradient id="shade"><stop stop-color="#000" stop-opacity=".6"/><stop offset="1" stop-color="#000" stop-opacity="0"/></linearGradient>'
    return w, h, extra, b


def eave():
    w, h = 460, 122
    period, n = 19, 20
    b = ""
    b += p("M26 40 H434 V119 H26Z", "#24140f")
    b += p("M28 118 H432", stroke="#DDB568", w=1.2) + p("M28 115.4 H432", stroke="#DDB568", w=.4, o=.7)
    # Columns on carved stone feet.
    for flip in (1, -1):
        g = rect(22, 36, 12, 78, "url(#lacq)") + rect(20, 112, 16, 8, "url(#goldh)", 1.5, 'stroke="#5E3C17" stroke-width=".5"')
        g += p("M20 115 H36", stroke="#6A431B", w=.5)
        g += p("M34 42 C46 42 48 47 47 50 C44 47 40 48 41 52 C36 50 38 58 34 62Z", "url(#beam)", "#DDB568", .7)
        b += g if flip == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g}</g>'
    # Painted beam: a cell repeats every period.
    b += rect(18, 27, 424, 13, "url(#beam)", 1, 'stroke="#3E0D10" stroke-width=".5"') + p("M18 28.4 H442 M18 38.6 H442", stroke="#E6C176", w=.7)
    for k in range(-1, n + 1):
        x = 40 + k * period + period / 2
        b += p(f"M{x} 30 L{x + 5.6} 33.5 L{x} 37 L{x - 5.6} 33.5Z", "#24473F", "#E6C176", .6) + circ(x, 33.5, 1.25, "#F6DDA8")
        b += circ(x + period / 2, 33.5, 1.0, "#E6C176")
    # Roof: rounded ridge tiles over drip tiles, both ends sweep up.
    roof = "M4 5 C16 14 26 16.5 40 17 H420 C434 16.5 444 14 456 5 L458 11 C448 22 436 26 420 27 H40 C24 26 12 22 2 11Z"
    b += p(roof, "#3B2A25", "#140A08", .6)
    ridge = "M2 2.5 C15 10 27 9.4 40 9 H420 C433 9.4 445 10 458 2.5 L456 8 C444 17 434 17.6 420 17.6 H40 C26 17.6 16 17 4 8Z"
    for k in range(-1, n + 1):
        x = 40 + k * period + period / 2
        if not 40 < x < 420:
            continue
        y = 0
        tile = p(f"M{x - 5} {10 + y} H{x + 5} V{22 + y} H{x - 5}Z", "url(#tile)")
        drip = p(f"M{x + 4} {21 + y} H{x + 15} C{x + 14} {26 + y} {x + 11} {27 + y} {x + 9.5} {30 + y} C{x + 8} {27 + y} {x + 5} {26 + y} {x + 4} {21 + y}Z", "#54403A", "#1B0E0B", .5)
        drip += p(f"M{x + 6.4} {23 + y} Q{x + 9.5} {28 + y} {x + 12.6} {23 + y}", stroke="#D9AE62", w=.6)
        end = circ(x, 22.5 + y, 5.6, "#4A3731", "#1B0E0B", .6) + circ(x, 22.5 + y, 4.1, "none", "#D9AE62", .7)
        end += "".join(f'<g transform="translate({x} {22.5 + y}) rotate({a})">' + p("M0 -.5 C-1.3 -1.6 -1 -3 0 -3.2 C1 -3 1.3 -1.6 0 -.5Z", "#E6C176") + "</g>" for a in range(0, 360, 72))
        b += drip + tile + end
    b += p(ridge, "url(#ridge)", "#140A08", .6) + p("M8 7 C18 13 28 13 40 12.8 H420 C432 13 442 13 452 7", stroke="#D9AE62", w=.8)
    for flip in (1, -1):
        g = p("M2 2.5 C-1 8 3 13 9 14 C5 10 8 7 12 8.6 C9 4 6 4 2 2.5Z", "url(#gold)", "#5E3C17", .5)
        b += g if flip == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g}</g>'
    extra = ('<linearGradient id="tile"><stop stop-color="#241714"/><stop offset=".35" stop-color="#75605A"/><stop offset="1" stop-color="#2A1B17"/></linearGradient>'
             '<linearGradient id="ridge" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#7A655E"/><stop offset=".4" stop-color="#4A3731"/><stop offset="1" stop-color="#241714"/></linearGradient>')
    return w, h, extra, b


def ribbon():
    w, h = 380, 92
    b = p("M6 14 H352 L336 48 L352 82 H6Z", "#000", o=.38, extra='filter="url(#soft)" transform="translate(0 3)"')
    # The tail folds back under itself before it ends in a swallow's tail.
    b += p("M306 20 C330 18 350 22 376 16 L360 47 L376 80 C350 86 330 80 306 82Z", "#6A1A1B", "#C99448", .8)
    b += p("M312 25 C330 23 350 26.6 368 22.4 L354.5 47 L368 74 C350 79 330 75 312 77", stroke="#DDB568", w=.7, o=.8)
    b += p("M306 20 L324 12 V84 L306 82Z", "#3E0D10")
    body = "M4 10 C20 7 40 12 60 10 H300 C308 10 316 13 324 11 V83 C316 85 308 82 300 82 H60 C40 84 20 79 4 82Z"
    inner = rect(0, 0, w, h, "url(#silk)") + rect(0, 0, w, h, "#fff", extra='filter="url(#fibre2)" opacity=".13"')
    for x, k in ((14, .5), (30, .32), (47, .16), (292, .15), (308, .34)):
        inner += p(f"M{x} 4 C{x + 5} 30 {x - 4} 60 {x + 2} 90 L{x + 9} 90 C{x + 5} 60 {x + 12} 30 {x + 8} 4Z", "#2E090B", o=k, extra='filter="url(#soft)"')
        inner += p(f"M{x + 12} 4 C{x + 16} 30 {x + 8} 60 {x + 13} 90", stroke="#F0A07A", w=2.4, o=k * .55, extra='filter="url(#soft)"')
    b += clip("cloth", body, inner)
    b += p("M4 14.4 C20 11.4 40 16.4 60 14.4 H300 C308 14.4 316 17.4 324 15.4 M4 77.6 C20 74.6 40 79.6 60 77.6 H300 C308 77.6 316 80.6 324 78.6", stroke="#E6C176", w=1.4)
    b += p("M4 17.6 C20 14.6 40 19.6 60 17.6 H300 C308 17.6 316 20.6 324 18.6 M4 74.4 C20 71.4 40 76.4 60 74.4 H300 C308 74.4 316 77.4 324 75.4", stroke="#E6C176", w=.45, o=.8)
    b += at(268, 24, cloud(), .72) + at(246, 63, cloud(o=.6), .6)
    extra = '<linearGradient id="silk" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#8E2626"/><stop offset=".2" stop-color="#B23A35"/><stop offset=".55" stop-color="#992C2B"/><stop offset="1" stop-color="#6E1B1D"/></linearGradient>'
    return w, h, extra, b


def gores(cx, cy, rx, ry, n, lit=True):
    """The silk of a round lantern: every gore bulges between two ribs."""
    out = ""
    for k in range(n):
        a0, a1 = math.pi * k / n, math.pi * (k + 1) / n
        x0, x1 = -math.cos(a0) * rx, -math.cos(a1) * rx
        d = (f"M{cx + x0 * .42:.2f} {cy - ry:.2f} C{cx + x0 * 1.1:.2f} {cy - ry * .62:.2f} {cx + x0 * 1.1:.2f} {cy + ry * .62:.2f} {cx + x0 * .42:.2f} {cy + ry:.2f} "
             f"L{cx + x1 * .42:.2f} {cy + ry:.2f} C{cx + x1 * 1.1:.2f} {cy + ry * .62:.2f} {cx + x1 * 1.1:.2f} {cy - ry * .62:.2f} {cx + x1 * .42:.2f} {cy - ry:.2f}Z")
        out += p(d, "url(#gore)")
    return out


def lantern():
    w, h = 116, 170
    cx, cy, rx, ry = 58, 68, 50, 47
    outline = (f"M{cx - rx * .42:.2f} {cy - ry} C{cx - rx * 1.1:.2f} {cy - ry * .62:.2f} {cx - rx * 1.1:.2f} {cy + ry * .62:.2f} {cx - rx * .42:.2f} {cy + ry} "
               f"H{cx + rx * .42:.2f} C{cx + rx * 1.1:.2f} {cy + ry * .62:.2f} {cx + rx * 1.1:.2f} {cy - ry * .62:.2f} {cx + rx * .42:.2f} {cy - ry}Z")
    b = f'<ellipse cx="{cx}" cy="{cy}" rx="47" ry="46" fill="#FF9A4A" opacity=".42" filter="url(#wide)"/>'
    inner = rect(0, 0, w, h, "url(#body)") + gores(cx, cy, rx, ry, 10)
    for k in range(1, 24):
        y = cy - ry + k * 2 * ry / 24
        t = (y - cy) / ry
        inner += p(f"M{cx - 54} {y - t * 3:.2f} Q{cx} {y + t * 7:.2f} {cx + 54} {y - t * 3:.2f}", stroke="#FFD9A0", w=.35, o=.2)
        inner += p(f"M{cx - 54} {y + .9 - t * 3:.2f} Q{cx} {y + .9 + t * 7:.2f} {cx + 54} {y + .9 - t * 3:.2f}", stroke="#5A1517", w=.45, o=.24)
    for k in range(0, 11):
        x = -math.cos(math.pi * k / 10) * rx
        d = f"M{cx + x * .42:.2f} {cy - ry} C{cx + x * 1.1:.2f} {cy - ry * .62:.2f} {cx + x * 1.1:.2f} {cy + ry * .62:.2f} {cx + x * .42:.2f} {cy + ry}"
        inner += p(d, stroke="#5A1517", w=1.3, o=.5) + p(d, stroke="#F0CC86", w=.65, o=.95)
    # Painted collars above and below the middle.
    for s in (1, -1):
        y = cy - s * 33.5
        inner += p(f"M8 {y - s * 1} Q{cx} {y - s * 8.5} 108 {y - s * 1} L110 {y - s * 9} Q{cx} {y - s * 16} 6 {y - s * 9}Z", "#7E2022", "#E6C176", .7, .9)
        for k in range(-4, 5):
            x = cx + k * 8.6
            inner += at(x, y - s * (8.6 - abs(k) * .42), p("M-2.6 1.4 C-2.6 -1.6 2.6 -1.6 2.6 1.4 C1.2 .2 -1.2 .2 -2.6 1.4Z", "#F1D596"), 1, k * 2.2 * s)
    inner += f'<ellipse cx="{cx - 21}" cy="{cy - 20}" rx="7" ry="17" fill="#FFE9C4" opacity=".20" filter="url(#soft)" transform="rotate(14 {cx - 21} {cy - 20})"/>'
    b += clip("globe", outline, inner) + p(outline, stroke="#C99448", w=1.1)
    # Where the picture hangs.
    b += circ(cx, cy, 30.5, "#4A1012", "#6A431B", .6) + circ(cx, cy, 29.6, "none", "url(#gold)", 2.4)
    for a in range(0, 360, 15):
        b += circ(cx + 29.6 * math.cos(math.radians(a)), cy + 29.6 * math.sin(math.radians(a)), .62, "#6A431B")
    for s, y in ((-1, cy - ry), (1, cy + ry)):
        b += at(cx, y, p("M-23 2 H23 L20 -3.4 H-20Z", "url(#gold)", "#5E3C17", .6) + p("M-19 -3.4 H19 L15 -9.4 H-15Z", "url(#gold)", "#5E3C17", .6)
                + "".join(key(-15.4 + i * 5.2, -2.6, 3.4, "#7E5526", .55) for i in range(6)) + p("M-15 -9.4 H15 V-11.6 H-15Z", "#8D282D", "#DDB568", .5), 1, 0, 1).replace("scale(1 1.0)", f"scale(1 {-s})").replace("scale(1 1)", f"scale(1 {-s})")
    b += p(f"M{cx} 0 V10", stroke="#B83B38", w=1.6) + p(f"M{cx - .5} 0 V10", stroke="#F0CC86", w=.4)
    b += at(cx, cy + ry + 11, tassel(12, 3), .92)
    extra = ('<radialGradient id="body" cx=".5" cy=".42" r=".5"><stop stop-color="#FFB45E"/><stop offset=".4" stop-color="#E76A3E"/><stop offset=".78" stop-color="#B83431"/><stop offset="1" stop-color="#7A1C1F"/></radialGradient>'
             '<linearGradient id="gore"><stop stop-color="#4A0F12" stop-opacity=".46"/><stop offset=".45" stop-color="#FFD8A0" stop-opacity=".17"/><stop offset="1" stop-color="#4A0F12" stop-opacity=".42"/></linearGradient>')
    return w, h, extra, b


def fan():
    w, h = 320, 190
    ox, oy, R, r, lim, n = 160, 166, 156, 52, 72, 24
    pt = lambda q, a: (ox + q * math.sin(math.radians(a)), oy - q * math.cos(math.radians(a)))
    b = ""
    # Sticks, each a tapering slip with a pierced heart.
    for k in range(13):
        a = -lim + 3 + k * (2 * lim - 6) / 12
        s = p("M-2.1 0 C-3.4 -20 -4.3 -40 -4.1 -58 H4.1 C4.3 -40 3.4 -20 2.1 0Z", "url(#stick)", "#2E170C", .5)
        s += p("M0 -50 C-1.8 -46 -1.8 -42 0 -38 C1.8 -42 1.8 -46 0 -50Z", "#1D0F0C", "#DDB568", .4) + p("M0 -34 V-14", stroke="#DDB568", w=.5, o=.7)
        b += at(ox, oy, s, 1, a)
    leaf = ""
    for k in range(n):
        a0, a1 = -lim + k * 2 * lim / n, -lim + (k + 1) * 2 * lim / n
        wob = 1.6 if k % 2 else 0
        (x0, y0), (x1, y1) = pt(R - wob, a0), pt(R - (1.6 - wob), a1)
        (x2, y2), (x3, y3) = pt(r, a1), pt(r, a0)
        leaf += p(f"M{x0:.2f} {y0:.2f} L{x1:.2f} {y1:.2f} L{x2:.2f} {y2:.2f} L{x3:.2f} {y3:.2f}Z", "url(#pleatA)" if k % 2 else "url(#pleatB)")
        leaf += p(f"M{x1:.2f} {y1:.2f} L{x2:.2f} {y2:.2f}", stroke="#2E090B" if k % 2 else "#E58A6C", w=.55, o=.55)
    (ax, ay), (bx, by), (cx, cy), (dx, dy) = pt(R, -lim), pt(R, lim), pt(r, lim), pt(r, -lim)
    shape = f"M{ax:.2f} {ay:.2f} A{R} {R} 0 0 1 {bx:.2f} {by:.2f} L{cx:.2f} {cy:.2f} A{r} {r} 0 0 0 {dx:.2f} {dy:.2f}Z"
    arc = lambda q, s, wd, o=1: p("M{:.2f} {:.2f} A{} {} 0 0 1 {:.2f} {:.2f}".format(*pt(q, -lim), q, q, *pt(q, lim)), stroke=s, w=wd, o=o)
    paint = leaf + rect(0, 0, w, h, "#fff", extra='filter="url(#paper)" opacity=".35"')
    paint += arc(R - 1.4, "#6A1A1B", 5) + arc(R - 4.2, "#E6C176", 1.3) + arc(R - 6.6, "#E6C176", .45, .8) + arc(r + 2.4, "#E6C176", 1.1) + arc(r + 4.6, "#E6C176", .4, .8)
    rnd = random.Random(8)
    for _ in range(90):
        q, a = rnd.uniform(r + 8, R - 9), rnd.uniform(-lim + 2, lim - 2)
        x, y = pt(q, a)
        paint += circ(f"{x:.1f}", f"{y:.1f}", f"{rnd.uniform(.2, .7):.2f}", "#F1D596", extra=f'opacity="{rnd.uniform(.25, .7):.2f}"')
    paint += at(22, 122, branch(), .74, -14) + at(298, 118, branch(-1), .6, 16)
    b += p(shape, "#000", o=.3, extra='filter="url(#soft)" transform="translate(0 3)"') + clip("leaf", shape, paint)
    for s in (-1, 1):
        g = p("M-3 4 C-4.4 -40 -5.2 -100 -4.6 -157 C-2 -160 3 -160 4.6 -157 C5.2 -100 4.4 -40 3 4Z", "url(#guard)", "#1D0B06", .6)
        g += p("M-2.4 -150 H2.4 V-70 H-2.4Z", stroke="#DDB568", w=.55) + "".join(key(-1.9, -146 + i * 7.4, 4, "#E6C176", .5) for i in range(10))
        g += at(0, -52, p("M0 -8 C-3 -4 -3 0 0 4 C3 0 3 -4 0 -8Z", "#DDB568", o=.9), .8)
        b += at(ox, oy, g, 1, s * (lim + .4))
    b += circ(ox, oy, 6.2, "url(#gold)", "#5E3C17", .7) + circ(ox, oy, 3.6, "none", "#7E5526", .6) + circ(ox - .9, oy - 1, 1.4, "#FFF3CF")
    b += at(ox, oy + 5, tassel(4, 5), .42)
    extra = ('<linearGradient id="pleatA"><stop stop-color="#A93431"/><stop offset="1" stop-color="#8E2626"/></linearGradient><linearGradient id="pleatB"><stop stop-color="#7A1F20"/><stop offset="1" stop-color="#64181A"/></linearGradient>'
             '<linearGradient id="stick"><stop stop-color="#5B3118"/><stop offset=".4" stop-color="#A8713E"/><stop offset="1" stop-color="#4A2612"/></linearGradient>'
             '<linearGradient id="guard"><stop stop-color="#2A130A"/><stop offset=".35" stop-color="#7C4321"/><stop offset="1" stop-color="#23100A"/></linearGradient>')
    return w, h, extra, b


def book():
    w, h, n = 380, 420, 4
    b, fw = "", w / n
    for k in range(n):
        x0, x1 = k * fw, (k + 1) * fw
        up, dn = (3, 12) if k % 2 == 0 else (12, 3)
        d = f"M{x0} {dn if k % 2 == 0 else dn + 9 - 0} L{x1} {up}"
        ya, yb = (12, 3) if k % 2 == 0 else (3, 12)
        # Leaves behind the front one show as thin pale edges.
        for e in range(4):
            b += p(f"M{x0} {h - 13 + ya * .8 + e * 1.4:.1f} L{x1} {h - 13 + yb * .8 + e * 1.4:.1f}", stroke=("#D9BE92", "#8C6B46")[e % 2], w=1.1)
        page = f"M{x0} {ya} L{x1} {yb} L{x1} {h - 13 + yb * .8:.1f} L{x0} {h - 13 + ya * .8:.1f}Z"
        g = rect(x0, 0, fw, h, "url(#leafL)" if k % 2 == 0 else "url(#leafR)") + rect(x0, 0, fw, h, "#fff", extra='filter="url(#paper)" opacity=".22"')
        for off, wd, o in ((7, 1.3, 1), (10, .45, .8)):
            g += p(f"M{x0} {ya + off} L{x1} {yb + off} M{x0} {h - 13 + ya * .8 - off:.1f} L{x1} {h - 13 + yb * .8 - off:.1f}", stroke="#DDB568", w=wd, o=o)
        b += clip(f"pg{k}", page, g)
        if k:
            b += p(f"M{x0} {ya} V{h - 13 + ya * .8:.1f}", stroke="#1D0706" if k % 2 else "#A8483C", w=.8, o=.8)
    for s in (1, -1):
        g = p("M5 24 V16 H13 M5 30 C11 30 11 22 19 22 V14", stroke="#DDB568", w=.9)
        g2 = p(f"M5 {h - 26} V{h - 15} H13 M5 {h - 32} C11 {h - 32} 11 {h - 22} 19 {h - 22} V{h - 13}", stroke="#DDB568", w=.9)
        b += g + g2 if s == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g + g2}</g>'
    extra = ('<linearGradient id="leafL"><stop stop-color="#4E1613"/><stop offset=".9" stop-color="#64201B"/><stop offset="1" stop-color="#6E2620"/></linearGradient>'
             '<linearGradient id="leafR"><stop stop-color="#34100D"/><stop offset=".12" stop-color="#431412"/><stop offset="1" stop-color="#4E1814"/></linearGradient>')
    return w, h, extra, b


def notched(x, y, w, h, c):
    return (f"M{x + c} {y} H{x + w - c} A{c} {c} 0 0 0 {x + w} {y + c} V{y + h - c} A{c} {c} 0 0 0 {x + w - c} {y + h} "
            f"H{x + c} A{c} {c} 0 0 0 {x} {y + h - c} V{y + c} A{c} {c} 0 0 0 {x + c} {y}Z")


def plaque():
    w, h = 380, 56
    b = p(notched(4, 4, 372, 48, 7), "#000", o=.4, extra='filter="url(#soft)" transform="translate(0 2.5)"')
    inner = rect(0, 0, w, h, "url(#wood)") + rect(0, 0, w, h, "#000", extra='filter="url(#fiber)" opacity=".5"')
    b += clip("board", notched(3, 2, 374, 50, 7), inner)
    b += p(notched(3, 2, 374, 50, 7), stroke="url(#gold)", w=1.5) + p(notched(4.4, 3.4, 371.2, 47.2, 7), stroke="#3E0D10", w=.6, o=.7)
    b += p(notched(7.5, 6.5, 365, 41, 6), stroke="#E6C176", w=.55, o=.85)
    for x in (14, 366):
        b += at(x, 27, p("M0 -6 L4 0 L0 6 L-4 0Z", "#5E1719", "#E6C176", .7) + circ(0, 0, 1.2, "#F6DDA8"))
    return w, h, "", b


def lintel():
    w, h = 380, 44
    b = rect(4, 5, 372, 36, "#000", 2, 'opacity=".4" filter="url(#soft)"')
    b += rect(3, 3, 374, 37, "url(#night)", 1.5) + rect(3, 3, 374, 37, "#000", 1.5, 'filter="url(#fiber)" opacity=".35"')
    b += rect(3, 3, 374, 6, "url(#beam)") + p("M3 9.4 H377", stroke="#E6C176", w=.9) + p("M3 11.6 H377", stroke="#E6C176", w=.35, o=.7)
    b += rect(3, 3, 374, 37, "none", 1.5, 'stroke="#C99448" stroke-width="1"')
    for s in (1, -1):
        g = rect(1, 1, 9, 41, "url(#goldh)", 1.6, 'stroke="#5E3C17" stroke-width=".5"') + p("M1.4 5 H9.6 M1.4 38 H9.6", stroke="#6A431B", w=.5)
        g += "".join(key(3, 8 + i * 5.7, 4.2, "#6A431B", .6) for i in range(5))
        b += g if s == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g}</g>'
    return w, h, "", b


def envelope():
    w, h = 380, 92
    b = rect(5, 6, 370, 82, "#000", 5, 'opacity=".42" filter="url(#soft)"')
    inner = rect(0, 0, w, h, "url(#wood)") + rect(0, 0, w, h, "#fff", extra='filter="url(#paper)" opacity=".3"')
    for i in range(20):
        for j in range(5):
            x, y = 10 + i * 19 + (j % 2) * 9.5, 12 + j * 17
            inner += p(f"M{x - 7} {y} C{x - 3} {y - 4} {x + 3} {y - 4} {x + 7} {y} C{x + 3} {y + 4} {x - 3} {y + 4} {x - 7} {y}Z", stroke="#F0B27C", w=.4, o=.16)
    flap = "M2 2 H378 V14 C300 20 236 33 204 41 C195 43.4 185 43.4 176 41 C144 33 80 20 2 14Z"
    inner += p(flap, "#000", o=.5, extra='filter="url(#soft)" transform="translate(0 2.4)"') + p(flap, "url(#flap)")
    inner += p("M2 14 C80 20 144 33 176 41 C185 43.4 195 43.4 204 41 C236 33 300 20 378 14", stroke="#DDB568", w=1.1)
    inner += p("M2 11 C80 17 144 30 177 38 C185 40 195 40 203 38 C236 30 300 17 378 11", stroke="#DDB568", w=.4, o=.75)
    b += clip("env", "M7 2 H373 A5 5 0 0 1 378 7 V83 A5 5 0 0 1 373 88 H7 A5 5 0 0 1 2 83 V7 A5 5 0 0 1 7 2Z", inner)
    b += rect(2, 2, 376, 86, "none", 5, 'stroke="#C99448" stroke-width="1"')
    for s in (1, -1):
        g = at(9, 80, cloud(o=.75), .55)
        b += g if s == 1 else f'<g transform="translate({w} 0) scale(-1 1)">{g}</g>'
    extra = '<linearGradient id="flap" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#7E2022"/><stop offset="1" stop-color="#98302D"/></linearGradient>'
    return w, h, extra, b


def slip():
    w, h = 340, 34
    outline = "M4 2.5 C60 1.6 120 2.8 170 2 C230 1.4 290 2.8 336 2.2 C338.4 8 338 24 336 30 C290 31 230 29.8 170 30.6 C120 31.2 60 29.8 4 30.4 C1.8 24 2 8 4 2.5Z"
    b = p(outline, "#000", o=.45, extra='filter="url(#soft)" transform="translate(0 2)"')
    inner = rect(0, 0, w, h, "url(#bamboo)") + rect(0, 0, w, h, "#000", extra='filter="url(#fiber)" opacity=".42"') + rect(0, 0, w, h, "#fff", extra='filter="url(#fibre2)" opacity=".22"')
    inner += p("M0 4.4 H340", stroke="#E3C88C", w=1, o=.5)
    for x in (45, 305):
        inner += p(f"M{x} 0 C{x - 1.6} 12 {x - 1.6} 22 {x} 34", stroke="#33220D", w=1.4, o=.65) + p(f"M{x + 1.7} 0 C{x + .1} 12 {x + .1} 22 {x + 1.7} 34", stroke="#DCBE80", w=.8, o=.6)
    b += clip("cane", outline, inner) + p(outline, stroke="#2B1C0A", w=.7)
    for x in (22, 318):
        for dx in (-2.3, 2.3):
            b += p(f"M{x + dx} 0 V34", stroke="#4A0F12", w=3.6) + p(f"M{x + dx} 0 V34", stroke="#A8322F", w=2.6)
            for y in range(0, 35, 3):
                b += p(f"M{x + dx - 1.2} {y + 1.6} L{x + dx + 1.2} {y}", stroke="#E58A6C", w=.55, o=.8)
    return w, h, "", b


def cord():
    w, h = 16, 34
    b = ""
    for dx in (-1.5, 1.5):
        b += p(f"M{8 + dx} 0 V22", stroke="#4A0F12", w=2.2) + p(f"M{8 + dx} 0 V22", stroke="#C99448", w=1.5)
        for y in range(0, 22, 2):
            b += p(f"M{8 + dx - .6} {y + 1} L{8 + dx + .6} {y}", stroke="#6A431B", w=.4)
    b += p("M8 9 l-4.6 5 4.6 5 4.6 -5Z", "url(#beam)", "#DDB568", .8)
    b += circ(8, 26, 4.4, "none", "#5E3C17", 3) + circ(8, 26, 4.4, "none", "url(#gold)", 2)
    return w, h, "", b


def lamp():
    """One lantern of the string: opaque metalwork, translucent shading."""
    w, h = 34, 46
    cx, cy, rx, ry = 17, 21, 14, 11
    b, body = "", ""
    edge = (f"M{cx - 6} {cy - ry} C{cx - rx * 1.18:.2f} {cy - ry * .62:.2f} {cx - rx * 1.18:.2f} {cy + ry * .62:.2f} {cx - 6} {cy + ry} "
            f"H{cx + 6} C{cx + rx * 1.18:.2f} {cy + ry * .62:.2f} {cx + rx * 1.18:.2f} {cy - ry * .62:.2f} {cx + 6} {cy - ry}Z")
    body += rect(0, 0, w, h, "url(#dim)")
    for k in range(1, 8):
        y = cy - ry + k * 2.75
        body += p(f"M2 {y:.2f} H32", stroke="#3E0D10", w=.4, o=.3)
    for k in range(7):
        x = -math.cos(math.pi * k / 6) * rx
        d = f"M{cx + x * .43:.2f} {cy - ry} C{cx + x * 1.18:.2f} {cy - ry * .62:.2f} {cx + x * 1.18:.2f} {cy + ry * .62:.2f} {cx + x * .43:.2f} {cy + ry}"
        body += p(d, stroke="#3E0D10", w=.9, o=.45) + p(d, stroke="#F0CC86", w=.45, o=.85)
    b += clip("bulb", edge, body) + p(edge, stroke="#B98440", w=.7)
    b += p("M17 0 V7", stroke="#C99448", w=.9)
    for y, s in ((cy - ry, 1), (cy + ry, -1)):
        b += at(cx, y, p("M-7 1.2 H7 L5.6 -2.6 H-5.6Z", "url(#gold)", "#5E3C17", .4) + p("M-5.6 -.8 H5.6", stroke="#7E5526", w=.35), 1, 0, 1).replace("scale(1 1.0)", f"scale(1 {s})").replace("scale(1 1)", f"scale(1 {s})")
    b += circ(17, 36, 1.2, "url(#gold)")
    for k in range(5):
        b += p(f"M{16 + k * .5:.1f} 37 L{15 + k:.1f} {44 - (k % 2)}", stroke=("#D4624A", "#A8322F")[k % 2], w=.5)
    extra = '<radialGradient id="dim" cx=".5" cy=".4" r=".55"><stop stop-color="#5A1517" stop-opacity="0"/><stop offset=".5" stop-color="#5A1517" stop-opacity=".08"/><stop offset="1" stop-color="#3E0D10" stop-opacity=".72"/></radialGradient>'
    return w, h, extra, b


def lamp_mask():
    w, h, _, _ = lamp()
    cx, cy, rx, ry = 17, 21, 14, 11
    d = (f"M{cx - 6} {cy - ry} C{cx - rx * 1.18:.2f} {cy - ry * .62:.2f} {cx - rx * 1.18:.2f} {cy + ry * .62:.2f} {cx - 6} {cy + ry} "
         f"H{cx + 6} C{cx + rx * 1.18:.2f} {cy + ry * .62:.2f} {cx + rx * 1.18:.2f} {cy - ry * .62:.2f} {cx + 6} {cy - ry}Z")
    return w, h, "", p(d, "#FFFFFF")


# name: (drawing, pixels per unit, colour bled under transparent edges)
PROPS = {
    "scroll": (scroll, 3, "#6A431B"), "eave": (eave, 3, "#3B2A25"), "ribbon": (ribbon, 3, "#6E1B1D"),
    "lantern": (lantern, 4, "#A8481F"), "fan": (fan, 3, "#5A1517"), "book": (book, 2, "#431412"),
    "plaque": (plaque, 3, "#3E0D10"), "lintel": (lintel, 3, "#2A1712"), "envelope": (envelope, 3, "#5E1719"),
    "slip": (slip, 3, "#33220D"), "cord": (cord, 4, "#8A5F2C"), "lamp": (lamp, 6, "#7E5526"), "lamp-mask": (lamp_mask, 6, "#FFFFFF"),
}


def main():
    keep = pathlib.Path(sys.argv[sys.argv.index("--svg") + 1]) if "--svg" in sys.argv else None
    OUT.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for name, (draw, scale, bleed) in PROPS.items():
            w, h, extra, body = draw()
            svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">'
                   f"<title>NanaType lantern {name}</title><desc>Original vector illustration, CC0-1.0.</desc><defs>{DEFS}{extra}</defs>{body}</svg>")
            path = (keep or pathlib.Path(tmp)) / f"{name}.svg"
            path.write_text(svg)
            raw = pathlib.Path(tmp) / f"{name}.png"
            subprocess.run(["rsvg-convert", "-z", str(scale), path, "-o", raw], check=True)
            # Sampling between pixels must not pull black in from outside.
            subprocess.run(["magick", raw, "-background", bleed, "-alpha", "background", "-strip", "-depth", "8",
                            "-define", "png:compression-level=9", f"PNG32:{OUT / (name + '.png')}"], check=True)
            print(f"{name}: {w * scale} x {h * scale}, {(OUT / (name + '.png')).stat().st_size // 1024} KiB")


main()
