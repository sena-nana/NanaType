#!/usr/bin/env python3
"""Draw the widget props of the lantern skin and render them to PNG.

Original vector illustration, CC0-1.0. Development tool only: needs
`rsvg-convert`, `cwebp` and ImageMagick. The app reads the PNGs, never the SVG.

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
    "face": (lantern, 4, "#A8481F"), "lamp": (lamp, 6, "#7E5526"), "lamp-mask": (lamp_mask, 6, "#FFFFFF"),
}
# The gift alert shows the lantern without its cord and tassel.
CROP = {"face": "464x474+0+35"}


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
            crop = ["-crop", CROP[name], "+repage"] if name in CROP else []
            out = OUT / f"{name}.{'webp' if crop else 'png'}"
            clean = pathlib.Path(tmp) / "clean.png"
            subprocess.run(["magick", raw, *crop, "-background", bleed, "-alpha", "background", "-strip", "-depth", "8",
                            "-define", "png:compression-level=9", f"PNG32:{clean if crop else out}"], check=True)
            if crop:
                subprocess.run(["cwebp", "-quiet", "-q", "90", "-alpha_q", "95", clean, "-o", out], check=True)
            print(f"{name}: {out.stat().st_size // 1024} KiB")


main()
