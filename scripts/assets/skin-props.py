#!/usr/bin/env python3
"""Draw the few widget pictures the built-in skins need, as WebP.

One picture per skin at most, and no motif shared between two skins: see
docs/skin-art-direction.md. Original vector art, CC0-1.0. Development tool
only: needs `rsvg-convert` and ImageMagick.

    python3 scripts/assets/skin-props.py [skin ...]
"""
import math
import pathlib
import random
import subprocess
import sys

BUILTIN = pathlib.Path(__file__).resolve().parents[2] / "crates/skin/builtin"
SCALE = 2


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
    """The striped edge of an airmail envelope."""
    stripes = "".join(path(f"M{x} -4h11l-52 112h-11Z", ("#a92f4c", "#fffaf2", "#5b7fa8", "#fffaf2")[i % 4]) for i, x in enumerate(range(0, 520, 11)))
    outer, inner = "M5 5H435V99H5Z", "M10 10H430V94H10Z"
    return "airmail", (440, 104, f'<defs>{SOFT}{linear("sheet", [(0, "#fffdf8"), (1, "#faf1e8")])}<clipPath id="edge"><path d="{outer}"/></clipPath></defs>'
                       + path(outer, "#4e2a33", o=.25, extra='filter="url(#soft)" transform="translate(0 2)"') + f'<g clip-path="url(#edge)" opacity=".9">{stripes}</g>' + path(inner, "url(#sheet)"))


def celestial():
    """The month fills from a new moon to a full one."""
    r = 8.2

    def moon(i, x, y):
        lit = (i + 1) / 10
        inner = r * (1 - 2 * lit)
        far = f"A{abs(inner):.2f} {r} 0 0 {0 if inner > 0 else 1} {x:.2f} {y - r:.2f}"
        return f"M{x:.2f} {y - r:.2f}A{r} {r} 0 0 1 {x:.2f} {y + r:.2f}{far}Z"
    disc = lambda i, x, y: f'<circle cx="{x:.2f}" cy="{y}" r="9" fill="none" stroke="#c9a35a" stroke-width=".8" opacity=".8"/>'
    return "moons", meter(10, moon, "#1b1638", "none", 0, disc)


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


SKINS = {f.__name__: f for f in (halo, gothic, comic, love_letter, celestial, pixel, parchment)}


def main():
    for skin in sys.argv[1:] or SKINS:
        name, (w, h, body) = SKINS[skin]()
        out = BUILTIN / skin / "props" / f"{name}.webp"
        out.parent.mkdir(exist_ok=True)
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{body}</svg>'
        png = subprocess.run(["rsvg-convert", "-z", str(SCALE)], input=svg.encode(), capture_output=True, check=True).stdout
        subprocess.run(["magick", "png:-", "-strip", "-quality", "90", "-define", "webp:alpha-quality=100",
                        "-define", "webp:method=6", f"webp:{out}"], input=png, check=True)
        print(f"{skin}/{name} {out.stat().st_size}")


if __name__ == "__main__":
    main()
