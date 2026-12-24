#!/usr/bin/env python3
"""Draw the few widget pictures the built-in skins need, as WebP.

No motif is shared between two skins: see docs/skin-art-direction.md. Original vector art, CC0-1.0. Development tool
only: needs `rsvg-convert` and ImageMagick.

    python3 scripts/assets/skin-props.py [skin ...]
"""
import base64
import math
import pathlib
import random
import subprocess
import sys

BUILTIN = pathlib.Path(__file__).resolve().parents[2] / "crates/skin/builtin"
SCALE = 2
SHIFT = 'transform="translate(0 1.2)"'


def path(d, fill="none", stroke="none", w=1.0, o=1.0, extra=""):
    return f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" opacity="{o}" stroke-linejoin="round" {extra}/>'


def poly(points):
    return "M" + "L".join(f"{x:.2f} {y:.2f}" for x, y in points) + "Z"


def polar(cx, cy, r, deg):
    a = math.radians(deg)
    return cx + r * math.cos(a), cy + r * math.sin(a)


def linear(name, stops, x2=0, y2=1):
    return (f'<linearGradient id="{name}" x1="0" y1="0" x2="{x2}" y2="{y2}">'
            + "".join(f'<stop offset="{at}" stop-color="{color}"/>' for at, color in stops) + "</linearGradient>")


SOFT = '<filter id="soft" x="-.3" y="-.6" width="1.6" height="2.2"><feGaussianBlur stdDeviation="2.4"/></filter>'
METER = (428, 20)


def meter(n, hole, wall, ink, w, over=lambda i, x, y: ""):
    """A plate over the goal bar with `n` openings its fill shows through."""
    width, height = METER
    cells = [(i, width / n * (i + .5), height / 2) for i in range(n)]
    holes = "".join(path(hole(*c), "#000") for c in cells)
    size = f'x="-1" y="-1" width="{width + 2}" height="{height + 2}"'
    return (*METER, f'<mask id="holes" maskUnits="userSpaceOnUse" {size}><rect {size} fill="#fff"/>{holes}</mask>'
            f'<rect {size} fill="{wall}" mask="url(#holes)"/>' + "".join(path(hole(*c), stroke=ink, w=w) + over(*c) for c in cells))


def halo():
    """A thin ring of light over the time."""
    ring = '<ellipse cx="60" cy="13" rx="50" ry="6.4" fill="none" stroke="{}" stroke-width="{}" opacity="{}" {}/>'
    return "ring", (120, 26, "<defs>" + SOFT + linear("ice", [(0, "#4aaeff"), (.5, "#a9d8ff"), (1, "#0876d0")], 1, .3) + "</defs>"
                    + ring.format("#8fd0ff", 5, .4, 'filter="url(#soft)"') + ring.format("url(#ice)", 2.4, 1, ""))


def gothic():
    """A gable: the outline alone says cathedral."""
    face = "M6 124V25H100Q132 24 150 5Q168 24 200 25H294V124Z"
    line = "M10 120V29H102Q133 28 150 11Q167 28 198 29H290V120Z"
    return "gable", (300, 130, "<defs>" + SOFT + linear("nave", [(0, "#2a1826"), (1, "#140d16")]) + linear("tin", [(0, "#e4e5ee"), (.5, "#9a9ba8"), (1, "#5c5d68")]) + "</defs>"
                     + path(face, "#000", o=.4, extra='filter="url(#soft)" transform="translate(0 2)"') + path(face, "url(#nave)", "url(#tin)", 1.6) + path(line, stroke="#a8a9b4", w=.6, o=.5))


def comic():
    """Focus lines, the way a page says that time is running out."""
    rnd = random.Random(2)
    box = "M7 8L312 6L311 170L8 172Z"
    rays = ""
    for i in range(84):
        a = 360 * (i + rnd.random() * .7) / 84
        # The lines stop on an ellipse, clear of the digits and the bar.
        k = rnd.uniform(1, 1.16)
        x, y = 160 + 142 * k * math.cos(math.radians(a)), 92 + 76 * k * math.sin(math.radians(a))
        (x1, y1), (x2, y2) = polar(160, 92, 230, math.degrees(math.atan2(y - 92, x - 160)) - .8), polar(160, 92, 230, math.degrees(math.atan2(y - 92, x - 160)) + .8)
        rays += path(poly([(x, y), (x1, y1), (x2, y2)]), "#111")
    return "focus", (320, 180, f'<clipPath id="page"><path d="{box}"/></clipPath>' + path(box, "#111", extra='transform="translate(4 4)"') + path(box, "#fff")
                     + f'<g clip-path="url(#page)">{rays}</g>' + path(box, stroke="#111", w=3))


def love_letter():
    """What lies on a writing desk: a clip, tape, the flap of an open envelope and a postmark."""
    wire = "M5 17V45Q5 53 11 53T17 45V11Q17 4 11.5 4T6 11V40Q6 44.5 9.5 44.5T13 40V17"
    yield "clip", (22, 58, path(wire, stroke="#432730", w=2, o=.28, extra='transform="translate(1 1.6)"') + path(wire, stroke="#a8937c", w=2)
                   + path(wire, stroke="#efe3d0", w=.7, extra='transform="translate(-.4 -.3)"'))
    zig = [(0 if i % 2 else 2, i * 21 / 8) for i in range(9)]
    band = poly(zig + [(64 - x, y) for x, y in zig[::-1]])
    yield "tape", (68, 30, f'<g transform="translate(2 5) rotate(-6 32 10)">{path(band, "#432730", o=.12, extra=SHIFT)}{path(band, "#ead9b4", o=.82)}</g>')
    yield "flap", (440, 19, path("M1 21L42 2Q46 1 50 1H390Q394 1 398 2L439 21Z", "#e3cda9", "#c4a47c", .8)
                   + path("M17 21L50 6H390L423 21Z", "#8e2f45") + path("M34 22V9H406V22Z", "#fffaf0", "#d9c3a2", .7))
    wave = "".join(f"M{x} {y}q7-5 14 0t14 0 12 0" for x, y in ((50, 18), (52, 27), (52, 36), (50, 45)))
    yield "postmark", (94, 64, f'<g fill="none" stroke="#4b4048" stroke-width="1.3" stroke-linecap="round"><circle cx="28" cy="32" r="24"/><circle cx="28" cy="32" r="16"/><path d="{wave}"/></g>')
    yield "ring", (74, 42, path("M50 5C30 1 6 6 4 21 3 36 26 40 43 38 63 36 73 27 69 16 65 5 42 2 24 7", stroke="#a8384f", w=1.5, extra='stroke-linecap="round"'))
    yield "flourish", (258, 12, path("M2 6C46 12 106 11 166 7 180 6 186 3 180 1.5 173 .5 168 6 180 8 202 11 228 5 256 6", stroke="#7e1f35", w=1.5, extra='stroke-linecap="round"'))


def ink():
    """The tip of the bamboo alone, fading into the paper before its stem."""
    art = base64.b64encode((BUILTIN / "ink" / "bamboo.png").read_bytes()).decode()
    return "sprig", (110, 84, '<defs><linearGradient id="fade" x1=".9" y1="0" x2=".72" y2="1"><stop offset=".45" stop-color="#fff"/><stop offset=".95" stop-color="#000"/></linearGradient>'
                     '<mask id="mist"><rect width="110" height="84" fill="url(#fade)"/></mask></defs>'
                     f'<g mask="url(#mist)"><image x="-55" width="165" height="242.4" href="data:image/png;base64,{art}"/></g>')


def celestial():
    """The month fills from a new moon to a full one; the rest is star and chord."""
    r = 8.2

    def moon(i, x, y):
        lit = (i + 1) / 10
        inner = r * (1 - 2 * lit)
        far = f"A{abs(inner):.2f} {r} 0 0 {0 if inner > 0 else 1} {x:.2f} {y - r:.2f}"
        return f"M{x:.2f} {y - r:.2f}A{r} {r} 0 0 1 {x:.2f} {y + r:.2f}{far}Z"
    disc = lambda i, x, y: f'<circle cx="{x:.2f}" cy="{y}" r="9" fill="none" stroke="#c9a35a" stroke-width=".8" opacity=".8"/>'
    yield "moons", meter(10, moon, "#1b1638", "none", 0, disc)

    gold = "#ecca8c"

    def star(x, y, k):
        h = 5.5 * k
        return (f'<circle cx="{x}" cy="{y}" r="{7 * k}" fill="#ffd98f" fill-opacity=".16"/>'
                + path(f"M{x} {y - h}Q{x} {y} {x + h} {y}Q{x} {y} {x} {y + h}Q{x} {y} {x - h} {y}Q{x} {y} {x} {y - h}Z", "#fff6dd"))
    yield "asterism", (110, 104, path("M20 92L46 52L74 12L98 56L70 80L46 52M98 56L74 12", stroke=gold, w=.8, o=.6)
                       + star(20, 92, .75) + star(46, 52, .9) + star(98, 56, .75) + star(70, 80, .6)
                       + f'<circle cx="74" cy="12" r="8" fill="#17113a" stroke="{gold}" stroke-width="1.1"/>' + star(74, 12, .85))

    def node(i):
        x, y = polar(46, 46, 44.5, 22.5 + 45 * i)
        return (f'<circle cx="{x:.2f}" cy="{y:.2f}" r="2.2" fill="#17113a" stroke="{gold}"/>'
                f'<circle cx="{x:.2f}" cy="{y:.2f}" r=".8" fill="#ffe9b8"/>')
    squares = "".join(poly([polar(46, 46, 44.5, a + 90 * i) for i in range(4)]) for a in (22.5, 67.5))
    yield "bezel", (92, 92, f'<circle cx="46" cy="46" r="44.5" fill="#140f34" stroke="{gold}" stroke-width="1.2"/>'
                    + path(squares, stroke=gold, w=.8, o=.38) + "".join(node(i) for i in range(8))
                    + f'<circle cx="46" cy="46" r="32" fill="none" stroke="{gold}" stroke-width="1.1"/>')


def tidal():
    """A few bubbles rising in the water, and a big one to look through."""
    ring = 'fill="#d6faf5" fill-opacity=".10" stroke="#d6faf5" stroke-opacity=".6" stroke-width=".8"'
    rise = [(14, 74, 8), (30, 48, 5), (18, 28, 3), (30, 90, 3.5), (25, 8, 2)]
    yield "bubbles", (40, 100, "".join(f'<circle cx="{x}" cy="{y}" r="{r}" {ring}/>' for x, y, r in rise)
                      + path("M9 70A6 6 0 0 1 14 67.5M27.5 45.5A3.5 3.5 0 0 1 30 44.3", stroke="#fff", w=1.2, extra='stroke-linecap="round"'))
    yield "bubble", (78, 78, '<defs><radialGradient id="rim" cx=".5" cy=".42" r=".72"><stop offset=".58" stop-color="#bff5ef" stop-opacity="0"/>'
                     '<stop offset=".72" stop-color="#bff5ef" stop-opacity=".4"/></radialGradient><radialGradient id="glint"><stop stop-color="#fff"/>'
                     '<stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient></defs><circle cx="39" cy="39" r="39" fill="url(#rim)"/>'
                     '<ellipse cx="23.5" cy="13.5" rx="16" ry="9.5" fill="url(#glint)"/>')


def pixel():
    """Hearts, the way a handheld counts lives."""
    ink = [".##...##.", "#..#.#..#", "#...#...#", "#.......#", ".#.....#.", "..#...#..", "...#.#...", "....#...."]
    body = [".........", ".##...##.", ".###.###.", ".#######.", "..#####..", "...###...", "....#....", "........."]

    def cells(rows, x, y):
        left = round(x) - 9
        return "".join(f"M{left + c * 2} {y - 8 + r * 2}h2v2h-2Z" for r, row in enumerate(rows) for c, v in enumerate(row) if v == "#")
    return "hearts", meter(12, lambda i, x, y: cells(body, x, y), "#9bbc0f", "none", 0,
                           lambda i, x, y: path(cells(ink, x, y), "#0f380f", extra='shape-rendering="crispEdges"'))


def parchment():
    """The dotted way across the map, and the cross at its end."""
    n = 22

    def mark(i, x, y):
        if i == n - 1:
            arm = [(-7, -4.6), (-4.6, -7), (0, -2.4), (4.6, -7), (7, -4.6), (2.4, 0), (7, 4.6), (4.6, 7), (0, 2.4), (-4.6, 7), (-7, 4.6), (-2.4, 0)]
            return poly([(x + a, y + b) for a, b in arm])
        lift, tilt = 3.4 * math.sin(i * .62), 2.1 * math.cos(i * .62)
        return poly([(x - 6, y + lift - tilt / 2 - 1.7), (x + 6, y + lift + tilt / 2 - 1.7), (x + 6, y + lift + tilt / 2 + 1.7), (x - 6, y + lift - tilt / 2 + 1.7)])
    return "route", meter(n, mark, "#f0dfba", "#8a5a2b", .6)


SKINS = {f.__name__: f for f in (halo, gothic, comic, love_letter, ink, celestial, tidal, pixel, parchment)}


def draw(skin, name, w, h, body):
    out = BUILTIN / skin / "props" / f"{name}.webp"
    out.parent.mkdir(exist_ok=True)
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>'
    png = subprocess.run(["rsvg-convert", "-z", str(SCALE)], input=svg.encode(), capture_output=True, check=True).stdout
    subprocess.run(["magick", "png:-", "-strip", "-quality", "90", "-define", "webp:alpha-quality=100",
                    "-define", "webp:method=6", f"webp:{out}"], input=png, check=True)
    print(f"{skin}/{name} {out.stat().st_size}")


def main():
    for skin in sys.argv[1:] or SKINS:
        made = SKINS[skin]()
        for name, (w, h, body) in [made] if isinstance(made, tuple) else made:
            draw(skin, name, w, h, body)


if __name__ == "__main__":
    main()
