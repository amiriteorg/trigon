#!/usr/bin/env python3
"""Trigon's interface icons, drawn from a few shared parts so the set stays one family.

    python3 apple/icons/trigon_icons.py            # writes the asset catalogue's tg_* icons
    python3 apple/icons/trigon_icons.py --sheet F  # also a contact sheet (HTML) to review them

Style: graphite and silver, no hue. Solids are isometric in three greys lit from the upper
left with one outline weight; what a command works on is white. Sketch geometry is light
strokes with white points. Arrows and marks are white with a dark edge. 64 x 64 viewBox.
"""
import json
import math
import os
import sys

# Palette (see Theme in apple/TrigonNative/App/Commands.swift: graphite #28282D, silver accent).
TOP, LEFT, RIGHT = "#d9dbe0", "#a7abb3", "#7c8089"  # lit, half, shade
HOT = "#ffffff"  # what the command works on
INK = "#17171b"  # outlines
LINE = "#e6e8ec"  # sketch strokes on the graphite
DIM = "#8a8e96"  # construction, secondary
W = 2.4  # outline weight

COS, SIN = math.cos(math.radians(30)), math.sin(math.radians(30))


def iso(x, y, z, s=1.0, ox=32.0, oy=40.0):
    """A model point (mm-free units) on the icon: x to the lower right, y to the lower left, z up."""
    return (ox + (x - y) * COS * s, oy + (x + y) * SIN * s - z * s)


def pts(ps):
    return " ".join(f"{x:.2f},{y:.2f}" for x, y in ps)


def poly(ps, fill, stroke=INK, w=W, extra=""):
    return f'<polygon points="{pts(ps)}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" stroke-linejoin="round"{extra}/>'


def line(ps, stroke=LINE, w=W, dash=None, cap="round"):
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<polyline points="{pts(ps)}" fill="none" stroke="{stroke}" stroke-width="{w}" stroke-linecap="{cap}" stroke-linejoin="round"{d}/>'


def path(d, fill="none", stroke=LINE, w=W, extra=""):
    return f'<path d="{d}" fill="{fill}" stroke="{stroke}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"{extra}/>'


def dot(x, y, r=3.2, fill=HOT):
    return f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r}" fill="{fill}" stroke="{INK}" stroke-width="1.6"/>'


def circle(x, y, r, stroke=LINE, w=W, fill="none", dash=None):
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r:.2f}" fill="{fill}" stroke="{stroke}" stroke-width="{w}"{d}/>'


def ellipse(x, y, rx, ry, stroke=INK, fill="none", w=W, dash=None):
    d = f' stroke-dasharray="{dash}"' if dash else ""
    return f'<ellipse cx="{x:.2f}" cy="{y:.2f}" rx="{rx:.2f}" ry="{ry:.2f}" fill="{fill}" stroke="{stroke}" stroke-width="{w}"{d}/>'


def text(x, y, s, size=13, fill=LINE, weight=700):
    return (f'<text x="{x}" y="{y}" font-family="Helvetica Neue, Helvetica, Arial, sans-serif" font-size="{size}" '
            f'font-weight="{weight}" fill="{fill}" text-anchor="middle">{s}</text>')


# ---- Solids ---------------------------------------------------------------------------------

def box(x, y, z, dx, dy, dz, s=1.0, ox=32.0, oy=40.0, hot=None, faces=(TOP, LEFT, RIGHT)):
    """An axis box; `hot` whitens one face ("top", "left" = the -x... front-left, "right")."""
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


def cylinder(cx, cy, top, bottom, rx, ry=None, hot=None, side=LEFT, cap=TOP):
    """An upright cylinder drawn flat (screen coordinates): ellipse cap over a shaded side."""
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
             stroke=TOP, w=3.2),
        ellipse(cx, cy, r, r * 0.32, stroke=INK, w=1.4, dash="2.5 2.5"),
    ]


def plane(ox=32, oy=40, s=1.0, hot=False):
    P = lambda a, b: iso(a, b, 0, s, ox, oy)
    return [poly([P(-16, -16), P(16, -16), P(16, 16), P(-16, 16)], HOT if hot else TOP, extra=' fill-opacity="0.92"')]


# ---- Marks ----------------------------------------------------------------------------------

def arrow(x0, y0, x1, y1, w=3.0, head=7.0, fill=HOT):
    """A solid arrow from (x0, y0) to (x1, y1), white with a dark edge."""
    a = math.atan2(y1 - y0, x1 - x0)
    ux, uy, nx, ny = math.cos(a), math.sin(a), -math.sin(a), math.cos(a)
    bx, by = x1 - ux * head, y1 - uy * head
    shaft = [(x0 + nx * w / 2, y0 + ny * w / 2), (bx + nx * w / 2, by + ny * w / 2), (bx + nx * head * 0.62, by + ny * head * 0.62),
             (x1, y1), (bx - nx * head * 0.62, by - ny * head * 0.62), (bx - nx * w / 2, by - ny * w / 2), (x0 - nx * w / 2, y0 - ny * w / 2)]
    return poly(shaft, fill, stroke=INK, w=1.6)


def curved_arrow(cx, cy, r, a0, a1, head=6.5):
    """An arc arrow about (cx, cy) from angle a0 to a1 (degrees, screen, clockwise positive)."""
    p = lambda a: (cx + r * math.cos(math.radians(a)), cy + r * math.sin(math.radians(a)))
    (x0, y0), (x1, y1) = p(a0), p(a1)
    large = 1 if abs(a1 - a0) > 180 else 0
    sweep = 1 if a1 > a0 else 0
    out = [path(f"M{x0:.2f},{y0:.2f} A{r},{r} 0 {large} {sweep} {x1:.2f},{y1:.2f}", stroke=INK, w=5.2),
           path(f"M{x0:.2f},{y0:.2f} A{r},{r} 0 {large} {sweep} {x1:.2f},{y1:.2f}", stroke=HOT, w=2.8)]
    t = math.radians(a1 + (90 if sweep else -90))
    tx, ty = math.cos(t), math.sin(t)
    nx, ny = -ty, tx
    tip = (x1 + tx * head, y1 + ty * head)
    out.append(poly([tip, (x1 + nx * head * 0.6, y1 + ny * head * 0.6), (x1 - nx * head * 0.6, y1 - ny * head * 0.6)], HOT, w=1.4))
    return out


def plus_badge(x=50, y=50, r=8):
    return [circle(x, y, r, stroke=INK, fill=HOT, w=1.6), line([(x - 4.5, y), (x + 4.5, y)], INK, 2.4), line([(x, y - 4.5), (x, y + 4.5)], INK, 2.4)]


# ---- Icons ----------------------------------------------------------------------------------
# Each returns a list of SVG elements. Names are the app's ids without the tg_ prefix.

def i_box():
    return box(-11, -11, 0, 22, 22, 18)


def i_cylinder():
    return cylinder(32, 0, 18, 44, 15)


def i_sphere():
    return sphere(32, 34, 19)


def i_torus():
    return [ellipse(32, 36, 22, 11, fill=LEFT), ellipse(32, 36, 22, 11, stroke=INK),
            ellipse(32, 33.5, 9, 4, fill="#28282d", stroke=INK), path("M12,33 A21,9 0 0 1 52,33", stroke=TOP, w=3)]


def i_body():
    return box(-10, -10, 2, 20, 20, 16)


def i_extrude():
    return [*box(-12, -12, 0, 24, 24, 10, hot="top"), arrow(32, 22, 32, 4)]


def i_presspull():
    return [*box(-12, -12, 0, 24, 24, 12, hot="top"), arrow(32, 8, 32, 22), arrow(44, 22, 44, 6)]


def i_revolve():
    # A profile beside its axis, swept round it: the turned solid ghosted, an arc arrow at its foot.
    return [line([(18, 6), (18, 58)], DIM, 2, "4 3"),
            ellipse(30, 48, 18, 6, stroke=DIM, w=1.8, dash="3 3"),
            path("M18,48 L18,14 L32,14 L32,26 L42,32 L42,48 Z", fill=HOT, stroke=INK),
            *curved_arrow(30, 48, 18, 20, 150)]

def i_sweep():
    return [path("M10,50 C18,20 40,46 54,14", stroke=DIM, w=2.2, extra=' stroke-dasharray="4 3"'),
            path("M10,50 C18,20 40,46 54,14", stroke=INK, w=11), path("M10,50 C18,20 40,46 54,14", stroke=LEFT, w=7.5),
            ellipse(10, 50, 6.5, 3, fill=HOT), ellipse(54, 14, 6.5, 3, fill=TOP)]


def i_loft():
    return [ellipse(32, 52, 15, 6, fill=HOT), path("M17,52 L22,16 M47,52 L42,16", stroke=INK),
            path("M17,52 L22,16 L42,16 L47,52 A15,6 0 0 1 17,52 Z", fill=LEFT, stroke=INK),
            ellipse(32, 52, 15, 6, fill=HOT), poly([(22, 16), (42, 16), (38, 10), (26, 10)], TOP)]


def i_fillet():
    # A block whose front top edge is a quarter round, the round white.
    P = iso
    r = 8
    arc = [(12 - r + r * math.sin(math.radians(a)), 16 - r + r * math.cos(math.radians(a))) for a in range(0, 91, 10)]  # (y, z)
    top = [P(-12, -12, 16), P(12, -12, 16), P(12, 12 - r, 16), P(-12, 12 - r, 16)]
    left = [P(-12, 12, 0), P(12, 12, 0), P(12, 12, 16 - r), P(-12, 12, 16 - r)]
    right = [P(12, -12, 0), P(12, 12, 0)] + [P(12, y, z) for y, z in reversed(arc)] + [P(12, -12, 16)]
    round_ = [P(-12, y, z) for y, z in arc] + [P(12, y, z) for y, z in reversed(arc)]
    return [poly(left, LEFT), poly(right, RIGHT), poly(top, TOP), poly(round_, HOT)]

def i_chamfer():
    # A block whose front top edge is cut flat, the cut white.
    P = iso
    c = 7
    top = [P(-12, -12, 16), P(12, -12, 16), P(12, 12 - c, 16), P(-12, 12 - c, 16)]
    left = [P(-12, 12, 0), P(12, 12, 0), P(12, 12, 16 - c), P(-12, 12, 16 - c)]
    right = [P(12, -12, 0), P(12, 12, 0), P(12, 12, 16 - c), P(12, 12 - c, 16), P(12, -12, 16)]
    cut = [P(-12, 12 - c, 16), P(12, 12 - c, 16), P(12, 12, 16 - c), P(-12, 12, 16 - c)]
    return [poly(left, LEFT), poly(right, RIGHT), poly(top, TOP), poly(cut, HOT)]

def i_shell():
    return [*box(-12, -12, 0, 24, 24, 18), poly([iso(-8, -8, 18), iso(8, -8, 18), iso(8, 8, 18), iso(-8, 8, 18)], "#3a3a40"),
            poly([iso(-8, 8, 18), iso(8, 8, 18), iso(8, 8, 4), iso(-8, 8, 4)], RIGHT, w=1.4)]


def i_hole():
    return [*box(-13, -13, 0, 26, 26, 12, hot="top"), ellipse(*iso(0, 0, 12), 7.5, 4.3, fill="#2c2c31")]


def i_thread():
    out = cylinder(32, 0, 12, 50, 12)
    for k in range(5):
        y = 20 + k * 6.5
        out.append(path(f"M20,{y} Q32,{y + 6} 44,{y - 2}", stroke=INK, w=1.6))
    return out


def i_draft():
    # A block whose front face leans in by the draft angle (white), the pull straight up.
    P = iso
    top = [P(-10, -12, 18), P(12, -12, 18), P(12, 8, 18), P(-10, 8, 18)]
    front = [P(-12, 12, 0), P(12, 12, 0), P(12, 8, 18), P(-10, 8, 18)]
    right = [P(12, -12, 0), P(12, 12, 0), P(12, 8, 18), P(12, -12, 18)]
    return [poly(right, RIGHT), poly(front, HOT), poly(top, TOP), arrow(48, 22, 48, 4, w=2.4, head=5.5)]

def i_mirror():
    return [*box(-20, -4, 0, 10, 10, 12, ox=32), line([(32, 6), (32, 58)], DIM, 2, "4 3"),
            *box(-4, -20, 0, 10, 10, 12, ox=32, faces=(HOT, TOP, LEFT))]


def i_pattern():
    out = []
    for i, j in [(0, 0), (1, 0), (0, 1), (1, 1)]:
        out += box(-14 + i * 16, -14 + j * 16, 0, 10, 10, 8, hot="top" if (i, j) == (0, 0) else None)
    return out


def i_pattern_circ():
    out = [circle(32, 34, 17, DIM, 1.8, dash="3 3")]
    for k in range(6):
        a = math.radians(-90 + k * 60)
        out.append(circle(32 + 17 * math.cos(a), 34 + 17 * math.sin(a), 5.2, INK, 1.8, fill=HOT if k == 0 else LEFT))
    return out


def i_combine():
    return [*box(-14, -6, 0, 18, 14, 14), *box(-2, -16, 0, 14, 18, 10, faces=(HOT, TOP, LEFT))]


def i_split_body():
    return [*box(-12, -12, 0, 24, 11, 16), *box(-12, 3, 0, 24, 11, 16), line([iso(-16, 2, 20), iso(16, 2, 20)], HOT, 2.4, "4 3")]


def i_scale():
    return [*box(-14, -14, 0, 14, 14, 12), line([(26, 30), (54, 10)], DIM, 2, "3 3"), poly([(40, 10), (54, 10), (54, 24)], HOT, w=1.6)]


def i_move():
    return [*box(-8, -8, 0, 16, 16, 14), arrow(32, 18, 32, 4), arrow(45, 36, 58, 44), arrow(19, 36, 6, 44)]


def i_offset_face():
    return [*box(-12, -12, 0, 24, 24, 10), poly([iso(-12, -12, 18), iso(12, -12, 18), iso(12, 12, 18), iso(-12, 12, 18)], HOT, extra=' fill-opacity="0.9"'),
            arrow(32, 30, 32, 20, w=2.4, head=5)]


def i_offset():
    return [path("M12,46 L12,26 L30,14 L52,14", stroke=DIM, w=2.2), path("M20,50 L20,30 L34,21 L52,21", stroke=LINE), arrow(16, 36, 23, 38, w=2, head=4.5)]


def i_thicken():
    return [path("M10,40 Q32,14 54,40", stroke=DIM, w=2.2), path("M10,48 Q32,22 54,48 L54,40 Q32,14 10,40 Z", fill=LEFT, stroke=INK), arrow(32, 32, 32, 20, w=2.2, head=4.5)]


def i_emboss():
    return [*box(-14, -14, 0, 28, 28, 6, hot=None), text(32, 38, "T", 22, INK), text(32, 36, "T", 22, HOT)]


def _open_box():
    # A shelled box, open at the top: its wall tops light, its inside in shadow.
    return [*box(-14, -14, 0, 28, 28, 14), poly([iso(-11, -11, 14), iso(11, -11, 14), iso(11, 11, 14), iso(-11, 11, 14)], "#3a3a40")]


def _wall(y, x0, x1, t=1.6, z0=3, z1=14):
    # A wall across the box at y, from x0 to x1, facing the viewer: its face white, its top light.
    return [poly([iso(x0, y + t, z1), iso(x1, y + t, z1), iso(x1, y + t, z0), iso(x0, y + t, z0)], HOT, w=1.6),
            poly([iso(x0, y - t, z1), iso(x1, y - t, z1), iso(x1, y + t, z1), iso(x0, y + t, z1)], TOP, w=1.6)]


def _sides():
    # The box's outer sides again, over what stands inside it.
    return box(-14, -14, 0, 28, 28, 14)[:2]


def i_rib():
    return [*_open_box(), *_wall(-2, -11, 11), *_sides()]


def i_web():
    return [*_open_box(), *_wall(-8, -11, 11, t=1.2), *_wall(1, -11, 11, t=1.2), *_sides()]


def i_coil():
    # A helix of three turns, round wire: the back half of each turn dim, the front light.
    # Each turn falls 12 from right to left over the back, then left to right under the front.
    out = []
    for k in range(3):
        y = 12 + k * 12
        out.append(path(f"M50,{y} A18,6 0 0 0 14,{y + 6}", stroke=DIM, w=4.5))
    for k in range(3):
        y = 12 + k * 12
        d = f"M14,{y + 6} A18,6 0 0 0 50,{y + 12}"
        out += [path(d, stroke=INK, w=7), path(d, stroke=TOP, w=4.2)]
    return out


def i_cam():
    # An egg-shaped cam on its shaft, a tappet riding its top.
    return [path("M32,58 C14,58 12,40 18,32 C24,22 40,22 46,32 C52,42 50,58 32,58 Z", fill=LEFT, stroke=INK),
            circle(32, 44, 4.5, stroke=INK, fill="#28282d", w=2),
            poly([(28, 6), (36, 6), (36, 24), (28, 24)], HOT, w=2),
            arrow(46, 20, 46, 6, w=2.2, head=4.5)]


def i_contact():
    # Two blocks meeting at a face, the contact white between them.
    return [*box(-16, -6, 0, 14, 12, 14, ox=30, oy=38), *box(2, -6, 0, 14, 12, 14, ox=34, oy=38),
            line([iso(0, -6, 14, ox=32, oy=38), iso(0, 6, 14, ox=32, oy=38), iso(0, 6, 0, ox=32, oy=38)], HOT, 3.2)]


def i_decal():
    # A picture laid on a block's top face: a white frame with a hill and a sun.
    P = iso
    pic = [P(-9, -9, 14), P(9, -9, 14), P(9, 9, 14), P(-9, 9, 14)]
    hill = [P(-9, 9, 14), P(-2, -2, 14), P(3, 3, 14), P(9, -3, 14), P(9, 9, 14)]
    return [*box(-14, -14, 0, 28, 28, 14), poly(pic, HOT, w=1.8), poly(hill, RIGHT, w=1.4), ellipse(*P(4, -5, 14), 3.2, 1.9, fill=LEFT, w=1.2)]


def i_remove():
    # A body taken away: its outline ghosted, a cross over it.
    P = iso
    ghost = [line([P(-11, -11, 0), P(11, -11, 0), P(11, 11, 0), P(-11, 11, 0), P(-11, -11, 0)], DIM, 1.6, "3 3"),
             line([P(-11, -11, 16), P(11, -11, 16), P(11, 11, 16), P(-11, 11, 16), P(-11, -11, 16)], DIM, 1.6, "3 3"),
             line([P(-11, 11, 0), P(-11, 11, 16)], DIM, 1.6, "3 3"), line([P(11, 11, 0), P(11, 11, 16)], DIM, 1.6, "3 3"),
             line([P(11, -11, 0), P(11, -11, 16)], DIM, 1.6, "3 3")]
    return [*ghost, line([(22, 22), (42, 42)], INK, 7), line([(42, 22), (22, 42)], INK, 7),
            line([(22, 22), (42, 42)], HOT, 3.6), line([(42, 22), (22, 42)], HOT, 3.6)]


def i_config():
    # Variants of one part: a small and a large block, the large one lit, a table's rows beside.
    return [*box(-6, -6, 0, 12, 12, 8, ox=18, oy=46), *box(-10, -10, 0, 20, 20, 14, ox=38, oy=44, hot="top"),
            line([(8, 10), (30, 10)], LINE, 2.4), line([(8, 17), (30, 17)], DIM, 2.4), line([(8, 24), (22, 24)], DIM, 2.4)]


def i_text():
    return [text(32, 46, "Aa", 30, LINE)]


def i_boss():
    return [*box(-14, -14, 0, 28, 28, 6), *cylinder(32, 0, 16, 30, 6, hot="top")]


def i_rest():
    return [*box(-14, -14, 0, 28, 28, 6), *box(-6, -6, 6, 12, 12, 4, hot="top")]


def i_lip():
    return [poly([(12, 52), (12, 20), (30, 20), (30, 28), (36, 28), (36, 52)], LEFT), poly([(30, 20), (52, 20), (52, 28), (30, 28)], HOT, w=1.8)]


def i_snap_fit():
    return [poly([(14, 54), (14, 18), (26, 18), (34, 26), (26, 26), (26, 54)], LEFT), poly([(26, 18), (38, 18), (38, 22), (34, 26)], HOT, w=1.8),
            line([(42, 30), (52, 30)], DIM, 2), arrow(48, 30, 40, 30, w=2.2, head=4.5)]


def i_rack_pinion():
    out = []
    for k in range(10):
        a = math.radians(k * 36 + 18)
        out.append(line([(32 + 11 * math.cos(a), 22 + 11 * math.sin(a)), (32 + 15 * math.cos(a), 22 + 15 * math.sin(a))], INK, 5.4))
        out.append(line([(32 + 11 * math.cos(a), 22 + 11 * math.sin(a)), (32 + 14.2 * math.cos(a), 22 + 14.2 * math.sin(a))], LEFT, 2.6))
    out += [circle(32, 22, 11.5, INK, 2, fill=LEFT), circle(32, 22, 4, INK, 1.8, fill="#28282d")]
    out.append(poly([(6, 44), (58, 44), (58, 54), (6, 54)], HOT, w=1.8))
    for k in range(9):
        out.append(poly([(8 + k * 6, 44), (10.5 + k * 6, 39), (12 + k * 6, 39), (14.5 + k * 6, 44)], HOT, w=1.4))
    return out

def i_gear():
    out = []
    for k in range(12):
        a = math.radians(k * 30)
        out.append(line([(32 + 15 * math.cos(a), 33 + 15 * math.sin(a)), (32 + 21 * math.cos(a), 33 + 21 * math.sin(a))], INK, 6))
        out.append(line([(32 + 15 * math.cos(a), 33 + 15 * math.sin(a)), (32 + 20 * math.cos(a), 33 + 20 * math.sin(a))], LEFT, 3.4))
    out += [circle(32, 33, 16, INK, 2, fill=LEFT), circle(32, 33, 6, INK, 2, fill="#28282d")]
    return out


def i_screw():
    out = cylinder(32, 0, 10, 16, 12, hot="top")
    out += cylinder(32, 0, 22, 54, 6)
    for k in range(4):
        y = 28 + k * 6
        out.append(line([(26, y + 2), (38, y - 1)], INK, 1.6))
    out.append(line([(28, 10), (36, 10)], INK, 2.4))
    return out


def i_surface():
    return [path("M8,40 Q22,22 34,34 T58,26 L50,50 Q38,58 26,48 T6,52 Z", fill=LEFT, stroke=INK), path("M8,40 Q22,22 34,34 T58,26", stroke=TOP, w=3)]


def i_patch():
    return [path("M10,46 L20,18 L50,16 L56,44 Z", stroke=LINE), path("M10,46 L20,18 L50,16 L56,44 Z", fill=HOT, stroke="none", w=0, extra=' fill-opacity="0.85"'),
            path("M10,46 L20,18 L50,16 L56,44 Z", stroke=INK, w=2)]


def i_ruled():
    out = [path("M10,48 Q30,40 54,50", stroke=LINE), path("M12,16 Q32,24 52,12", stroke=LINE)]
    for k in range(6):
        t = k / 5
        out.append(line([(10 + 44 * t, 48 + 2 * math.sin(t * math.pi) - 6 * t), (12 + 40 * t, 16 + 6 * math.sin(t * math.pi) - 4 * t)], DIM, 1.6))
    return out


def i_offset_surface():
    return [path("M8,46 Q32,26 56,46", stroke=DIM, w=2.2, extra=' stroke-dasharray="4 3"'), path("M8,34 Q32,14 56,34 L56,40 Q32,20 8,40 Z", fill=HOT, stroke=INK)]


def i_blend_surface():
    return [poly([(6, 44), (22, 44), (22, 52), (6, 52)], LEFT), poly([(42, 14), (58, 14), (58, 22), (42, 22)], LEFT),
            path("M22,44 C36,44 30,22 42,22 L42,14 C26,14 34,52 22,52 Z", fill=HOT, stroke=INK)]


def i_stitch():
    return [path("M8,40 L30,30 L30,52 L8,58 Z", fill=LEFT, stroke=INK), path("M30,30 L56,36 L56,56 L30,52 Z", fill=TOP, stroke=INK),
            line([(30, 30), (30, 52)], HOT, 4), *[line([(26, 34 + k * 6), (34, 36 + k * 6)], INK, 1.6) for k in range(3)]]


def i_unstitch():
    return [path("M6,40 L26,30 L26,52 L6,58 Z", fill=LEFT, stroke=INK), path("M36,30 L58,36 L58,56 L36,52 Z", fill=TOP, stroke=INK),
            line([(31, 26), (31, 58)], HOT, 2, "3 3")]


def i_trim():
    return [line([(10, 50), (54, 14)], LINE), line([(14, 18), (32, 32)], LINE), line([(32, 32), (50, 46)], DIM, 2, "3 3"),
            path("M42,42 l8,8 M50,42 l-8,8", stroke=HOT, w=2.6)]


def i_untrim():
    return [line([(10, 50), (54, 14)], LINE), line([(14, 18), (50, 46)], LINE), dot(50, 46)]


def i_extend():
    return [line([(10, 50), (34, 30)], LINE), line([(34, 30), (54, 14)], HOT, 2.4, "3 3"), line([(46, 8), (58, 22)], DIM, 2)]


def i_reverse_normal():
    return [path("M8,44 Q32,24 56,44", stroke=LINE, w=3), arrow(32, 34, 32, 12), arrow(32, 38, 32, 56, fill=LEFT)]


def i_plane():
    return plane(hot=True) + [line([iso(0, 0, 0), iso(0, 0, 22)], INK, 4.2), line([iso(0, 0, 0), iso(0, 0, 22)], HOT, 2)]


def i_plane_angle():
    return [*plane(oy=44), poly([iso(-16, 0, 0, oy=44), iso(16, 0, 0, oy=44), iso(16, 10, 18, oy=44), iso(-16, 10, 18, oy=44)], HOT, extra=' fill-opacity="0.92"')]


def i_plane_midplane():
    return [poly([iso(-16, -16, 22), iso(16, -16, 22), iso(16, 16, 22), iso(-16, 16, 22)], LEFT),
            poly([iso(-16, -16, 11), iso(16, -16, 11), iso(16, 16, 11), iso(-16, 16, 11)], HOT, extra=' fill-opacity="0.92"'),
            poly([iso(-16, -16, 0), iso(16, -16, 0), iso(16, 16, 0), iso(-16, 16, 0)], LEFT)]


def i_origin():
    o = (32, 38)
    return [line([o, (54, 49)], LINE, 2.6), line([o, (10, 49)], LINE, 2.6), line([o, (32, 12)], LINE, 2.6), dot(*o, 3.6)]


def i_point():
    return [line([(22, 32), (42, 32)], DIM, 1.8), line([(32, 22), (32, 42)], DIM, 1.8), dot(32, 32, 5)]


def i_sketch():
    return [poly([(8, 40), (32, 54), (56, 40), (32, 26)], "#3a3a41", stroke=DIM, w=1.6), path("M18,40 L32,32 L46,40 L32,48 Z", stroke=LINE),
            path("M46,10 L54,18 L36,36 L27,38 L29,29 Z", fill=HOT, stroke=INK, w=1.8)]


def i_line():
    return [line([(12, 50), (52, 14)]), dot(12, 50), dot(52, 14)]


def i_rect():
    return [path("M12,18 H52 V46 H12 Z"), dot(12, 18), dot(52, 46)]


def i_rect_center():
    return [path("M12,18 H52 V46 H12 Z"), line([(12, 18), (32, 32)], DIM, 1.6, "3 3"), dot(32, 32), dot(52, 46)]


def i_rect3():
    return [path("M10,40 L34,12 L54,28 L30,56 Z"), dot(10, 40), dot(34, 12), dot(54, 28)]


def i_circle():
    return [circle(32, 32, 20), line([(32, 32), (52, 32)], DIM, 1.6, "3 3"), dot(32, 32)]


def i_circle3():
    return [circle(32, 32, 20), dot(14, 24), dot(44, 16), dot(40, 50)]


def i_ellipse():
    return [ellipse(32, 32, 24, 13, stroke=LINE), dot(32, 32), dot(56, 32), dot(32, 19)]


def i_arc3():
    return [path("M10,46 A24,24 0 0 1 54,46"), dot(10, 46), dot(32, 22), dot(54, 46)]


def i_arc_center():
    return [path("M52,32 A20,20 0 0 0 18,18"), line([(32, 32), (52, 32)], DIM, 1.6, "3 3"), dot(32, 32), dot(52, 32), dot(18, 18)]


def i_arc_tangent():
    return [line([(8, 48), (30, 48)]), path("M30,48 A14,14 0 0 0 44,34 L44,30"), path("M30,48 A14,14 0 0 0 44,34", stroke=HOT, w=2.6), dot(30, 48)]


def i_polygon():
    p = [(32 + 21 * math.cos(math.radians(-90 + k * 60)), 33 + 21 * math.sin(math.radians(-90 + k * 60))) for k in range(6)]
    return [poly(p, "none", LINE), circle(32, 33, 21, DIM, 1.4, dash="3 3"), dot(32, 33)]


def i_polygon_edge():
    p = [(32 + 21 * math.cos(math.radians(-90 + k * 60)), 33 + 21 * math.sin(math.radians(-90 + k * 60))) for k in range(6)]
    return [poly(p, "none", LINE), line([p[3], p[4]], HOT, 3), dot(*p[3]), dot(*p[4])]


def i_slot_overall():
    return [path("M20,22 H44 A10,10 0 0 1 44,42 H20 A10,10 0 0 1 20,22 Z"), dot(10, 32), dot(54, 32)]


def i_spline():
    return [path("M8,46 C20,10 34,56 56,18"), dot(8, 46), dot(24, 26), dot(40, 40), dot(56, 18)]


def i_conic():
    return [line([(10, 50), (32, 12), (54, 50)], DIM, 1.6, "3 3"), path("M10,50 Q32,4 54,50"), dot(10, 50), dot(54, 50), dot(32, 12, 2.6, DIM)]


def i_sketch_fillet():
    return [path("M12,52 L12,28 Q12,14 26,14 L52,14"), path("M12,28 Q12,14 26,14", stroke=HOT, w=3)]


def i_sketch_chamfer():
    return [path("M12,52 L12,28 L26,14 L52,14"), line([(12, 28), (26, 14)], HOT, 3)]


def i_sketch_mirror():
    return [path("M28,14 L12,30 L28,46"), path("M36,14 L52,30 L36,46", stroke=HOT), line([(32, 8), (32, 56)], DIM, 1.8, "4 3")]


# Constraints: the classic marks, drawn in the sketch stroke.
def i_c_coincident():
    return [line([(10, 46), (32, 32)]), line([(32, 32), (54, 46)]), dot(32, 32, 4.5)]


def i_c_collinear():
    return [line([(8, 44), (26, 32)]), line([(38, 24), (56, 12)]), line([(26, 32), (38, 24)], DIM, 1.6, "3 3")]


def i_c_concentric():
    return [circle(32, 32, 20), circle(32, 32, 10), dot(32, 32, 3)]


def i_c_equal():
    return [line([(16, 26), (48, 26)], LINE, 3.4), line([(16, 38), (48, 38)], LINE, 3.4)]


def i_c_fix():
    return [path("M20,30 V22 A12,12 0 0 1 44,22 V30", w=3), path("M16,30 H48 V52 H16 Z", fill=HOT, stroke=INK)]


def i_c_hv():
    return [line([(12, 50), (52, 50)], LINE, 3), line([(12, 50), (12, 12)], LINE, 3), text(36, 38, "H", 14, DIM)]


def i_c_midpoint():
    return [line([(10, 46), (54, 18)]), poly([(32, 25), (38, 32), (32, 39), (26, 32)], HOT, w=1.6)]


def i_c_parallel():
    return [line([(14, 50), (40, 14)], LINE, 3), line([(26, 50), (52, 14)], LINE, 3)]


def i_c_perpendicular():
    return [line([(12, 52), (52, 52)], LINE, 3), line([(32, 52), (32, 14)], LINE, 3), path("M32,44 H40 V52", stroke=DIM, w=1.8)]


def i_c_symmetry():
    return [line([(32, 8), (32, 56)], DIM, 1.8, "4 3"), dot(16, 32), dot(48, 32), path("M20,26 L26,32 L20,38 M44,26 L38,32 L44,38", stroke=LINE, w=2)]


def i_c_tangent():
    return [circle(28, 36, 16), line([(6, 20), (58, 20)], LINE, 3), dot(28, 20, 3)]


# Sheet metal.
def i_flange():
    return [poly([iso(-16, -12, 0), iso(16, -12, 0), iso(16, 12, 0), iso(-16, 12, 0)], TOP),
            poly([iso(16, -12, 0), iso(16, 12, 0), iso(16, 12, 20), iso(16, -12, 20)], HOT)]


def i_hem():
    return [path("M8,44 H44 A8,8 0 0 0 44,28 H24", stroke=INK, w=7), path("M8,44 H44 A8,8 0 0 0 44,28 H24", stroke=HOT, w=4)]


def i_fold():
    return [poly([iso(-16, -12, 0), iso(4, -12, 0), iso(4, 12, 0), iso(-16, 12, 0)], TOP),
            poly([iso(4, -12, 0), iso(4, 12, 0), iso(16, 12, 14), iso(16, -12, 14)], HOT), line([iso(4, -14, 0), iso(4, 14, 0)], INK, 1.6, "3 3")]


def i_unfold():
    return [poly([iso(-18, -12, 0), iso(18, -12, 0), iso(18, 12, 0), iso(-18, 12, 0)], HOT), line([iso(2, -14, 0), iso(2, 14, 0)], INK, 1.6, "3 3"),
            *curved_arrow(42, 18, 10, -150, -10)]


def i_refold():
    return [*i_fold()[:2], *curved_arrow(22, 18, 10, -30, -170)]


def i_convert_sheet():
    return [*box(-12, -12, 0, 24, 24, 4), arrow(32, 28, 32, 18, w=2.2, head=4.5), poly([iso(-12, -12, 22), iso(12, -12, 22), iso(12, 12, 22), iso(-12, 12, 22)], HOT)]


def i_sheet_rules():
    return [poly([(14, 10), (44, 10), (52, 18), (52, 54), (14, 54)], TOP), *[line([(20, 22 + k * 8), (46, 22 + k * 8)], INK, 2) for k in range(4)]]


def i_plastic_rule():
    return [poly([(14, 10), (44, 10), (52, 18), (52, 54), (14, 54)], TOP), path("M22,44 Q22,22 32,22 Q42,22 42,44", stroke=INK, w=2.4)]


# Assembly.
def i_component():
    return [*box(-14, -6, 0, 12, 12, 12), *box(2, -14, 0, 12, 12, 12, faces=(HOT, TOP, LEFT)), *box(-6, 6, 0, 12, 12, 8)]


def i_joint():
    return [*box(-14, -14, 0, 12, 28, 8), *box(2, -14, 0, 12, 28, 8), circle(32, 30, 6, INK, 2, fill=HOT)]


def i_rigid_group():
    return [*box(-14, -6, 0, 12, 12, 12), *box(2, -6, 0, 12, 12, 12), line([iso(-8, 0, 12), iso(8, 0, 12)], HOT, 3.4)]


def i_motion_link():
    return [circle(18, 40, 10, INK, 2, fill=LEFT), circle(46, 24, 10, INK, 2, fill=LEFT), line([(18, 40), (46, 24)], HOT, 4), dot(18, 40), dot(46, 24)]


def i_drive():
    return [*i_gear(), *curved_arrow(32, 33, 27, -60, 20)]


def i_explode():
    return [*box(-8, -8, -6, 16, 16, 8, oy=50), *box(-8, -8, 8, 16, 16, 6, oy=36, hot="top"), arrow(52, 34, 52, 16, w=2.2, head=5), arrow(12, 34, 12, 16, w=2.2, head=5)]


def i_interference():
    return [*box(-16, -6, 0, 16, 14, 14), *box(-4, -14, 0, 16, 14, 10), poly([iso(-4, -6, 14), iso(0, -6, 14), iso(0, 0, 14), iso(-4, 0, 14)], HOT, w=1.4)]


def i_as_built():
    return [*i_joint(), dot(48, 14, 4)]


# Inspect, render, analysis.
def i_measure():
    return [poly([(8, 42), (46, 8), (56, 18), (18, 52)], TOP), *[line([(14 + k * 6.8, 37 - k * 6), (19 + k * 6.8, 42 - k * 6)], INK, 2) for k in range(6)]]


def i_section():
    return [*box(-12, -12, 0, 24, 24, 18), poly([iso(0, -16, -2), iso(0, 16, -2), iso(0, 16, 22), iso(0, -16, 22)], HOT, extra=' fill-opacity="0.85"')]


def i_zebra():
    out = [circle(32, 32, 21, INK, 2, fill=LEFT)]
    for k in range(-2, 3):
        y = 32 + k * 8
        half = math.sqrt(max(0.0, 21 * 21 - (y - 32) ** 2))
        out.append(line([(32 - half + 2, y), (32 + half - 2, y)], HOT if k % 2 == 0 else INK, 4.2, cap="butt"))
    out.append(circle(32, 32, 21, INK, 2))
    return out


def i_draft_analysis():
    return [poly([(12, 54), (18, 14), (46, 14), (52, 54)], LEFT), poly([(12, 54), (18, 14), (26, 14), (24, 54)], HOT, w=1.6)]


def i_curvature_map():
    # A curved surface banded light to dark by how tightly it bends.
    bands = [HOT, TOP, LEFT, RIGHT, "#5d6169"]
    out = []
    for k, fill in enumerate(bands):
        x0, x1 = 8 + k * 9.6, 8 + (k + 1) * 9.6
        out.append(path(f"M{x0:.1f},{50 - 30 * math.sin(math.pi * x0 / 64) ** 2:.1f} L{x1:.1f},{50 - 30 * math.sin(math.pi * x1 / 64) ** 2:.1f} "
                        f"L{x1:.1f},54 L{x0:.1f},54 Z", fill=fill, stroke="none", w=0))
    curve = " ".join(f"{8 + i * 2:.1f},{50 - 30 * math.sin(math.pi * (8 + i * 2) / 64) ** 2:.1f}" for i in range(25))
    out.append(f'<polyline points="{curve} 56,54 8,54" fill="none" stroke="{INK}" stroke-width="{W}" stroke-linejoin="round"/>')
    return out

def i_environment_map():
    return [circle(32, 32, 21, INK, 2, fill=RIGHT), path("M11,32 A21,21 0 0 1 53,32 Z", fill=TOP, stroke=INK, w=2), circle(42, 22, 4, INK, 1.4, fill=HOT)]


def i_appearance():
    return [*sphere(28, 36, 16), path("M38,10 L54,26 L44,30 L34,20 Z", fill=HOT, stroke=INK, w=1.8)]


def i_render_image():
    return [poly([(8, 16), (56, 16), (56, 50), (8, 50)], "#3a3a41", stroke=LINE, w=2.2), *sphere(30, 34, 10, hot=True), path("M38,44 L46,32 L54,44 Z", fill=LEFT, stroke=INK, w=1.4)]


def i_compute():
    return [*box(-12, -12, 0, 24, 24, 14), *[line([iso(-12 + k * 6, -12, 14), iso(-12 + k * 6, 12, 14)], INK, 1.2) for k in range(1, 4)],
            *[line([iso(-12, -12 + k * 6, 14), iso(12, -12 + k * 6, 14)], INK, 1.2) for k in range(1, 4)]]


def i_finish():
    return [circle(32, 32, 21, INK, 2, fill=HOT), path("M21,33 L29,41 L44,24", stroke=INK, w=4)]


def i_update():
    return [*curved_arrow(32, 32, 18, -150, 120)]


# App and navigation.
def i_home():
    return [path("M10,32 L32,12 L54,32", stroke=LINE, w=3), path("M17,28 V52 H47 V28", stroke=LINE, w=3), path("M28,52 V38 H36 V52", stroke=LINE, w=2.4)]


def i_fit():
    return [path("M10,22 V10 H22 M42,10 H54 V22 M54,42 V54 H42 M22,54 H10 V42", stroke=LINE, w=3), *box(-7, -7, 0, 14, 14, 10, oy=38, s=1)]


def i_lookat():
    return [path("M6,32 Q32,8 58,32 Q32,56 6,32 Z", stroke=LINE, w=2.6), circle(32, 32, 9, INK, 2, fill=HOT), circle(32, 32, 3.5, INK, 0, fill=INK)]


def i_orbit():
    return [ellipse(32, 32, 24, 10, stroke=LINE, w=2.2), *sphere(32, 32, 9), *curved_arrow(32, 32, 24, 150, 215)]


def i_pan():
    return [arrow(32, 32, 32, 6, w=2.6, head=6), arrow(32, 32, 32, 58, w=2.6, head=6), arrow(32, 32, 6, 32, w=2.6, head=6), arrow(32, 32, 58, 32, w=2.6, head=6)]


def i_zoom():
    return [circle(27, 27, 15, LINE, 3), line([(38, 38), (54, 54)], LINE, 5), line([(21, 27), (33, 27)], LINE, 2.6), line([(27, 21), (27, 33)], LINE, 2.6)]


def i_spin():
    return [*curved_arrow(32, 32, 18, -30, 250)]


def i_select():
    return [path("M18,10 L18,50 L28,40 L35,55 L41,52 L34,38 L48,38 Z", fill=HOT, stroke=INK, w=2)]


def i_edit():
    return [path("M44,10 L54,20 L26,48 L12,52 L16,38 Z", fill=HOT, stroke=INK, w=2), line([(38, 16), (48, 26)], INK, 1.6)]


def i_new():
    return [poly([(14, 8), (40, 8), (50, 18), (50, 56), (14, 56)], TOP), *plus_badge(40, 44, 9)]


def i_import():
    return [poly([(10, 34), (10, 54), (54, 54), (54, 34)], "none", LINE, 3), arrow(32, 6, 32, 42, w=4, head=10)]


def i_export():
    return [poly([(10, 34), (10, 54), (54, 54), (54, 34)], "none", LINE, 3), arrow(32, 42, 32, 6, w=4, head=10)]


def i_dxf():
    return [poly([(12, 8), (40, 8), (52, 20), (52, 56), (12, 56)], TOP), text(32, 44, "DXF", 13, INK, 800)]


def i_folder():
    return [path("M8,18 H26 L30,22 H56 V50 H8 Z", fill=LEFT, stroke=INK, w=2)]


def i_disclosure_open():
    return [poly([(18, 24), (46, 24), (32, 42)], LINE, w=0)]


def i_disclosure_closed():
    return [poly([(24, 18), (42, 32), (24, 46)], LINE, w=0)]


def i_undo():
    return [path("M22,20 H40 A12,12 0 0 1 40,44 H18", stroke=LINE, w=3.2), poly([(12, 20), (24, 11), (24, 29)], LINE, w=0)]


def i_redo():
    return [path("M42,20 H24 A12,12 0 0 0 24,44 H46", stroke=LINE, w=3.2), poly([(52, 20), (40, 11), (40, 29)], LINE, w=0)]


def i_play():
    return [poly([(20, 12), (50, 32), (20, 52)], HOT, w=2)]


def i_stop():
    return [poly([(16, 16), (48, 16), (48, 48), (16, 48)], HOT, w=2)]


def i_params():
    out = []
    for k, x in enumerate((20, 38, 28)):
        y = 16 + k * 16
        out += [line([(10, y), (54, y)], LINE, 2.6), circle(x, y, 5, INK, 1.8, fill=HOT)]
    return out


# Workspaces.
def i_ws_design():
    return [*box(-12, -12, 0, 24, 24, 16), path("M44,6 L54,16 L36,34 L27,36 L29,27 Z", fill=HOT, stroke=INK, w=1.8)]


def i_ws_render():
    return [*sphere(28, 36, 18, hot=True), path("M44,6 l3,7 7,3 -7,3 -3,7 -3,-7 -7,-3 7,-3 Z", fill=HOT, stroke=INK, w=1.4)]


def i_ws_animate():
    return [poly([(8, 16), (56, 16), (56, 48), (8, 48)], "#3a3a41", stroke=LINE, w=2.2), poly([(26, 22), (42, 32), (26, 42)], HOT, w=1.6)]


def i_ws_drawing():
    return [poly([(8, 12), (56, 12), (56, 52), (8, 52)], TOP), path("M14,44 H34 V22 H14 Z", stroke=INK, w=1.8), line([(40, 22), (50, 22)], INK, 1.6),
            line([(40, 30), (50, 30)], INK, 1.6), poly([(38, 40), (54, 40), (54, 50), (38, 50)], "none", INK, 1.4)]


ICONS = {name[2:]: fn for name, fn in globals().items() if name.startswith("i_") and callable(fn)}


def svg(name):
    body = "\n  ".join(ICONS[name]())
    title = name.replace("_", " ").capitalize()
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">\n  <title>{title}</title>\n  {body}\n</svg>\n'


def write(catalogue):
    for name in sorted(ICONS):
        folder = os.path.join(catalogue, f"tg_{name}.imageset")
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, f"{name}.svg"), "w") as f:
            f.write(svg(name))
        contents = {"images": [{"filename": f"{name}.svg", "idiom": "universal"}], "info": {"author": "xcode", "version": 1},
                    "properties": {"preserves-vector-representation": True}}
        with open(os.path.join(folder, "Contents.json"), "w") as f:
            json.dump(contents, f)


def sheet(out):
    cells = "".join(f'<figure><div>{svg(n)}</div><div class="s">{svg(n)}</div><figcaption>{n}</figcaption></figure>' for n in sorted(ICONS))
    html = ("<!doctype html><meta charset=utf-8><style>body{background:#28282d;color:#999;font:11px -apple-system,sans-serif;"
            "display:grid;grid-template-columns:repeat(auto-fill,120px);gap:10px;padding:16px;margin:0}figure{margin:0;text-align:center}"
            "figure div{width:64px;height:64px;margin:0 auto}.s{width:26px!important;height:26px!important;margin-top:4px!important}"
            "svg{width:100%;height:100%}</style>" + cells)
    with open(out, "w") as f:
        f.write(html)


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    write(os.path.join(here, "..", "TrigonNative", "App", "Assets.xcassets", "Icons"))
    if "--sheet" in sys.argv:
        sheet(sys.argv[sys.argv.index("--sheet") + 1])
    print(f"{len(ICONS)} icons")
