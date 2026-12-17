#!/usr/bin/env python3
"""Trigon's interface icons, drawn from a few shared parts so the set stays one family.

    python3 apple/icons/trigon_icons.py            # writes the asset catalogue's tg_* icons
    python3 apple/icons/trigon_icons.py --sheet F  # also a contact sheet (HTML) to review them

Style: graphite and silver, no hue. Solids are isometric in three greys lit from the upper
left with one outline weight; what a command works on is white. Sketch geometry is light
strokes with white points. Arrows and marks are white with a dark edge. 64 x 64 viewBox.

Sizes are set for the ribbon, where an icon is 18-24 pt: the art fills about 4..60 of the
box, a sketch stroke is SK (about 1.5 px at 24 px), construction lines THIN, points DOT_R.
"""
import json
import math
import os
import re
import sys

# Palettes (see Theme in apple/TrigonNative/App/Commands.swift: dark graphite & light chrome).
# Dark and light variants share geometry, optical bounds, and stroke weights; only chrome-facing
# strokes and background fills adapt so every icon stays legible in both appearances.
DARK_PALETTE = {
    "TOP": "#d9dbe0",
    "LEFT": "#a7abb3",
    "RIGHT": "#7c8089",
    "DEEP": "#5d6169",
    "HOT": "#ffffff",         # highlighted faces, arrows, dots, haloed marks (always INK-outlined)
    "HOT_STROKE": "#ffffff",  # un-outlined emphasis strokes & marks directly over chrome
    "INK": "#17171b",         # outlines
    "LINE": "#d8dbe2",        # primary strokes on dark graphite
    "DIM": "#8a8e96",         # construction, secondary
    "CAVITY": "#1f1f23",      # a hole or the inside of a hollow
    "BG": "#28282d",          # dark chrome cut-outs
    "FRAME": "#3a3a41",       # viewport/sketch plane backing
}
LIGHT_PALETTE = {
    "TOP": "#e4e6ec",
    "LEFT": "#b6bac4",
    "RIGHT": "#828794",
    "DEEP": "#5d6169",
    "HOT": "#ffffff",
    "HOT_STROKE": "#14151a",  # crisp ink emphasis over light chrome
    "INK": "#17171b",
    "LINE": "#424652",        # crisp graphite strokes on light chrome
    "DIM": "#8c919e",
    "CAVITY": "#282a32",
    "BG": "#f2f2f5",          # light chrome cut-outs
    "FRAME": "#d8dbe2",
}

TOP = LEFT = RIGHT = DEEP = HOT = HOT_STROKE = INK = LINE = DIM = CAVITY = BG = FRAME = ""


def set_palette(mode="dark"):
    pal = LIGHT_PALETTE if mode == "light" else DARK_PALETTE
    globals().update(pal)


set_palette("dark")

# Canonical stroke weights in 64x64 viewBox units. Every emitted stroke uses one of {0, W, SK, HALO}.
W = 2.6     # outlines on solids, filled marks, dots, construction dashes, interior rules
SK = 4.4    # primary strokes: sketch geometry, constraints, bar icons, highlighted edges
HALO = 7.6  # dark INK backing behind a SK foreground stroke crossing grey solids
THIN = W    # construction and secondary strokes share the exact outline weight
CANONICAL_WEIGHTS = {0.0, W, SK, HALO}

DASH = "5 4"  # construction dashes
DOT_R = 4.4   # a sketch point
ARROW_W, ARROW_HEAD = 4.6, 11.0  # a direction arrow's polygon shaft width and head length
S = 1.2       # isometric scale for a single solid that fills the box

COS, SIN = math.cos(math.radians(30)), math.sin(math.radians(30))


def iso(x, y, z, s=1.0, ox=32.0, oy=40.0):
    """A model point (mm-free units) on the icon: x to the lower right, y to the lower left, z up."""
    return (ox + (x - y) * COS * s, oy + (x + y) * SIN * s - z * s)


def centre_oy(d, h, s=S, cy=32.0):
    """The iso origin that centres a d x d x h box (from -d/2) vertically on cy."""
    return cy + h * s / 2


def pts(ps):
    return " ".join(f"{x:.2f},{y:.2f}" for x, y in ps)


def _w(w, stroke):
    # Dark strokes outline shapes; light ones are geometry and want the sketch weight.
    return w if w is not None else (W if stroke == INK else SK)


def poly(ps, fill, stroke=None, w=None, extra=""):
    stroke = INK if stroke is None else stroke
    w = W if w is None else w
    return f'<polygon points="{pts(ps)}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" stroke-linejoin="round"{extra}/>'


def line(ps, stroke=None, w=None, dash=None, cap="round"):
    stroke = LINE if stroke is None else stroke
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return (f'<polyline points="{pts(ps)}" fill="none" stroke="{stroke}" stroke-width="{_w(w, stroke)}" '
            f'stroke-linecap="{cap}" stroke-linejoin="round"{d}/>')


def path(d, fill="none", stroke=None, w=None, extra=""):
    stroke = LINE if stroke is None else stroke
    return (f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{_w(w, stroke)}" stroke-linecap="round" '
            f'stroke-linejoin="round"{extra}/>')


def dot(x, y, r=DOT_R, fill=None):
    fill = HOT if fill is None else fill
    return f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r:.2f}" fill="{fill}" stroke="{INK}" stroke-width="{W}"/>'


def circle(x, y, r, stroke=None, w=None, fill="none", dash=None):
    stroke = LINE if stroke is None else stroke
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r:.2f}" fill="{fill}" stroke="{stroke}" stroke-width="{_w(w, stroke)}"{d}/>'


def ellipse(x, y, rx, ry, stroke=None, fill="none", w=None, dash=None):
    stroke = INK if stroke is None else stroke
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return (f'<ellipse cx="{x:.2f}" cy="{y:.2f}" rx="{rx:.2f}" ry="{ry:.2f}" fill="{fill}" stroke="{stroke}" '
            f'stroke-width="{_w(w, stroke)}"{d}/>')


def text(x, y, s, size=13, fill=None, weight=700):
    fill = LINE if fill is None else fill
    return (f'<text x="{x}" y="{y}" font-family="Helvetica Neue, Helvetica, Arial, sans-serif" font-size="{size}" '
            f'font-weight="{weight}" fill="{fill}" text-anchor="middle">{s}</text>')


def construction(ps):
    """A dashed construction line (a radius, an axis, a mirror line)."""
    return line(ps, DIM, THIN, DASH)


def haloed(ps, stroke=None, w=SK):
    """A light stroke with a dark edge, so it reads over a grey solid."""
    stroke = HOT if stroke is None else stroke
    return [line(ps, INK, HALO), line(ps, stroke, SK)]


# ---- Solids ---------------------------------------------------------------------------------

def box(x, y, z, dx, dy, dz, s=1.0, ox=32.0, oy=40.0, hot=None, faces=None):
    """An axis box; `hot` whitens one face ("top", "left" = the -x... front-left, "right")."""
    faces = (TOP, LEFT, RIGHT) if faces is None else faces
    P = lambda a, b, c: iso(a, b, c, s, ox, oy)
    top = [P(x, y, z + dz), P(x + dx, y, z + dz), P(x + dx, y + dy, z + dz), P(x, y + dy, z + dz)]
    left = [P(x, y + dy, z), P(x + dx, y + dy, z), P(x + dx, y + dy, z + dz), P(x, y + dy, z + dz)]
    right = [P(x + dx, y, z), P(x + dx, y + dy, z), P(x + dx, y + dy, z + dz), P(x + dx, y, z + dz)]
    t, l, r = faces
    return [
        poly(left, HOT if hot == "left" else l),
        poly(right, HOT if hot == "right" else r),
        poly(top, HOT if hot == "top" else t),
    ]


def cbox(d, h, s=S, hot=None, cy=32.0, ox=32.0, faces=None):
    """A d x d x h box centred in the icon (on cy)."""
    return box(-d / 2, -d / 2, 0, d, d, h, s=s, ox=ox, oy=centre_oy(d, h, s, cy), hot=hot, faces=faces)


def ghost_box(x, y, z, dx, dy, dz, s=1.0, ox=32.0, oy=40.0, stroke=None):
    """The visible edges of a box, dashed: a volume still to come or already gone."""
    stroke = DIM if stroke is None else stroke
    P = lambda a, b, c: iso(a, b, c, s, ox, oy)
    x1, y1, z1 = x + dx, y + dy, z + dz
    return [line([P(x, y1, z), P(x1, y1, z), P(x1, y, z)], stroke, THIN, DASH),
            line([P(x, y, z1), P(x1, y, z1), P(x1, y1, z1), P(x, y1, z1), P(x, y, z1)], stroke, THIN, DASH),
            line([P(x, y1, z), P(x, y1, z1)], stroke, THIN, DASH), line([P(x1, y1, z), P(x1, y1, z1)], stroke, THIN, DASH),
            line([P(x1, y, z), P(x1, y, z1)], stroke, THIN, DASH)]


def cylinder(cx, cy, top, bottom, rx, ry=None, hot=None, side=None, cap=None):
    """An upright cylinder drawn flat (screen coordinates): ellipse cap over a shaded side."""
    side = LEFT if side is None else side
    cap = TOP if cap is None else cap
    ry = ry or rx * 0.42
    side_d = (f"M{cx - rx:.2f},{top:.2f} L{cx - rx:.2f},{bottom:.2f} "
              f"A{rx:.2f},{ry:.2f} 0 0 0 {cx + rx:.2f},{bottom:.2f} L{cx + rx:.2f},{top:.2f} Z")
    shade = (f"M{cx + rx * 0.35:.2f},{bottom + ry * 0.94:.2f} A{rx:.2f},{ry:.2f} 0 0 0 {cx + rx:.2f},{bottom:.2f} "
             f"L{cx + rx:.2f},{top:.2f} L{cx + rx * 0.35:.2f},{top + ry * 0.94:.2f} Z")
    return [
        path(side_d, fill=HOT if hot == "side" else side, stroke=INK),
        path(shade, fill=RIGHT if hot != "side" else "#e9eaee", stroke="none", w=0),
        path(side_d, fill="none", stroke=INK),
        ellipse(cx, top, rx, ry, fill=HOT if hot == "top" else cap),
    ]


def sphere(cx, cy, r, hot=False):
    return [
        circle(cx, cy, r, stroke=INK, fill=HOT if hot else LEFT),
        path(f"M{cx - r * 0.55:.2f},{cy - r * 0.35:.2f} A{r * 0.7:.2f},{r * 0.7:.2f} 0 0 1 {cx + r * 0.25:.2f},{cy - r * 0.75:.2f}",
             stroke=TOP if not hot else "#f2f3f5", w=SK),
        ellipse(cx, cy, r, r * 0.32, stroke=INK, w=W, dash="4 3"),
    ]


def plane(ox=32, oy=40, s=1.0, hot=False, d=16):
    P = lambda a, b: iso(a, b, 0, s, ox, oy)
    return [poly([P(-d, -d), P(d, -d), P(d, d), P(-d, d)], HOT if hot else TOP, extra=' fill-opacity="0.92"')]


def iso_circle(cx, cy, r, s=1.0):
    """The screen ellipse (rx, ry) of a horizontal circle of radius r."""
    return r * s * math.sqrt(2) * COS, r * s * math.sqrt(2) * SIN


# ---- Marks ----------------------------------------------------------------------------------

def _arrow_pts(x0, y0, x1, y1, w, head, both=False):
    a = math.atan2(y1 - y0, x1 - x0)
    ux, uy, nx, ny = math.cos(a), math.sin(a), -math.sin(a), math.cos(a)
    hw = head * 0.62

    def end(xe, ye, sgn):  # the head at (xe, ye), pointing along sgn * u: from shaft's +n side round to its -n side
        bx, by = xe - sgn * ux * head, ye - sgn * uy * head
        return [(bx + nx * w / 2, by + ny * w / 2), (bx + nx * hw, by + ny * hw), (xe, ye),
                (bx - nx * hw, by - ny * hw), (bx - nx * w / 2, by - ny * w / 2)]

    tip = end(x1, y1, 1)
    if both:
        tail = end(x0, y0, -1)  # +n side first, then -n: reverse to walk back along -n then +n
        return tip + tail[::-1]
    return tip + [(x0 - nx * w / 2, y0 - ny * w / 2), (x0 + nx * w / 2, y0 + ny * w / 2)]


def arrow(x0, y0, x1, y1, w=ARROW_W, head=ARROW_HEAD, fill=None):
    """A solid arrow from (x0, y0) to (x1, y1), white with a dark edge."""
    fill = HOT if fill is None else fill
    return poly(_arrow_pts(x0, y0, x1, y1, w, head), fill, stroke=INK, w=W)


def arrow2(x0, y0, x1, y1, w=ARROW_W, head=ARROW_HEAD - 1, fill=None):
    """A solid double-headed arrow: either way."""
    fill = HOT if fill is None else fill
    return poly(_arrow_pts(x0, y0, x1, y1, w, head, both=True), fill, stroke=INK, w=W)


def arc_arrow(cx, cy, rx, ry, a0, a1, head=10.0, w=SK):
    """An arrow along an ellipse about (cx, cy) from angle a0 to a1 (degrees, screen, clockwise
    positive); it ends in a head whose point is at a1, along the curve's tangent there."""
    sgn = 1 if a1 > a0 else -1
    p = lambda a: (cx + rx * math.cos(math.radians(a)), cy + ry * math.sin(math.radians(a)))
    tip = p(a1)
    t = math.radians(a1)
    ux, uy = -rx * math.sin(t) * sgn, ry * math.cos(t) * sgn
    n = math.hypot(ux, uy)
    ux, uy = ux / n, uy / n
    nx, ny = -uy, ux
    steps = max(2, int(abs(a1 - a0)))
    shaft = [p(a0 + (a1 - a0) * k / steps) for k in range(steps + 1)]
    shaft = [q for q in shaft if math.hypot(q[0] - tip[0], q[1] - tip[1]) > head * 0.7] or shaft[:1]
    bx, by = tip[0] - ux * head, tip[1] - uy * head
    hw = head * 0.62
    return [line(shaft, INK, HALO), line(shaft, HOT, SK),
            poly([tip, (bx + nx * hw, by + ny * hw), (bx - nx * hw, by - ny * hw)], HOT, w=W)]


def curved_arrow(cx, cy, r, a0, a1, head=10.0):
    """An arc arrow about (cx, cy) from angle a0 to a1 (degrees, screen, clockwise positive)."""
    return arc_arrow(cx, cy, r, r, a0, a1, head)


def plus_badge(x=50, y=50, r=10):
    return [circle(x, y, r, stroke=INK, fill=HOT, w=W), line([(x - 5, y), (x + 5, y)], INK, W), line([(x, y - 5), (x, y + 5)], INK, W)]


def page(x0=12, y0=6, x1=52, y1=58, fold=11, fill=None):
    """A sheet of paper with a folded corner."""
    fill = TOP if fill is None else fill
    return [poly([(x0, y0), (x1 - fold, y0), (x1, y0 + fold), (x1, y1), (x0, y1)], fill),
            poly([(x1 - fold, y0), (x1 - fold, y0 + fold), (x1, y0 + fold)], LEFT, w=W)]


# ---- Icons ----------------------------------------------------------------------------------
# Each returns a list of SVG elements. Names are the app's ids without the tg_ prefix.

def i_box():
    return cbox(24, 20)


def i_cylinder():
    return cylinder(32, 0, 14, 48, 21)


def i_sphere():
    return sphere(32, 32, 25)


def i_torus():
    return [ellipse(32, 33, 28, 16, fill=LEFT), path("M6,31 A26,13 0 0 1 58,31", stroke=TOP, w=SK),
            ellipse(32, 33, 28, 16), ellipse(32, 30, 11, 5, fill=BG), path("M21,30 A11,5 0 0 0 43,30", stroke=INK, w=W, fill=RIGHT)]


def i_body():
    # A stepped block: a body is any solid, not just a box.
    s, oy = S, centre_oy(24, 20)
    return [*box(-12, -12, 0, 24, 24, 10, s=s, oy=oy), *box(-12, -12, 10, 24, 12, 10, s=s, oy=oy)]


def i_extrude():
    # A profile (white) and the volume it sweeps up to, still dashed: the arrow is the extrusion.
    s, oy = 1.15, 50
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    prof = [P(-13, -13, 0), P(13, -13, 0), P(13, 13, 0), P(-13, 13, 0)]
    return [poly(prof, HOT), *ghost_box(-13, -13, 0, 26, 26, 22, s=s, oy=oy), arrow(32, 50, 32, 4)]


def i_presspull():
    # A solid whose top face (white) is pushed or pulled: either way.
    s = 1.1
    oy = 56 - 13 * s
    return [*box(-13, -13, 0, 26, 26, 12, s=s, oy=oy, hot="top"), arrow2(32, 41, 32, 3)]


def i_revolve():
    # A profile (white) beside its axis, turned round it: its mirror image dashed, an arc arrow round the foot.
    return [path("M32,48 L10,48 L10,30 L22,24 L22,10 L32,10", stroke=DIM, w=THIN, extra=f' stroke-dasharray="{DASH}"'),
            path("M32,48 L32,10 L42,10 L42,24 L54,30 L54,48 Z", fill=HOT, stroke=INK),
            construction([(32, 2), (32, 62)]),
            *arc_arrow(32, 48, 26, 9, 160, 20, head=9)]


def i_sweep():
    # A profile (white) carried along a path: a swept tube polygon stroked at W, its far end lit.
    p0, p1, p2, p3 = (8.0, 54.0), (18.0, 18.0), (44.0, 50.0), (56.0, 12.0)
    upper, lower = [], []
    half = 5.4
    for i in range(25):
        t = i / 24.0
        mt = 1.0 - t
        x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
        y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
        dx = 3 * mt**2 * (p1[0] - p0[0]) + 6 * mt * t * (p2[0] - p1[0]) + 3 * t**2 * (p3[0] - p2[0])
        dy = 3 * mt**2 * (p1[1] - p0[1]) + 6 * mt * t * (p2[1] - p1[1]) + 3 * t**2 * (p3[1] - p2[1])
        n = math.hypot(dx, dy) or 1.0
        nx, ny = -dy / n, dx / n
        upper.append((x + nx * half, y + ny * half))
        lower.append((x - nx * half, y - ny * half))
    return [poly(upper + lower[::-1], LEFT, stroke=INK, w=W),
            ellipse(8, 54, 8, 4, fill=HOT), ellipse(56, 12, 8, 4, fill=TOP)]


def i_loft():
    # A solid lofted from a white section below to a smaller one above.
    return [path("M10,52 L20,14 L44,14 L54,52 A22,8 0 0 1 10,52 Z", fill=LEFT, stroke=INK),
            path("M32,14 L44,14 L54,52 A22,8 0 0 1 32,60 Z", fill=RIGHT, stroke="none", w=0),
            path("M10,52 L20,14 L44,14 L54,52 A22,8 0 0 1 10,52 Z", stroke=INK),
            ellipse(32, 52, 22, 8, fill=HOT), poly([(20, 14), (44, 14), (39, 5), (25, 5)], TOP)]


def i_offset_face():
    # One face (white) moved out along its normal: the block grows by the offset (where the
    # face was, dashed), the arrow the way it moved.
    s, oy, ox = 1.1, 45, 18
    P = lambda x, y, z: iso(x, y, z, s, ox, oy)
    return [*box(-12, -12, 0, 32, 24, 20, s=s, ox=ox, oy=oy, hot="right"),
            line([P(12, 12, 0), P(12, 12, 20), P(12, -12, 20)], INK, W, "3 3"),
            arrow(*P(20, 0, 10), *P(40, 0, 10))]


def i_hole():
    # A plate with a hole drilled in it: the hole's mouth white, its far wall in shade.
    s = S
    oy = centre_oy(28, 10, s)
    cx, cy = iso(0, 0, 10, s, 32, oy)
    rx, ry = iso_circle(0, 0, 8.5, s)
    wall = f"M{cx - rx:.2f},{cy:.2f} A{rx:.2f},{ry:.2f} 0 0 1 {cx + rx:.2f},{cy:.2f} A{rx:.2f},{ry * 0.2:.2f} 0 0 0 {cx - rx:.2f},{cy:.2f} Z"
    return [*box(-14, -14, 0, 28, 28, 10, s=s, oy=oy), ellipse(cx, cy, rx, ry, fill=CAVITY, w=0, stroke="none"),
            path(wall, fill=RIGHT, stroke="none", w=0), ellipse(cx, cy, rx, ry, stroke=INK, w=HALO),
            ellipse(cx, cy, rx, ry, stroke=HOT, w=SK)]


def _hollow(d=26, h=18, t=3.5, s=S, rim=None, oy=None):
    """A box hollowed out, open at the top: its walls' cut top `rim`, the inside in shadow."""
    rim = HOT if rim is None else rim
    oy = oy if oy is not None else centre_oy(d, h, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    a, b, i0, i1 = -d / 2, d / 2, -d / 2 + t, d / 2 - t
    zf = t
    inner_back_x = [P(i0, i0, h), P(i0, i1, h), P(i0, i1, zf), P(i0, i0, zf)]  # the far -x wall, facing +x
    inner_back_y = [P(i0, i0, h), P(i1, i0, h), P(i1, i0, zf), P(i0, i0, zf)]  # the far -y wall, facing +y
    floor = [P(i0, i0, zf), P(i1, i0, zf), P(i1, i1, zf), P(i0, i1, zf)]
    outer = box(a, a, 0, d, d, h, s=s, oy=oy)[:2]
    o = [P(a, a, h), P(b, a, h), P(b, b, h), P(a, b, h)]
    n = [P(i0, i0, h), P(i0, i1, h), P(i1, i1, h), P(i1, i0, h)]
    ring = f"M{pts(o).replace(' ', ' L')} Z M{pts(n).replace(' ', ' L')} Z"
    return [poly(floor, CAVITY), poly(inner_back_y, LEFT), poly(inner_back_x, RIGHT), *outer,
            path(ring, fill=rim, stroke=INK, w=W, extra=' fill-rule="evenodd"')]


def i_shell():
    return _hollow()


def i_draft():
    # A block whose two front faces lean in by the draft angle (one white), the pull direction up.
    s, oy, k = 1.15, 54, 7
    P = lambda x, y, z: iso(x, y, z, s, 28, oy)
    h = 20
    top = [P(-13, -13, h), P(13 - k, -13, h), P(13 - k, 13 - k, h), P(-13, 13 - k, h)]
    left = [P(-13, 13, 0), P(13, 13, 0), P(13 - k, 13 - k, h), P(-13, 13 - k, h)]
    right = [P(13, -13, 0), P(13, 13, 0), P(13 - k, 13 - k, h), P(13 - k, -13, h)]
    return [poly(left, LEFT), poly(right, HOT), poly(top, TOP), arrow(54, 34, 54, 4)]


def i_fillet():
    # A block whose front top edge is a quarter round, the round white.
    s = 1.25
    oy = centre_oy(24, 16, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    r = 9
    arc = [(12 - r + r * math.sin(math.radians(a)), 16 - r + r * math.cos(math.radians(a))) for a in range(0, 91, 10)]  # (y, z)
    top = [P(-12, -12, 16), P(12, -12, 16), P(12, 12 - r, 16), P(-12, 12 - r, 16)]
    left = [P(-12, 12, 0), P(12, 12, 0), P(12, 12, 16 - r), P(-12, 12, 16 - r)]
    right = [P(12, -12, 0), P(12, 12, 0)] + [P(12, y, z) for y, z in reversed(arc)] + [P(12, -12, 16)]
    round_ = [P(-12, y, z) for y, z in arc] + [P(12, y, z) for y, z in reversed(arc)]
    return [poly(left, LEFT), poly(right, RIGHT), poly(top, TOP), poly(round_, HOT)]


def i_chamfer():
    # A block whose front top edge is cut flat, the cut white.
    s = 1.25
    oy = centre_oy(24, 16, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    c = 8
    top = [P(-12, -12, 16), P(12, -12, 16), P(12, 12 - c, 16), P(-12, 12 - c, 16)]
    left = [P(-12, 12, 0), P(12, 12, 0), P(12, 12, 16 - c), P(-12, 12, 16 - c)]
    right = [P(12, -12, 0), P(12, 12, 0), P(12, 12, 16 - c), P(12, 12 - c, 16), P(12, -12, 16)]
    cut = [P(-12, 12 - c, 16), P(12, 12 - c, 16), P(12, 12, 16 - c), P(-12, 12, 16 - c)]
    return [poly(left, LEFT), poly(right, RIGHT), poly(top, TOP), poly(cut, HOT)]


def i_thread():
    out = cylinder(32, 0, 10, 50, 15)
    for k in range(6):
        y = 15 + k * 6.6
        out.append(path(f"M17,{y:.1f} Q32,{y + 6:.1f} 47,{y - 2.5:.1f}", stroke=INK, w=W))
    return out


def i_mirror():
    # A block, the mirror plane (dashed), the block's image (white) on the other side.
    s = 1.15
    return [*box(-6.5, -6.5, 0, 13, 13, 16, s=s, ox=16, oy=41), construction([(32, 2), (32, 62)]),
            *box(-6.5, -6.5, 0, 13, 13, 16, s=s, ox=48, oy=41, faces=(HOT, TOP, LEFT))]


def i_pattern():
    out = []
    s = 1.05
    oy = centre_oy(30, 12, s)
    for i, j in [(0, 0), (1, 0), (0, 1), (1, 1)]:
        out += box(-15 + i * 17, -15 + j * 17, 0, 13, 13, 12, s=s, oy=oy, hot="top" if (i, j) == (0, 0) else None)
    return out


def i_pattern_circ():
    out = [circle(32, 32, 21, DIM, THIN, dash=DASH)]
    for k in range(6):
        a = math.radians(-90 + k * 60)
        out.append(circle(32 + 21 * math.cos(a), 32 + 21 * math.sin(a), 7, INK, W, fill=HOT if k == 0 else LEFT))
    return out


def i_combine():
    s = 1.2
    return [*box(-15, -6, 0, 18, 15, 16, s=s, oy=45), *box(-3, -17, 0, 15, 20, 11, s=s, oy=45, faces=(HOT, TOP, LEFT))]


def i_split_body():
    # A block cut in two by a plane (white) between the halves.
    s, oy = 1.2, 46
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    cut = [P(-17, 0, -3), P(17, 0, -3), P(17, 0, 23), P(-17, 0, 23)]
    return [*box(-13, -13, 0, 26, 10, 18, s=s, oy=oy), poly(cut, HOT, extra=' fill-opacity="0.95"'),
            *box(-13, 3, 0, 26, 10, 18, s=s, oy=oy)]


def i_scale():
    # A block and the larger block it scales to (dashed), the arrow from corner to corner.
    s, oy = 1.1, 58
    return [*ghost_box(-12, -12, 0, 24, 24, 24, s=s, ox=36, oy=oy - 4), *box(-12, -12, 0, 14, 14, 12, s=s, ox=26, oy=oy),
            arrow(32, 30, 54, 8)]


def i_move():
    s = 1.0
    oy = centre_oy(16, 14, s)
    return [*cbox(16, 14, s=s), arrow(32, oy - 22, 32, 3), arrow(44, 37, 60, 46), arrow(20, 37, 4, 46)]


def i_offset():
    # A sketch chain and its offset copy (white), the arrow across the gap.
    return [path("M6,58 L6,26 L26,6 L58,6", stroke=LINE), path("M22,58 L22,33 L33,22 L58,22", stroke=HOT_STROKE),
            line([(40, 11), (40, 17)], DIM, THIN), dot(40, 22, 3.4)]


def i_thicken():
    # A surface (dashed) grown into a solid sheet, the arrow its thickness.
    return [path("M4,52 Q32,22 60,52 L60,40 Q32,10 4,40 Z", fill=LEFT, stroke=INK),
            path("M4,40 Q32,10 60,40", stroke=HOT_STROKE, w=SK), arrow(32, 38, 32, 3, w=4, head=9)]


def i_emboss():
    s = S
    oy = centre_oy(30, 6, s)
    return [*box(-15, -15, 0, 30, 30, 6, s=s, oy=oy), text(32, 45, "T", 34, INK, 800), text(32, 41, "T", 34, HOT, 800)]


def _open_box():
    # A shelled box, open at the top: its wall tops light, its inside in shadow.
    return _hollow(28, 14, 3, 1.15, TOP)


def _ob(x, y, z):
    return iso(x, y, z, 1.15, 32, centre_oy(28, 14, 1.15))


def _wall(y, x0, x1, t=1.8, z0=3, z1=14):
    # A wall across the box at y, from x0 to x1, facing the viewer: its face white, its top light.
    return [poly([_ob(x0, y + t, z1), _ob(x1, y + t, z1), _ob(x1, y + t, z0), _ob(x0, y + t, z0)], HOT, w=W),
            poly([_ob(x0, y - t, z1), _ob(x1, y - t, z1), _ob(x1, y + t, z1), _ob(x0, y + t, z1)], TOP, w=W)]


def _sides():
    # The box's outer sides again, over what stands inside it.
    return box(-14, -14, 0, 28, 28, 14, s=1.15, oy=centre_oy(28, 14, 1.15))[:2]


def i_rib():
    return [*_open_box(), *_wall(-1, -11, 11, t=2.2), *_sides()]


def i_web():
    return [*_open_box(), *_wall(-6, -11, 11, t=1.6), *_wall(3, -11, 11, t=1.6), *_sides()]


def i_coil():
    # A helix of three turns, round wire: the back half of each turn dim, the front light.
    out = []
    for k in range(3):
        y = 10 + k * 13
        out.append(path(f"M56,{y} A24,7 0 0 0 8,{y + 6.5}", stroke=DIM, w=SK))
    for k in range(3):
        y = 10 + k * 13
        d = f"M8,{y + 6.5} A24,7 0 0 0 56,{y + 13}"
        out += [path(d, stroke=INK, w=HALO), path(d, stroke=TOP, w=SK)]
    return out


def i_cam():
    # An egg-shaped cam on its shaft, a follower riding its top.
    return [path("M30,60 C10,60 8,40 15,31 C22,21 40,21 46,32 C52,43 50,60 30,60 Z", fill=LEFT, stroke=INK),
            circle(30, 45, 5, stroke=INK, w=W, fill=BG),
            poly([(25, 4), (35, 4), (35, 24), (25, 24)], HOT),
            arrow2(52, 24, 52, 3, w=3.8, head=8)]


def i_contact():
    # Two blocks meeting at a face, the contact white between them.
    s = 1.15
    return [*box(-17, -7, 0, 15, 14, 16, s=s, ox=29, oy=42), *box(2, -7, 0, 15, 14, 16, s=s, ox=35, oy=42),
            *haloed([iso(0, -7, 16, s, 32, 42), iso(0, 7, 16, s, 32, 42), iso(0, 7, 0, s, 32, 42)], HOT, 3.6)]


def i_decal():
    # A picture laid on a block's top face: a white frame with a hill and a sun.
    s = S
    oy = centre_oy(28, 12, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    pic = [P(-10, -10, 12), P(10, -10, 12), P(10, 10, 12), P(-10, 10, 12)]
    hill = [P(-10, 10, 12), P(-2, -2, 12), P(3, 3, 12), P(10, -4, 12), P(10, 10, 12)]
    sx, sy = P(4, -6, 12)
    return [*box(-14, -14, 0, 28, 28, 12, s=s, oy=oy), poly(pic, HOT, w=W), poly(hill, RIGHT, w=W), ellipse(sx, sy, 4, 2.4, fill=LEFT, w=W)]


def i_remove():
    # A body taken away: its outline ghosted, a cross over it.
    s = S
    return [*ghost_box(-12, -12, 0, 24, 24, 20, s=s, oy=centre_oy(24, 20, s)),
            *haloed([(18, 18), (46, 46)], HOT), *haloed([(46, 18), (18, 46)], HOT)]


def i_config():
    # Variants of one part: a small and a large block, the large one lit, a table's rows beside.
    return [*box(-6, -6, 0, 12, 12, 9, s=1.1, ox=14, oy=54), *box(-10, -10, 0, 20, 20, 16, s=1.1, ox=40, oy=50, hot="top"),
            line([(6, 8), (28, 8)], LINE, SK), line([(6, 17), (28, 17)], DIM, SK), line([(6, 26), (20, 26)], DIM, SK)]


def i_text():
    return [text(32, 47, "Aa", 34, LINE, 800)]


def i_boss():
    s = S
    oy = 44 + 8 * s
    return [*box(-15, -15, 0, 30, 30, 6, s=s, oy=oy), *cylinder(32, 0, 11, iso(0, 0, 6, s, 32, oy)[1], 9, hot="top")]


def i_rest():
    # A plate with a ledge stepped up on it, the ledge's face white.
    s = S
    oy = centre_oy(30, 12, s)
    return [*box(-15, -15, 0, 30, 30, 6, s=s, oy=oy), *box(-15, -15, 6, 30, 12, 6, s=s, oy=oy, hot="left")]


def i_lip():
    # A wall's section with the lip (white) standing on its edge.
    return [poly([(8, 58), (8, 18), (28, 18), (28, 28), (36, 28), (36, 58)], LEFT), poly([(28, 6), (56, 6), (56, 18), (28, 18)], HOT),
            poly([(28, 18), (40, 18), (40, 28), (28, 28)], HOT)]


def i_snap_fit():
    # A cantilever hook (grey) with its catch (white), the arrow the way it springs in.
    return [poly([(8, 60), (8, 10), (24, 10), (36, 22), (24, 22), (24, 60)], LEFT), poly([(24, 10), (40, 10), (40, 16), (36, 22)], HOT),
            line([(48, 30), (60, 30)], DIM, THIN), arrow(58, 40, 42, 40, w=4, head=9)]


def i_rack_pinion():
    out = []
    cx, cy, r = 32, 22, 12.5
    for k in range(10):
        a = math.radians(k * 36 + 18)
        out.append(line([(cx + r * math.cos(a), cy + r * math.sin(a)), (cx + (r + 5) * math.cos(a), cy + (r + 5) * math.sin(a))], INK, HALO))
        out.append(line([(cx + r * math.cos(a), cy + r * math.sin(a)), (cx + (r + 4) * math.cos(a), cy + (r + 4) * math.sin(a))], LEFT, SK))
    out += [circle(cx, cy, r, INK, W, fill=LEFT), circle(cx, cy, 4.5, INK, W, fill=BG)]
    out.append(poly([(4, 48), (60, 48), (60, 60), (4, 60)], HOT))
    for k in range(9):
        out.append(poly([(5 + k * 6.3, 48), (7.5 + k * 6.3, 42), (9.5 + k * 6.3, 42), (12 + k * 6.3, 48)], HOT, w=W))
    return out


def i_gear():
    out = []
    cx, cy = 32, 32
    for k in range(12):
        a = math.radians(k * 30)
        out.append(line([(cx + 20 * math.cos(a), cy + 20 * math.sin(a)), (cx + 27 * math.cos(a), cy + 27 * math.sin(a))], INK, HALO))
        out.append(line([(cx + 20 * math.cos(a), cy + 20 * math.sin(a)), (cx + 26 * math.cos(a), cy + 26 * math.sin(a))], LEFT, SK))
    out += [circle(cx, cy, 21, INK, W, fill=LEFT), circle(cx, cy, 8, INK, W, fill=BG)]
    return out


def i_screw():
    out = cylinder(32, 0, 7, 15, 16, hot="top")
    out += cylinder(32, 0, 22, 56, 7.5)
    for k in range(5):
        y = 27 + k * 6
        out.append(line([(24.5, y + 2.5), (39.5, y - 1.5)], INK, W))
    out.append(line([(26, 7), (38, 7)], INK, W))
    return out


def i_surface():
    return [path("M4,40 Q20,18 34,32 T60,22 L52,52 Q38,62 26,50 T4,54 Z", fill=LEFT, stroke=INK),
            path("M4,40 Q20,18 34,32 T60,22", stroke=TOP, w=SK)]


def i_patch():
    # A boundary (light) filled by a patch (white).
    return [path("M6,50 L18,12 L52,8 L58,48 Z", fill=HOT, stroke=INK, w=HALO),
            path("M6,50 L18,12 L52,8 L58,48 Z", fill=HOT, stroke=LINE, w=SK, extra=' fill-opacity="0.85"'),
            path("M6,50 L18,12 L52,8 L58,48 Z", fill="none", stroke=INK, w=W)]


def i_ruled():
    out = []
    for k in range(6):
        t = k / 5
        out.append(line([(6 + 52 * t, 52 + 2 * math.sin(t * math.pi) - 6 * t), (8 + 48 * t, 14 + 7 * math.sin(t * math.pi) - 6 * t)], DIM, THIN))
    out += [path("M6,52 Q30,46 58,46", stroke=LINE), path("M8,14 Q32,24 56,8", stroke=LINE)]
    return out


def i_offset_surface():
    return [path("M4,54 Q32,30 60,54", stroke=DIM, w=THIN, extra=f' stroke-dasharray="{DASH}"'),
            path("M4,32 Q32,8 60,32 L60,40 Q32,16 4,40 Z", fill=HOT, stroke=INK),
            arrow(32, 44, 32, 30, w=3.6, head=7)]


def i_blend_surface():
    return [poly([(4, 44), (20, 44), (20, 56), (4, 56)], LEFT), poly([(44, 8), (60, 8), (60, 20), (44, 20)], LEFT),
            path("M20,44 C38,44 26,20 44,20 L44,8 C22,8 40,56 20,56 Z", fill=HOT, stroke=INK)]


def i_stitch():
    return [path("M4,38 L30,26 L30,54 L4,60 Z", fill=LEFT, stroke=INK), path("M30,26 L60,32 L60,58 L30,54 Z", fill=TOP, stroke=INK),
            *haloed([(30, 26), (30, 54)], HOT), *[line([(24, 33 + k * 7), (36, 35 + k * 7)], INK, W) for k in range(3)]]


def i_unstitch():
    return [path("M2,38 L24,26 L24,54 L2,60 Z", fill=LEFT, stroke=INK), path("M40,26 L62,32 L62,58 L40,54 Z", fill=TOP, stroke=INK),
            line([(32, 20), (32, 62)], HOT_STROKE, THIN, DASH), arrow(28, 12, 14, 12, w=3.4, head=7), arrow(36, 12, 50, 12, w=3.4, head=7)]


def i_trim():
    # Two crossing curves; the piece past the crossing is cut away (dashed) and crossed out.
    return [line([(6, 58), (58, 6)]), line([(6, 12), (32, 32)]), line([(32, 32), (54, 49)], DIM, THIN, DASH),
            *haloed([(42, 44), (56, 58)], HOT), *haloed([(56, 44), (42, 58)], HOT)]


def i_untrim():
    return [line([(6, 58), (58, 6)]), line([(6, 12), (32, 32)]), line([(32, 32), (54, 49)], HOT_STROKE), dot(54, 49)]


def i_extend():
    # A curve carried on (white) to meet a boundary.
    return [line([(6, 58), (30, 36)]), line([(30, 36), (50, 18)], HOT_STROKE, SK, "6 5"), line([(36, 4), (62, 30)], DIM, THIN), dot(30, 36)]


def i_reverse_normal():
    return [path("M4,46 Q32,20 60,46", stroke=LINE), arrow(32, 32, 32, 3), arrow(32, 38, 32, 61, fill=LEFT)]


def i_plane():
    s = 1.3
    oy = 42
    return [*plane(oy=oy, s=s, hot=True), *haloed([iso(0, 0, 0, s, 32, oy), iso(0, 0, 22, s, 32, oy)], HOT, 3.6)]


def i_plane_angle():
    # A plane (grey) and a new one tilted off it (white) along an edge.
    s, oy = 1.25, 46
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [*plane(oy=oy, s=s), poly([P(-16, 0, 0), P(16, 0, 0), P(16, 10, 20), P(-16, 10, 20)], HOT, extra=' fill-opacity="0.95"'),
            line([P(-18, 0, 0), P(18, 0, 0)], INK, W)]


def i_plane_midplane():
    s, oy = 1.25, 44
    P = lambda z: [iso(-16, -16, z, s, 32, oy), iso(16, -16, z, s, 32, oy), iso(16, 16, z, s, 32, oy), iso(-16, 16, z, s, 32, oy)]
    return [poly(P(20), LEFT), poly(P(10), HOT, extra=' fill-opacity="0.95"'), poly(P(0), LEFT)]


def i_plane_two_edges():
    # Two edges (white) and the plane through them.
    s, oy = 1.25, 44
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [poly([P(-16, -16, 0), P(16, -16, 0), P(16, 16, 0), P(-16, 16, 0)], LEFT, extra=' fill-opacity="0.9"'),
            *haloed([P(-16, -16, 0), P(16, -16, 0)], HOT, 4), *haloed([P(-16, 16, 0), P(16, 16, 0)], HOT, 4)]


def i_plane_tangent():
    # A cylinder's side and the plane touching it (white) along a line.
    return [path("M14,58 L14,22 A18,8 0 0 1 50,22 L50,58 A18,8 0 0 1 14,58 Z", fill=RIGHT, stroke=INK, w=W),
            path("M14,22 A18,8 0 0 0 50,22", stroke=INK, w=W),
            poly([(40, 10), (62, 20), (62, 60), (40, 50)], HOT, extra=' fill-opacity="0.9"', stroke=INK, w=W)]


def i_axis_cylinder():
    # A cylinder and the axis through it, dashed beyond.
    return [path("M18,56 L18,22 A14,6 0 0 1 46,22 L46,56 A14,6 0 0 1 18,56 Z", fill=RIGHT, stroke=INK, w=W),
            path("M18,22 A14,6 0 0 0 46,22", stroke=INK, w=W), line([(32, 4), (32, 62)], HOT_STROKE, THIN, DASH)]


def i_axis_edge():
    # A block's edge (white) carried on as an axis (dashed).
    s, oy = 1.1, 46
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [poly([P(-12, -12, 18), P(12, -12, 18), P(12, 12, 18), P(-12, 12, 18)], TOP, stroke=INK, w=W),
            poly([P(12, -12, 18), P(12, 12, 18), P(12, 12, 0), P(12, -12, 0)], RIGHT, stroke=INK, w=W),
            poly([P(-12, -12, 18), P(12, -12, 18), P(12, -12, 0), P(-12, -12, 0)], LEFT, stroke=INK, w=W),
            line([P(12, -12, 34), P(12, -12, -14)], HOT_STROKE, THIN, DASH), *haloed([P(12, -12, 18), P(12, -12, 0)], HOT)]


def i_axis_two_planes():
    # Two planes crossing, and the axis where they meet (white).
    return [poly([(6, 18), (42, 6), (42, 46), (6, 58)], LEFT, extra=' fill-opacity="0.85"', stroke=INK, w=W),
            poly([(22, 6), (58, 18), (58, 58), (22, 46)], RIGHT, extra=' fill-opacity="0.85"', stroke=INK, w=W),
            line([(32, 2), (32, 62)], HOT_STROKE, THIN, DASH)]


def i_point_center():
    # A circle and the point at its centre.
    return [path("M32,10 A22,22 0 1 1 31.9,10 Z", stroke=LINE, w=SK), construction([(10, 32), (54, 32)]),
            construction([(32, 10), (32, 54)]), dot(32, 32, 6)]


def i_point_two_edges():
    # Two edges and the point where they meet.
    return [line([(6, 56), (40, 22)], LINE, SK), line([(58, 56), (40, 22)], LINE, SK),
            line([(40, 22), (48, 6)], DIM, THIN, DASH), dot(40, 22, 6)]


def i_origin():
    o = (32, 36)
    return [line([o, (58, 51)]), line([o, (6, 51)]), line([o, (32, 6)]), dot(*o, 5.2)]


def i_point():
    return [construction([(8, 32), (56, 32)]), construction([(32, 8), (32, 56)]), dot(32, 32, 8)]


def i_sketch():
    # A pencil drawing a square on a plane.
    return [poly([(4, 42), (32, 58), (60, 42), (32, 26)], FRAME, stroke=DIM, w=THIN), path("M16,42 L32,33 L48,42 L32,51 Z", stroke=LINE),
            path("M48,4 L60,16 L38,38 L26,41 L29,29 Z", fill=HOT, stroke=INK), line([(43, 9), (55, 21)], INK, W)]


def i_line():
    return [line([(10, 54), (54, 10)]), dot(10, 54), dot(54, 10)]


def _axes3d():
    # A faint corner of space: the plane's two axes and the one out of it, dashed.
    o = (14, 50)
    return [line([o, (58, 50)], DIM, THIN, DASH), line([o, (4, 60)], DIM, THIN, DASH), line([o, (14, 6)], DIM, THIN, DASH)]


def i_line3d():
    # A line climbing out of the plane, bent once in space.
    return [*_axes3d(), line([(22, 56), (36, 34), (54, 12)]), line([(36, 34), (36, 52)], DIM, THIN, DASH),
            dot(22, 56), dot(36, 34), dot(54, 12)]


def i_spline3d():
    # A curve rising through space, its points off the plane.
    return [*_axes3d(), path("M20,56 C30,30 44,58 54,10"), line([(37, 40), (37, 54)], DIM, THIN, DASH), dot(20, 56), dot(37, 40), dot(54, 10)]


def i_sketch3d():
    # A pencil drawing a line that leaves the plane.
    return [poly([(4, 46), (30, 60), (56, 46), (30, 32)], FRAME, stroke=DIM, w=THIN), line([(16, 47), (30, 40), (30, 16)]),
            dot(16, 47), dot(30, 40), dot(30, 16),
            path("M50,4 L60,14 L44,30 L35,32 L37,23 Z", fill=HOT, stroke=INK)]


def i_ws_robot():
    # A robot arm: a base, two links and a gripper, the joints as white pins.
    return [poly([(10, 58), (34, 58), (30, 48), (14, 48)], LEFT),
            *haloed([(22, 46), (22, 28)], TOP),
            *haloed([(22, 28), (46, 16)], TOP),
            line([(46, 16), (54, 26)], INK, SK), line([(46, 16), (58, 14)], INK, SK),
            line([(46, 16), (54, 26)], TOP, W), line([(46, 16), (58, 14)], TOP, W),
            circle(22, 46, 4.2, stroke=INK, fill=HOT, w=W), circle(22, 28, 4.2, stroke=INK, fill=HOT, w=W),
            circle(46, 16, 3.6, stroke=INK, fill=HOT, w=W)]


def i_rect():
    return [path("M8,14 H56 V50 H8 Z"), dot(8, 14), dot(56, 50)]


def i_rect_center():
    return [path("M8,14 H56 V50 H8 Z"), construction([(32, 32), (56, 50)]), dot(32, 32), dot(56, 50)]


def i_rect3():
    return [path("M6,38 L32,8 L58,30 L32,60 Z"), dot(6, 38), dot(32, 8), dot(58, 30)]


def i_circle():
    return [circle(32, 32, 25), construction([(32, 32), (57, 32)]), dot(32, 32), dot(57, 32)]


def i_circle3():
    a = [200, 300, 70]
    return [circle(32, 32, 25), *[dot(32 + 25 * math.cos(math.radians(t)), 32 + 25 * math.sin(math.radians(t))) for t in a]]


def i_ellipse():
    return [ellipse(32, 32, 27, 16, stroke=LINE), construction([(32, 32), (59, 32)]), dot(32, 32), dot(59, 32), dot(32, 16)]


def i_arc3():
    return [path("M6,50 A27,27 0 0 1 58,50"), dot(6, 50), dot(32, 21), dot(58, 50)]


def i_arc_center():
    return [path("M58,36 A26,26 0 0 0 14,17"), construction([(32, 36), (58, 36)]), dot(32, 36), dot(58, 36), dot(14, 17)]


def i_arc_tangent():
    # A line, and an arc (emphasis) leaving its end along it.
    return [line([(4, 54), (26, 54)]), path("M26,54 A24,24 0 0 0 50,30 L50,24", stroke=HOT_STROKE), dot(26, 54), dot(50, 24)]


def _hexagon(r=26, cy=32):
    return [(32 + r * math.cos(math.radians(-90 + k * 60)), cy + r * math.sin(math.radians(-90 + k * 60))) for k in range(6)]


def i_polygon():
    p = _hexagon()
    return [poly(p, "none", LINE, SK), construction([(32, 32), p[0]]), dot(32, 32), dot(*p[0])]


def i_polygon_edge():
    p = _hexagon()
    return [poly(p, "none", LINE, SK), line([p[2], p[3]], HOT_STROKE, SK), dot(*p[2]), dot(*p[3])]


def i_slot_overall():
    return [path("M18,20 H46 A12,12 0 0 1 46,44 H18 A12,12 0 0 1 18,20 Z"), construction([(18, 32), (46, 32)]), dot(6, 32), dot(58, 32)]


def i_spline():
    return [path("M6,50 C18,4 36,62 58,14"), dot(6, 50), dot(22, 26), dot(42, 40), dot(58, 14)]


def i_conic():
    return [line([(6, 56), (32, 8), (58, 56)], DIM, THIN, DASH), path("M6,56 Q32,4 58,56"), dot(6, 56), dot(58, 56), dot(32, 8, 3.4, DIM)]


def i_sketch_fillet():
    return [path("M10,58 L10,32 Q10,10 32,10 L58,10", stroke=LINE), path("M10,32 Q10,10 32,10", stroke=HOT_STROKE, w=SK)]


def i_sketch_chamfer():
    return [path("M10,58 L10,30 L30,10 L58,10"), line([(10, 30), (30, 10)], HOT_STROKE, SK)]


def i_sketch_mirror():
    return [path("M26,8 L6,32 L26,56"), path("M38,8 L58,32 L38,56", stroke=HOT_STROKE), construction([(32, 4), (32, 60)])]


# Constraints: the constrained geometry light, the constraint's mark white.
def i_c_coincident():
    return [line([(6, 52), (32, 30)]), line([(32, 30), (58, 52)]), dot(32, 30, 7)]


def i_c_collinear():
    return [line([(6, 54), (26, 38)]), line([(38, 28), (58, 12)]), line([(26, 38), (38, 28)], DIM, THIN, "3 3")]


def i_c_concentric():
    return [circle(32, 32, 26), circle(32, 32, 14), dot(32, 32, 5)]


def i_c_equal():
    return [line([(10, 23), (54, 23)], LINE, SK), line([(10, 41), (54, 41)], LINE, SK)]


def i_c_fix():
    return [path("M19,30 V20 A13,13 0 0 1 45,20 V30", w=SK), poly([(12, 28), (52, 28), (52, 58), (12, 58)], HOT),
            circle(32, 41, 3.6, INK, 0, fill=INK), line([(32, 42), (32, 50)], INK, SK)]


def i_c_hv():
    return [line([(8, 56), (56, 56)]), line([(8, 56), (8, 8)]), text(36, 42, "H", 24, HOT_STROKE, 800)]


def i_c_midpoint():
    return [line([(6, 54), (58, 10)]), poly([(32, 22), (42, 32), (32, 42), (22, 32)], HOT)]


def i_c_parallel():
    return [line([(8, 56), (36, 8)], LINE, SK), line([(28, 56), (56, 8)], LINE, SK)]


def i_c_perpendicular():
    return [line([(6, 56), (58, 56)], LINE, SK), line([(32, 56), (32, 8)], LINE, SK), path("M32,44 H44 V56", stroke=HOT_STROKE, w=W)]


def i_c_symmetry():
    return [construction([(32, 4), (32, 60)]), dot(12, 32, 5.6), dot(52, 32, 5.6), path("M18,22 L26,32 L18,42 M46,22 L38,32 L46,42", stroke=LINE)]


def i_c_tangent():
    return [circle(28, 38, 20), line([(4, 18), (60, 18)]), dot(28, 18, 5.6)]


# Sheet metal.
def i_flange():
    s, oy = 1.4, 46
    P = lambda x, y, z: iso(x, y, z, s, 25, oy)
    return [poly([P(-16, -12, 0), P(10, -12, 0), P(10, 12, 0), P(-16, 12, 0)], TOP),
            poly([P(10, -12, 0), P(10, 12, 0), P(10, 12, 22), P(10, -12, 22)], HOT)]


def i_path_flange():
    # A sheet, then a flange up from its front edge that turns out again: a chain of flanges.
    s, oy = 1.3, 46
    P = lambda x, y, z: iso(x, y, z, s, 34, oy)
    return [poly([P(-16, -12, 0), P(6, -12, 0), P(6, 12, 0), P(-16, 12, 0)], TOP),
            poly([P(6, -12, 0), P(6, 12, 0), P(6, 12, 16), P(6, -12, 16)], HOT),
            poly([P(6, -12, 16), P(6, 12, 16), P(20, 12, 16), P(20, -12, 16)], HOT)]


def i_bend_table():
    # A table of rows with a bend drawn in its corner.
    return [poly([(10, 14), (54, 14), (54, 54), (10, 54)], TOP), line([(10, 26), (54, 26)], INK, W), line([(10, 36), (54, 36)], INK, W),
            line([(10, 46), (54, 46)], INK, W), line([(26, 14), (26, 54)], INK, W), path("M14,22 H19 A3,3 0 0 0 22,19 V17", stroke=INK, w=W)]


def i_jog():
    # A sheet that steps up: low panel, a wall, a high panel.
    s, oy = 1.2, 46
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [poly([P(-18, -12, 0), P(-2, -12, 0), P(-2, 12, 0), P(-18, 12, 0)], TOP),
            poly([P(-2, -12, 0), P(-2, 12, 0), P(4, 12, 12), P(4, -12, 12)], HOT),
            poly([P(4, -12, 12), P(4, 12, 12), P(20, 12, 12), P(20, -12, 12)], TOP)]


def i_bead():
    # A flat panel with a raised rib along it.
    s, oy = 1.25, 44
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [poly([P(-18, -14, 0), P(18, -14, 0), P(18, 14, 0), P(-18, 14, 0)], TOP),
            poly([P(-12, -4, 0), P(12, -4, 0), P(10, -2, 5), P(-10, -2, 5)], RIGHT),
            poly([P(-10, -2, 5), P(10, -2, 5), P(10, 2, 5), P(-10, 2, 5)], HOT)]


def i_perforate():
    # A plate with a staggered field of holes.
    holes = [circle(x + (6 if r % 2 else 0), 20 + r * 11, 3.2, stroke=INK, w=W, fill=HOT) for r in range(4) for x in (16, 28, 40)]
    return [poly([(8, 12), (56, 12), (56, 56), (8, 56)], TOP), *holes]


def i_sheet_tab():
    # A sheet with a tab standing out of its edge, the tab white.
    s, oy = 1.25, 44
    P = lambda x, y, z: iso(x, y, z, s, 28, oy)
    return [poly([P(-16, -14, 0), P(6, -14, 0), P(6, 14, 0), P(-16, 14, 0)], TOP),
            poly([P(6, -6, 0), P(18, -6, 0), P(18, 6, 0), P(6, 6, 0)], HOT)]


def i_hem():
    d = "M4,50 H44 A11,11 0 0 0 44,28 H20"
    return [path(d, stroke=INK, w=HALO), path(d, stroke=HOT, w=SK)]


def i_fold():
    # A sheet bent up along a line (dashed): the folded flap white, leaning back.
    s, oy = 1.2, 44
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [poly([P(-14, -16, 22), P(14, -16, 22), P(14, -4, 0), P(-14, -4, 0)], HOT),
            poly([P(-14, -4, 0), P(14, -4, 0), P(14, 16, 0), P(-14, 16, 0)], TOP), line([P(-17, -4, 0), P(17, -4, 0)], INK, W, "4 3")]


def i_unfold():
    s, oy = 1.2, 50
    P = lambda x, y, z: iso(x, y, z, s, 30, oy)
    return [poly([P(-18, -12, 0), P(18, -12, 0), P(18, 12, 0), P(-18, 12, 0)], HOT), line([P(2, -15, 0), P(2, 15, 0)], INK, W, "4 3"),
            *curved_arrow(44, 22, 13, -160, -10)]


def i_refold():
    s, oy = 1.2, 52
    P = lambda x, y, z: iso(x, y, z, s, 30, oy)
    return [poly([P(-14, -12, 0), P(14, -12, 0), P(14, 14, 0), P(-14, 14, 0)], TOP), line([P(-17, 1, 0), P(17, 1, 0)], INK, W, "4 3"),
            *curved_arrow(32, 24, 15, -20, -165)]


def i_convert_sheet():
    # A solid becomes a sheet: a thin plate (white) over the block it came from.
    s = 1.2
    return [*box(-13, -13, 0, 26, 26, 6, s=s, oy=58 - 13 * s), arrow(32, 37, 32, 25, w=4, head=8),
            *box(-13, -13, 0, 26, 26, 2.5, s=s, oy=26 - 13 * s + 13 * s * 0.2, hot="top")]


def i_sheet_rules():
    return [*page(), *[line([(19, 20 + k * 9), (45, 20 + k * 9)], INK, W) for k in range(4)]]


def i_plastic_rule():
    return [*page(), path("M20,50 Q20,22 32,22 Q44,22 44,50", stroke=INK, w=SK)]


# Assembly.
def i_component():
    s, oy = 1.1, 44
    return [*box(-15, -6, 0, 13, 13, 13, s=s, oy=oy), *box(2, -15, 0, 13, 13, 13, s=s, oy=oy, faces=(HOT, TOP, LEFT)),
            *box(-6, 6, 0, 13, 13, 9, s=s, oy=oy)]


def i_joint():
    s, oy = 1.15, 42
    c = iso(0, 0, 9, s, 32, oy)
    return [*box(-15, -15, 0, 13, 30, 9, s=s, oy=oy), *box(2, -15, 0, 13, 30, 9, s=s, oy=oy), circle(c[0], c[1] - 1, 8, INK, W, fill=HOT),
            circle(c[0], c[1] - 1, 2.6, INK, 0, fill=INK)]


def i_rigid_group():
    s, oy = 1.4, 45
    return [*box(-15, -7, 0, 13, 14, 14, s=s, oy=oy), *box(2, -7, 0, 13, 14, 14, s=s, oy=oy),
            *haloed([iso(-8, 0, 14, s, 32, oy), iso(8, 0, 14, s, 32, oy)], HOT, 4.4)]


def i_motion_link():
    return [circle(16, 44, 13, INK, W, fill=LEFT), circle(48, 20, 13, INK, W, fill=LEFT), *haloed([(16, 44), (48, 20)], HOT, 5),
            dot(16, 44, 5), dot(48, 20, 5)]


def i_drive():
    out = []
    cx, cy = 30, 34
    for k in range(10):
        a = math.radians(k * 36)
        out.append(line([(cx + 14 * math.cos(a), cy + 14 * math.sin(a)), (cx + 20 * math.cos(a), cy + 20 * math.sin(a))], INK, HALO))
        out.append(line([(cx + 14 * math.cos(a), cy + 14 * math.sin(a)), (cx + 19 * math.cos(a), cy + 19 * math.sin(a))], LEFT, SK))
    out += [circle(cx, cy, 15, INK, W, fill=LEFT), circle(cx, cy, 5.5, INK, W, fill=BG)]
    return [*out, *curved_arrow(cx, cy, 26, -80, 10)]


def i_explode():
    s = 1.15
    return [*box(-10, -10, 0, 20, 20, 9, s=s, oy=58 - 10 * s), *box(-10, -10, 0, 20, 20, 7, s=s, oy=30 - 10 * s, hot="top"),
            arrow(56, 40, 56, 6, w=4, head=9), arrow(8, 40, 8, 6, w=4, head=9)]


def i_interference():
    # Two blocks pushed into each other; where they overlap, white.
    s, oy = 1.15, 44
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [*box(-17, -6, 0, 18, 15, 16, s=s, oy=oy), *box(-5, -15, 0, 18, 15, 11, s=s, oy=oy),
            poly([P(-5, -6, 11), P(1, -6, 11), P(1, 0, 11), P(-5, 0, 11)], HOT, w=W),
            poly([P(1, -6, 11), P(1, 0, 11), P(1, 0, 0), P(1, -6, 0)], HOT, w=W)]


def i_as_built():
    return [*i_joint(), dot(54, 10, 6)]


# Inspect, render, analysis.
def i_measure():
    return [poly([(4, 44), (44, 4), (60, 20), (20, 60)], TOP),
            *[line([(10 + k * 7, 38 - k * 7), (16 + k * 7, 44 - k * 7) if k % 2 else (19 + k * 7, 47 - k * 7)], INK, W) for k in range(6)]]


def i_section():
    # A block cut through: the half that stays, its cut face white; the half taken away, dashed.
    s = S
    oy = centre_oy(24, 20, s)
    return [*ghost_box(0, -12, 0, 12, 24, 20, s=s, oy=oy), *box(-12, -12, 0, 12, 24, 20, s=s, oy=oy, hot="right")]


def i_zebra():
    out = [circle(32, 32, 26, INK, W, fill=LEFT)]
    for k in range(-2, 3):
        y = 32 + k * 10
        half = math.sqrt(max(0.0, 26 * 26 - (y - 32) ** 2))
        out.append(line([(32 - half + 2, y), (32 + half - 2, y)], HOT if k % 2 == 0 else INK, SK, cap="butt"))
    out.append(circle(32, 32, 26, INK, W))
    return out


def i_draft_analysis():
    return [poly([(6, 58), (14, 6), (50, 6), (58, 58)], LEFT), poly([(6, 58), (14, 6), (26, 6), (22, 58)], HOT),
            poly([(42, 58), (46, 6), (50, 6), (58, 58)], RIGHT)]


def i_curvature_map():
    # A curved surface banded light to dark by how tightly it bends.
    bands = [HOT, TOP, LEFT, RIGHT, DEEP]
    f = lambda x: 56 - 44 * math.sin(math.pi * (x - 4) / 56 / 2 + 0.2) ** 2
    out = []
    for k, fill in enumerate(bands):
        x0, x1 = 4 + k * 11.2, 4 + (k + 1) * 11.2
        out.append(path(f"M{x0:.1f},{f(x0):.1f} L{x1:.1f},{f(x1):.1f} L{x1:.1f},60 L{x0:.1f},60 Z", fill=fill, stroke="none", w=0))
    curve = " ".join(f"{4 + i * 2:.1f},{f(4 + i * 2):.1f}" for i in range(29))
    out.append(f'<polyline points="{curve} 60,60 4,60" fill="none" stroke="{INK}" stroke-width="{W}" stroke-linejoin="round"/>')
    return out


def i_environment_map():
    return [circle(32, 32, 26, INK, W, fill=RIGHT), path("M6,32 A26,26 0 0 1 58,32 Z", fill=TOP, stroke=INK, w=W),
            circle(44, 19, 6, INK, W, fill=HOT)]


def i_appearance():
    return [*sphere(26, 38, 21), path("M40,4 L60,24 L48,30 L34,16 Z", fill=HOT, stroke=INK)]


def i_render_image():
    return [poly([(4, 12), (60, 12), (60, 54), (4, 54)], FRAME, stroke=LINE, w=W), *sphere(26, 34, 13, hot=True),
            path("M38,48 L48,32 L58,48 Z", fill=LEFT, stroke=INK)]


def i_compute():
    s = S
    oy = centre_oy(26, 14, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [*box(-13, -13, 0, 26, 26, 14, s=s, oy=oy), *[line([P(-13 + k * 6.5, -13, 14), P(-13 + k * 6.5, 13, 14)], INK, W) for k in range(1, 4)],
            *[line([P(-13, -13 + k * 6.5, 14), P(13, -13 + k * 6.5, 14)], INK, W) for k in range(1, 4)],
            *[line([P(13, -13 + k * 6.5, 0), P(13, -13 + k * 6.5, 14)], INK, W) for k in range(1, 4)],
            *[line([P(-13 + k * 6.5, 13, 0), P(-13 + k * 6.5, 13, 14)], INK, W) for k in range(1, 4)]]


def i_finish():
    return [circle(32, 32, 26, INK, W, fill=HOT), path("M18,33 L28,43 L46,22", stroke=INK, w=SK)]


def i_update():
    return [*curved_arrow(32, 32, 22, -150, 130)]


# App and navigation.
def i_home():
    return [path("M6,32 L32,8 L58,32", stroke=LINE, w=SK), path("M14,27 V56 H50 V27", stroke=LINE, w=SK), path("M27,56 V40 H37 V56", stroke=LINE, w=W)]


def i_fit():
    s = 1.1
    return [path("M6,20 V6 H20 M44,6 H58 V20 M58,44 V58 H44 M20,58 H6 V44", stroke=LINE, w=SK), *cbox(18, 14, s=s)]


def i_lookat():
    return [path("M4,32 Q32,4 60,32 Q32,60 4,32 Z", stroke=LINE, w=SK), circle(32, 32, 11, INK, W, fill=HOT), circle(32, 32, 4.5, INK, 0, fill=INK)]


def i_orbit():
    return [ellipse(32, 34, 26, 12, stroke=LINE, w=THIN), *sphere(32, 32, 12), *arc_arrow(32, 34, 26, 12, 165, 15, head=10)]


def i_pan():
    return [arrow(32, 32, 32, 3), arrow(32, 32, 32, 61), arrow(32, 32, 3, 32), arrow(32, 32, 61, 32)]


def i_zoom():
    return [circle(26, 26, 19, LINE, SK), line([(40, 40), (57, 57)], LINE, SK), line([(18, 26), (34, 26)], LINE, SK), line([(26, 18), (26, 34)], LINE, SK)]


def i_spin():
    return [*curved_arrow(32, 32, 22, -30, 255)]


def i_select():
    return [path("M16,4 L16,54 L28,42 L36,60 L44,56 L36,39 L52,39 Z", fill=HOT, stroke=INK)]


def i_sel_auto():
    # Smart select cursor with short radiating rays.
    return [
        line([(10, 10), (16, 16)], LINE, W),
        line([(26, 6), (26, 14)], LINE, W),
        line([(6, 26), (14, 26)], LINE, W),
        path("M20,14 L20,54 L30,44 L37,58 L44,55 L37,41 L51,41 Z", fill=HOT, stroke=INK),
    ]


def i_sel_body():
    # Whole-body selection: solid cube lit across all visible faces.
    return cbox(24, 20, faces=(HOT, TOP, LEFT))


def i_sel_face():
    # Face selection: solid cube with its top face highlighted.
    return cbox(24, 20, hot="top")


def i_sel_edge():
    # Edge selection: solid cube with its front top edge highlighted.
    s = S
    oy = centre_oy(24, 20, s)
    P = lambda x, y, z: iso(x, y, z, s, 32, oy)
    return [*cbox(24, 20, s=s), *haloed([P(-12, 12, 20), P(12, 12, 20)], HOT)]


def i_sel_add():
    # Add-to-selection frame with a plus badge.
    return [
        path("M8,10 H44 V46 H8 Z", fill=FRAME, stroke=LINE, w=SK),
        *plus_badge(46, 46, 11),
    ]


def i_edit():
    return [path("M46,6 L58,18 L24,52 L6,58 L12,40 Z", fill=HOT, stroke=INK), line([(39, 13), (51, 25)], INK, W)]


def i_new():
    return [*page(10, 4, 46, 58), *plus_badge(46, 46, 12)]


def i_import():
    return [poly([(6, 34), (6, 58), (58, 58), (58, 34)], "none", LINE, SK), arrow(32, 3, 32, 46, w=5.4, head=13)]


def i_export():
    return [poly([(6, 34), (6, 58), (58, 58), (58, 34)], "none", LINE, SK), arrow(32, 46, 32, 3, w=5.4, head=13)]


def i_dxf():
    return [*page(8, 4, 56, 60, 13), text(32, 45, "DXF", 17, INK, 800)]


def i_folder():
    return [path("M4,14 H24 L29,20 H60 V54 H4 Z", fill=LEFT, stroke=INK), path("M4,26 H60 V54 H4 Z", fill=TOP, stroke=INK)]


def i_disclosure_open():
    return [poly([(14, 22), (50, 22), (32, 46)], LINE, w=0)]


def i_disclosure_closed():
    return [poly([(22, 14), (46, 32), (22, 50)], LINE, w=0)]


def i_undo():
    return [path("M20,20 H40 A15,15 0 0 1 40,50 H14", stroke=LINE, w=SK), poly([(6, 20), (22, 8), (22, 32)], LINE, w=0)]


def i_redo():
    return [path("M44,20 H24 A15,15 0 0 0 24,50 H50", stroke=LINE, w=SK), poly([(58, 20), (42, 8), (42, 32)], LINE, w=0)]


def i_play():
    return [poly([(16, 8), (54, 32), (16, 56)], HOT)]


def i_stop():
    return [poly([(12, 12), (52, 12), (52, 52), (12, 52)], HOT)]


def i_step_first():
    return [poly([(10, 10), (19, 10), (19, 54), (10, 54)], HOT), poly([(54, 10), (21, 32), (54, 54)], HOT)]


def i_step_prev():
    return [poly([(48, 8), (10, 32), (48, 56)], HOT)]


def i_step_next():
    return [poly([(16, 8), (54, 32), (16, 56)], HOT)]


def i_step_last():
    return [poly([(10, 10), (43, 32), (10, 54)], HOT), poly([(45, 10), (54, 10), (54, 54), (45, 54)], HOT)]


def i_params():
    out = []
    for k, x in enumerate((20, 42, 30)):
        y = 12 + k * 20
        out += [line([(6, y), (58, y)], LINE, SK), circle(x, y, 7, INK, W, fill=HOT)]
    return out


# Workspaces.
def i_ws_design():
    s = 1.1
    return [*box(-13, -13, 0, 26, 26, 18, s=s, ox=28, oy=46), path("M46,2 L60,16 L38,38 L26,41 L29,29 Z", fill=HOT, stroke=INK)]


def i_ws_render():
    return [*sphere(28, 36, 22, hot=True), path("M50,2 l4,8 8,4 -8,4 -4,8 -4,-8 -8,-4 8,-4 Z", fill=HOT, stroke=INK, w=W)]


def i_ws_animate():
    return [poly([(4, 12), (60, 12), (60, 52), (4, 52)], FRAME, stroke=LINE, w=W), poly([(24, 20), (44, 32), (24, 44)], HOT)]


def i_ws_drawing():
    return [poly([(4, 8), (60, 8), (60, 56), (4, 56)], TOP), path("M11,48 H34 V17 H11 Z", stroke=INK, w=W), line([(40, 17), (53, 17)], INK, W),
            line([(40, 26), (53, 26)], INK, W), poly([(38, 38), (56, 38), (56, 50), (38, 50)], "none", INK, W)]


ICONS = {name[2:]: fn for name, fn in globals().items() if name.startswith("i_") and callable(fn)}

# Compact single-glyph / solid-block icons use a slightly tighter optical frame so their filled
# mass matches the perceived size of outlined isometric icons.
COMPACT_OPTICAL_SPAN = {
    "stop": 48.0,
    "play": 50.0,
    "step_prev": 48.0,
    "step_next": 48.0,
    "step_first": 50.0,
    "step_last": 50.0,
    "c_equal": 50.0,
    "disclosure_open": 44.0,
    "disclosure_closed": 44.0,
}


def _arc_points(x0, y0, rx, ry, rot_deg, large, sweep, x1, y1, steps=24):
    """Exact W3C SVG F.6.5 elliptical arc point sampling for bounding-box calculation."""
    if (x0 == x1 and y0 == y1) or rx == 0 or ry == 0:
        return [(x0, y0), (x1, y1)]
    rx, ry = abs(rx), abs(ry)
    phi = math.radians(rot_deg)
    cp, sp = math.cos(phi), math.sin(phi)
    dx2, dy2 = (x0 - x1) / 2.0, (y0 - y1) / 2.0
    x1p = cp * dx2 + sp * dy2
    y1p = -sp * dx2 + cp * dy2
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx *= s
        ry *= s
    num = max(0.0, rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p)
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(num / den) if den > 1e-12 else 0.0
    if int(large) == int(sweep):
        coef = -coef
    cxp = coef * (rx * y1p / ry)
    cyp = coef * (-ry * x1p / rx)
    cx = cp * cxp - sp * cyp + (x0 + x1) / 2.0
    cy = sp * cxp + cp * cyp + (y0 + y1) / 2.0

    def vec_angle(ux, uy, vx, vy):
        dot_v = ux * vx + uy * vy
        n = math.hypot(ux, uy) * math.hypot(vx, vy)
        ang = math.acos(max(-1.0, min(1.0, dot_v / n))) if n > 1e-12 else 0.0
        return -ang if (ux * vy - uy * vx) < 0 else ang

    t1 = vec_angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    dt = vec_angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if not int(sweep) and dt > 0:
        dt -= 2 * math.pi
    elif int(sweep) and dt < 0:
        dt += 2 * math.pi
    out = []
    for i in range(steps + 1):
        t = t1 + dt * i / steps
        ct, st = math.cos(t), math.sin(t)
        out.append((cx + cp * rx * ct - sp * ry * st, cy + sp * rx * ct + cp * ry * st))
    return out


def _half_stroke(elem):
    if 'stroke="none"' in elem:
        return 0.0
    m = re.search(r'stroke-width="([^"]+)"', elem)
    return float(m.group(1)) / 2.0 if m else 0.0


def _sample_elements(elements):
    """Return list of (x, y, pad) visual sample points covering every SVG element and its stroke."""
    samples = []
    for el in elements:
        pad = _half_stroke(el)
        if el.startswith("<circle "):
            cx = float(re.search(r'cx="([^"]+)"', el).group(1))
            cy = float(re.search(r'cy="([^"]+)"', el).group(1))
            r = float(re.search(r'r="([^"]+)"', el).group(1))
            samples += [(cx - r, cy, pad), (cx + r, cy, pad), (cx, cy - r, pad), (cx, cy + r, pad)]
        elif el.startswith("<ellipse "):
            cx = float(re.search(r'cx="([^"]+)"', el).group(1))
            cy = float(re.search(r'cy="([^"]+)"', el).group(1))
            rx = float(re.search(r'rx="([^"]+)"', el).group(1))
            ry = float(re.search(r'ry="([^"]+)"', el).group(1))
            samples += [(cx - rx, cy, pad), (cx + rx, cy, pad), (cx, cy - ry, pad), (cx, cy + ry, pad)]
        elif el.startswith("<polygon ") or el.startswith("<polyline "):
            pm = re.search(r'points="([^"]+)"', el)
            if pm:
                for pair in pm.group(1).strip().split():
                    x, y = map(float, pair.split(","))
                    samples.append((x, y, pad))
        elif el.startswith("<path "):
            dm = re.search(r'd="([^"]+)"', el)
            if dm:
                tokens = re.findall(r'[A-Za-z]|-?\d+(?:\.\d+)?', dm.group(1))
                i, cmd, x, y, sx, sy = 0, None, 0.0, 0.0, 0.0, 0.0
                qcx, qcy, prev_cmd = 0.0, 0.0, None
                while i < len(tokens):
                    tok = tokens[i]
                    if tok.isalpha():
                        cmd = tok
                        i += 1
                        if cmd in ("Z", "z"):
                            x, y = sx, sy
                            prev_cmd = cmd
                        continue
                    if cmd == "M":
                        x, y = float(tokens[i]), float(tokens[i + 1])
                        sx, sy = x, y
                        samples.append((x, y, pad))
                        cmd = "L"
                        prev_cmd = "M"
                        i += 2
                    elif cmd == "L":
                        x, y = float(tokens[i]), float(tokens[i + 1])
                        samples.append((x, y, pad))
                        prev_cmd = "L"
                        i += 2
                    elif cmd == "l":
                        x += float(tokens[i])
                        y += float(tokens[i + 1])
                        samples.append((x, y, pad))
                        prev_cmd = "l"
                        i += 2
                    elif cmd == "H":
                        x = float(tokens[i])
                        samples.append((x, y, pad))
                        prev_cmd = "H"
                        i += 1
                    elif cmd == "V":
                        y = float(tokens[i])
                        samples.append((x, y, pad))
                        prev_cmd = "V"
                        i += 1
                    elif cmd == "Q":
                        x1, y1, nx, ny = map(float, tokens[i:i + 4])
                        for k in range(1, 17):
                            t = k / 16.0
                            mt = 1.0 - t
                            samples.append((mt * mt * x + 2 * mt * t * x1 + t * t * nx,
                                            mt * mt * y + 2 * mt * t * y1 + t * t * ny, pad))
                        qcx, qcy = x1, y1
                        x, y = nx, ny
                        prev_cmd = "Q"
                        i += 4
                    elif cmd == "T":
                        nx, ny = float(tokens[i]), float(tokens[i + 1])
                        if prev_cmd in ("Q", "T"):
                            x1, y1 = 2 * x - qcx, 2 * y - qcy
                        else:
                            x1, y1 = x, y
                        for k in range(1, 17):
                            t = k / 16.0
                            mt = 1.0 - t
                            samples.append((mt * mt * x + 2 * mt * t * x1 + t * t * nx,
                                            mt * mt * y + 2 * mt * t * y1 + t * t * ny, pad))
                        qcx, qcy = x1, y1
                        x, y = nx, ny
                        prev_cmd = "T"
                        i += 2
                    elif cmd == "C":
                        x1, y1, x2, y2, nx, ny = map(float, tokens[i:i + 6])
                        for k in range(1, 17):
                            t = k / 16.0
                            mt = 1.0 - t
                            samples.append((mt**3 * x + 3 * mt**2 * t * x1 + 3 * mt * t**2 * x2 + t**3 * nx,
                                            mt**3 * y + 3 * mt**2 * t * y1 + 3 * mt * t**2 * y2 + t**3 * ny, pad))
                        x, y = nx, ny
                        prev_cmd = "C"
                        i += 6
                    elif cmd == "A":
                        rx, ry, rot, large, sweep, nx, ny = map(float, tokens[i:i + 7])
                        for px, py in _arc_points(x, y, rx, ry, rot, large, sweep, nx, ny):
                            samples.append((px, py, pad))
                        x, y = nx, ny
                        prev_cmd = "A"
                        i += 7
                    else:
                        i += 1
        elif el.startswith("<text "):
            tx = float(re.search(r'x="([^"]+)"', el).group(1))
            ty = float(re.search(r'y="([^"]+)"', el).group(1))
            fs = float(re.search(r'font-size="([^"]+)"', el).group(1))
            body = re.search(r'>([^<]*)</text>', el).group(1)
            hw = max(0.32, 0.31 * len(body)) * fs
            samples += [(tx - hw, ty - 0.76 * fs, 0.0), (tx + hw, ty + 0.06 * fs, 0.0)]
    return samples


def _transform_path_d(d, k, dx, dy):
    tokens = re.findall(r'[A-Za-z]|-?\d+(?:\.\d+)?', d)
    out = []
    i, cmd = 0, None
    fx = lambda v: f"{v * k + dx:.2f}"
    fy = lambda v: f"{v * k + dy:.2f}"
    fs = lambda v: f"{v * k:.2f}"
    while i < len(tokens):
        tok = tokens[i]
        if tok.isalpha():
            cmd = tok
            out.append(cmd)
            i += 1
            continue
        if cmd in ("M", "L", "T"):
            out.append(f"{fx(float(tokens[i]))},{fy(float(tokens[i + 1]))}")
            if cmd == "M":
                cmd = "L"
            i += 2
        elif cmd == "l":
            out.append(f"{fs(float(tokens[i]))},{fs(float(tokens[i + 1]))}")
            i += 2
        elif cmd == "H":
            out.append(fx(float(tokens[i])))
            i += 1
        elif cmd == "V":
            out.append(fy(float(tokens[i])))
            i += 1
        elif cmd == "Q":
            x1, y1, x, y = map(float, tokens[i:i + 4])
            out.append(f"{fx(x1)},{fy(y1)} {fx(x)},{fy(y)}")
            i += 4
        elif cmd == "C":
            x1, y1, x2, y2, x, y = map(float, tokens[i:i + 6])
            out.append(f"{fx(x1)},{fy(y1)} {fx(x2)},{fy(y2)} {fx(x)},{fy(y)}")
            i += 6
        elif cmd == "A":
            rx, ry, rot, large, sweep, x, y = map(float, tokens[i:i + 7])
            out.append(f"{fs(rx)},{fs(ry)} {int(rot)} {int(large)} {int(sweep)} {fx(x)},{fy(y)}")
            i += 7
        else:
            out.append(tok)
            i += 1
    return " ".join(out)


def _transform_element(el, k, dx, dy):
    """Uniformly scale and shift geometry by (k, dx, dy) without changing stroke-width."""
    fx = lambda v: f"{v * k + dx:.2f}"
    fy = lambda v: f"{v * k + dy:.2f}"
    fs = lambda v: f"{v * k:.2f}"
    if el.startswith("<circle "):
        el = re.sub(r'cx="([^"]+)"', lambda m: f'cx="{fx(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'cy="([^"]+)"', lambda m: f'cy="{fy(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'\br="([^"]+)"', lambda m: f'r="{fs(float(m.group(1)))}"', el, count=1)
        return el
    if el.startswith("<ellipse "):
        el = re.sub(r'cx="([^"]+)"', lambda m: f'cx="{fx(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'cy="([^"]+)"', lambda m: f'cy="{fy(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'rx="([^"]+)"', lambda m: f'rx="{fs(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'ry="([^"]+)"', lambda m: f'ry="{fs(float(m.group(1)))}"', el, count=1)
        return el
    if el.startswith("<polygon ") or el.startswith("<polyline "):
        def repl_pts(m):
            pairs = []
            for pair in m.group(1).strip().split():
                x, y = map(float, pair.split(","))
                pairs.append(f"{fx(x)},{fy(y)}")
            return f'points="{" ".join(pairs)}"'
        return re.sub(r'points="([^"]+)"', repl_pts, el, count=1)
    if el.startswith("<path "):
        return re.sub(r'd="([^"]+)"', lambda m: f'd="{_transform_path_d(m.group(1), k, dx, dy)}"', el, count=1)
    if el.startswith("<text "):
        el = re.sub(r'\bx="([^"]+)"', lambda m: f'x="{fx(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'\by="([^"]+)"', lambda m: f'y="{fy(float(m.group(1)))}"', el, count=1)
        el = re.sub(r'font-size="([^"]+)"', lambda m: f'font-size="{fs(float(m.group(1)))}"', el, count=1)
        return el
    return el


def normalize_optical(elements, name):
    """Fit an icon's rendered ink (geometry + half-stroke) cleanly into one optical box centred on (32, 32)
    while keeping every stroke-width untouched at its canonical weight."""
    samples = _sample_elements(elements)
    if not samples:
        return elements
    target = COMPACT_OPTICAL_SPAN.get(name, 56.0)

    def extent(k):
        xs_min = min(x * k - p for x, _, p in samples)
        xs_max = max(x * k + p for x, _, p in samples)
        ys_min = min(y * k - p for _, y, p in samples)
        ys_max = max(y * k + p for _, y, p in samples)
        return xs_min, ys_min, xs_max, ys_max

    lo, hi = 0.25, 2.5
    for _ in range(32):
        mid = (lo + hi) / 2.0
        x0, y0, x1, y1 = extent(mid)
        if max(x1 - x0, y1 - y0) > target:
            hi = mid
        else:
            lo = mid
    k = (lo + hi) / 2.0
    x0, y0, x1, y1 = extent(k)
    dx = 32.0 - (x0 + x1) / 2.0
    dy = 32.0 - (y0 + y1) / 2.0
    return [_transform_element(el, k, dx, dy) for el in elements]


def svg(name, mode="dark"):
    set_palette(mode)
    elements = normalize_optical(ICONS[name](), name)
    body = "\n  ".join(elements)
    title = name.replace("_", " ").capitalize()
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">\n  <title>{title}</title>\n  {body}\n</svg>\n'


def _verify_svg(name, mode, text_svg):
    for sw in re.findall(r'stroke-width="([^"]+)"', text_svg):
        val = float(sw)
        if val not in CANONICAL_WEIGHTS:
            raise ValueError(f"{name} ({mode}): non-canonical stroke-width {sw}")
    els = [ln.strip() for ln in text_svg.splitlines() if ln.strip().startswith("<") and not ln.strip().startswith(("<svg", "</svg", "<title"))]
    samples = _sample_elements(els)
    if samples:
        x0 = min(x - p for x, _, p in samples)
        x1 = max(x + p for x, _, p in samples)
        y0 = min(y - p for _, y, p in samples)
        y1 = max(y + p for _, y, p in samples)
        if x0 < 3.0 or y0 < 3.0 or x1 > 61.0 or y1 > 61.0:
            raise ValueError(f"{name} ({mode}): optical bounds out of [3, 61]: ({x0:.2f}, {y0:.2f}, {x1:.2f}, {y1:.2f})")


def write(catalogue):
    for name in sorted(ICONS):
        folder = os.path.join(catalogue, f"tg_{name}.imageset")
        os.makedirs(folder, exist_ok=True)
        light_svg = svg(name, "light")
        dark_svg = svg(name, "dark")
        _verify_svg(name, "light", light_svg)
        _verify_svg(name, "dark", dark_svg)
        with open(os.path.join(folder, f"{name}_light.svg"), "w") as f:
            f.write(light_svg)
        with open(os.path.join(folder, f"{name}.svg"), "w") as f:
            f.write(dark_svg)
        contents = {
            "images": [
                {"filename": f"{name}_light.svg", "idiom": "universal"},
                {"appearances": [{"appearance": "luminosity", "value": "dark"}], "filename": f"{name}.svg", "idiom": "universal"},
            ],
            "info": {"author": "xcode", "version": 1},
            "properties": {"preserves-vector-representation": True},
        }
        with open(os.path.join(folder, "Contents.json"), "w") as f:
            json.dump(contents, f)


def sheet(out):
    dark_cells = "".join(f'<figure><div>{svg(n, "dark")}</div><div class="s">{svg(n, "dark")}</div><figcaption>{n}</figcaption></figure>' for n in sorted(ICONS))
    light_cells = "".join(f'<figure><div>{svg(n, "light")}</div><div class="s">{svg(n, "light")}</div><figcaption>{n}</figcaption></figure>' for n in sorted(ICONS))
    html = (
        "<!doctype html><meta charset=utf-8><style>"
        "body{margin:0;font:11px -apple-system,sans-serif}"
        "section{display:grid;grid-template-columns:repeat(auto-fill,120px);gap:10px;padding:16px}"
        ".dark{background:#28282d;color:#aaa}.light{background:#f2f2f5;color:#444}"
        "figure{margin:0;text-align:center}figure div{width:64px;height:64px;margin:0 auto}"
        ".s{width:24px!important;height:24px!important;margin-top:4px!important}svg{width:100%;height:100%}"
        "</style>"
        f'<section class="dark">{dark_cells}</section><section class="light">{light_cells}</section>'
    )
    with open(out, "w") as f:
        f.write(html)


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    write(os.path.join(here, "..", "TrigonNative", "App", "Assets.xcassets", "Icons"))
    if "--sheet" in sys.argv:
        sheet(sys.argv[sys.argv.index("--sheet") + 1])
    print(f"{len(ICONS)} icons (dark + light)")
