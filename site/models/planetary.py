#!/usr/bin/env python3
"""trigon.sh's flagship: a planetary gearbox, as a Trigon design script.

    python3 site/models/planetary.py > planetary.json
    trigon-cli look planetary.json --out planetary.trigon --body Housing=aluminium-bead-blasted ...

A 48-tooth ring gear cut into a flanged housing, an 18-tooth sun, three 15-tooth planets in
mesh (module 1.5, 20 degree involute teeth), a three-armed carrier on pins, an output shaft and
six socket-head bolts. Every part is a sketch and a feature, as it would be modelled by hand.
"""
import json
import math

M = 1.5  # module, mm
ALPHA = math.radians(20)  # pressure angle
Z_SUN, Z_PLANET, Z_RING = 18, 15, 48
FACE = 14.0  # gear face width
BACKLASH = 0.012  # rad taken off each tooth's half-thickness
ORBIT = M * (Z_SUN + Z_PLANET) / 2  # planet centres from the axis


def inv(a):
    return math.tan(a) - a


def gear_outline(z, add, ded, centre=(0.0, 0.0), turn=0.0, flank=7):
    """A closed involute outline, counter-clockwise: teeth `add` out and `ded` in from the
    pitch circle, the first tooth centred on angle `turn`."""
    r = M * z / 2
    rb = r * math.cos(ALPHA)
    r_tip, r_root = r + add, r - ded
    half = math.pi / (2 * z) - BACKLASH

    def psi(rho):
        # Half the tooth's angular thickness at radius rho (radial below the base circle).
        rho = max(rho, rb)
        return half + inv(ALPHA) - inv(math.acos(rb / rho))

    # A tooth whose flanks would meet before its tip radius (the ring's, with this addendum)
    # stops where it still has a flat land a quarter of its half-thickness at the pitch line;
    # flanks that crossed would pinch the outline, and the solid would touch itself there.
    if psi(r_tip) < half / 4:
        lo, hi = r, r_tip
        for _ in range(60):
            mid = (lo + hi) / 2
            lo, hi = (mid, hi) if psi(mid) > half / 4 else (lo, mid)
        r_tip = lo
    assert psi(r_tip) > 0 and psi(r_root) < math.pi / z, "tooth flanks cross: the outline would pinch"
    radii = [r_root + (r_tip - r_root) * (i / flank) ** 1.3 for i in range(flank + 1)]
    pts = []
    for i in range(z):
        c = turn + 2 * math.pi * i / z
        left = [(rho, c - psi(rho)) for rho in radii]
        tip = [(r_tip, c - psi(r_tip) + (2 * psi(r_tip)) * k / 3) for k in (1, 2)]
        right = [(rho, c + psi(rho)) for rho in reversed(radii)]
        nxt = c + 2 * math.pi / z
        a0, a1 = c + psi(r_root), nxt - psi(r_root)
        root = [(r_root, a0 + (a1 - a0) * k / 3) for k in (1, 2)]
        pts += left + tip + right + root
    cx, cy = centre
    out = [[round(cx + rho * math.cos(a), 5), round(cy + rho * math.sin(a), 5)] for rho, a in pts]
    return out + [out[0]]


def sketch(plane="XY", **kw):
    return {"command": "sketch.create", "params": {"plane": plane, **kw}}


def cmd(name, **params):
    return {"command": name, "params": params}


commands = []
add = commands.append

# Housing: the ring gear's teeth inside a 50 mm drum, on a 120 mm flange with six bolt holes.
add(sketch(name="Ring"))
add(cmd("sketch.circle.center", center=[0, 0], radius=50))
# An internal gear's tooth spaces are an external gear's teeth: bumps out to the ring's root.
add(cmd("sketch.line", points=gear_outline(Z_RING, add=1.25 * M, ded=M)))
add(cmd("sketch.finish"))
add(cmd("solid.extrude", distance=16, profiles=[{"point": [48, 0]}], operation="new", body_name="Housing"))
add(sketch(name="Flange", offset=-6))
add(cmd("sketch.circle.center", center=[0, 0], radius=60))
add(cmd("sketch.circle.center", center=[0, 0], radius=31))
add(cmd("sketch.finish"))
add(cmd("solid.extrude", distance=6, profiles=[{"point": [55, 0]}], operation="join", targets=["Housing"]))
for k in range(6):
    a = math.radians(30 + 60 * k)
    add(cmd("solid.hole", position=[round(55 * math.cos(a), 5), round(55 * math.sin(a), 5), 0], diameter=6.6, depth=6))

# Finish: the drum's top and the flange's rim rounded, as machined.
add(cmd("solid.fillet", edges=[[50, 0, 16]], radius=2, body="Housing"))
add(cmd("solid.fillet", edges=[[60, 0, 0]], radius=1.5, body="Housing"))

# Sun: 18 teeth, face 1…15 mm.
add(sketch(name="Sun", offset=1))
add(cmd("sketch.line", points=gear_outline(Z_SUN, add=M, ded=1.25 * M)))
add(cmd("sketch.circle.center", center=[0, 0], radius=5))
add(cmd("sketch.finish"))
add(cmd("solid.extrude", distance=FACE, profiles=[{"point": [10, 0]}], operation="new", body_name="Sun"))

# Planets: each turned to mesh with the sun at its place on the orbit, bored for its pin.
phi0 = math.pi + math.pi / Z_PLANET
for k in range(3):
    theta = 2 * math.pi * k / 3
    phi = phi0 + theta + theta * Z_SUN / Z_PLANET
    c = (ORBIT * math.cos(theta), ORBIT * math.sin(theta))
    add(sketch(name=f"Planet {k + 1}", offset=1))
    add(cmd("sketch.line", points=gear_outline(Z_PLANET, add=M, ded=1.25 * M, centre=c, turn=phi)))
    add(cmd("sketch.circle.center", center=[round(c[0], 5), round(c[1], 5)], radius=4.2))
    add(cmd("sketch.finish"))
    pick = [round(c[0] + 7 * math.cos(theta + 0.3), 5), round(c[1] + 7 * math.sin(theta + 0.3), 5)]
    add(cmd("solid.extrude", distance=FACE, profiles=[{"point": pick}], operation="new", body_name=f"Planet{k + 1}"))

# Carrier: a hub and three slender arms over the planets, z 16.5…21, with a pin down through
# each, narrow enough that the teeth meshing below show.
add(sketch(name="Carrier", offset=16.5))
add(cmd("sketch.circle.center", center=[0, 0], radius=11))
add(cmd("sketch.finish"))
add(cmd("solid.extrude", distance=4.5, profiles="all", operation="new", body_name="Carrier"))
for k in range(3):
    theta = 2 * math.pi * k / 3
    c = (ORBIT * math.cos(theta), ORBIT * math.sin(theta))
    add(sketch(name=f"Arm {k + 1}", offset=16.5))
    add(cmd("sketch.slot.center_to_center", p0=[0, 0], p1=[round(c[0], 5), round(c[1], 5)], width=10))
    add(cmd("sketch.finish"))
    add(cmd("solid.extrude", distance=4.5, profiles="all", operation="join", targets=["Carrier"]))
    add(cmd("solid.cylinder", radius=4, height=16, base=[round(c[0], 5), round(c[1], 5), 0.5], operation="join", targets=["Carrier"]))

# Output shaft, keyed, up from the carrier's hub.
add(cmd("solid.cylinder", radius=8, height=34, base=[0, 0, 21], operation="new", body_name="Output"))
add(cmd("solid.box", length=3, width=16, height=22, corner=[5.6, -8, 33], operation="cut", targets=["Output"]))
add(cmd("solid.chamfer", edges=[[0, 8, 55]], distance=1))

# Six socket-head cap screws in the flange.
for k in range(6):
    a = math.radians(30 + 60 * k)
    x, y = round(55 * math.cos(a), 5), round(55 * math.sin(a), 5)
    add(cmd("solid.cylinder", radius=5, height=5, base=[x, y, 0], operation="new", body_name=f"Bolt{k + 1}"))
    add(sketch(name=f"Socket {k + 1}", offset=5))
    add(cmd("sketch.polygon.inscribed", center=[x, y], radius=2.9, sides=6))
    add(cmd("sketch.finish"))
    add(cmd("solid.extrude", distance=3, direction="negative", profiles="all", operation="cut", targets=[f"Bolt{k + 1}"]))
    add(cmd("solid.fillet", edges=[[round(x + 5 * math.cos(a + 1.0), 5), round(y + 5 * math.sin(a + 1.0), 5), 5]], radius=0.8, body=f"Bolt{k + 1}"))

print(json.dumps({"commands": commands}))
