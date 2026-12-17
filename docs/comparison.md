# Trigon next to Fusion 360 and Inventor

Where the native Trigon app (iPad and Mac) stands against the two programs its users come
from, area by area. This is a reading of features, not a benchmark: "Trigon" means what
`native-port-plan.md` checks off and the app runs today; the Fusion 360 and Inventor columns are
what those programs ship as commonly known, not measured here. Each row's last column is what
Trigon still needs to be as good, and every one of those is an unchecked item in the plan.

Legend: **=** about level, **−** has less, **+** has more, **·** missing.

| Area | Fusion 360 | Inventor | Trigon | What Trigon lacks |
| --- | --- | --- | --- | --- |
| Sketch tools | lines to splines, conics, text, slots, 3D sketch | the same, plus spline tools | **=** line, 2-point, centre and 3-point rectangles, circles, arcs, polygon (centre or edge), slot, ellipse, spline, conic, text, tangent arc, point; inference snaps (points, centres, midpoints, curves, alignment guides) and the size by the finger; 3D sketch (3D lines and splines through points on the model) | 3D arcs and control-point splines |
| Sketch modify | trim, extend, offset, fillet, chamfer, mirror, patterns, move, scale | the same | **−** all of those; patterns in a row or round a typed point | a pattern along a picked line; picking points by tap |
| Constraints | full set, shown on the sketch | the same | **−** horizontal/vertical, parallel, perpendicular, equal, tangent, coincident, concentric, symmetric, fix, midpoint, collinear, dimensions of a curve and between two | a point onto a middle, showing them on the sketch |
| Solid features | extrude, revolve, sweep, loft, rib, web, coil, shell, draft, split, thread | the same, plus emboss, decal | **−** extrude, revolve, sweep, loft, rib, web, coil, emboss, decal, draft, split, offset face, scale, torus, thread, combine | sweep rails; split, replace and delete face |
| Construction | planes, axes and points many ways | the same | **−** offset, angle, midplane, tangent planes | 3-point, 2-edge, perpendicular and along-path planes; axes; points |
| History and parameters | timeline, parameters, configurations | browser, parameters, iParts and iAssemblies | **−** feature menu (edit, rename, suppress, reorder, roll back to here, delete asking what depends on it), failing features marked with the reason, parameters table with expressions, configurations (parameters and feature suppression) | editing each feature in its own dialog, drag to reorder; configuring joints and materials |
| Surfaces | extrude to patch, trim, extend, stitch, thicken | fewer than Fusion | **=** against Inventor, **−** against Fusion: extrude, revolve, sweep, loft, patch, offset, thicken, stitch, trim, untrim, extend, blend, ruled | boundary, match, fair; trim by sketch curves |
| Sheet metal | rules, flanges, unfold, flat pattern | the strongest of the three | **−** rules, base and edge flange, hem, fold, unfold, convert, DXF flat pattern | contour flange, perforate, bend tables |
| Plastic | rules, boss, snap fit, lip, rest | few dedicated tools | **=** against Fusion: boss, snap fit, lip and groove, rest, rules | a rule library and per-body rules |
| Assembly | components, joints, motion links, contact | constraints, joints, contact solver | **−** [linked designs](assemblies.md), repeated placements, update, relink, BOM quantities, ground, six joint types, as-built, limits, rigid group, gear, rack and pinion, screw, cam, motion link, contact sets, exploded view; a Robotics workspace: URDF robots in, joints driven, a dynamic run under gravity with end-stops, URDF, SDF and MJCF out | library parts, a nested component tree |
| Inspection | measure, section, interference, zebra, draft, curvature map and comb | the same | **=** except the comb: measure, section, interference, zebra, draft, curvature map | curvature comb; component properties |
| Rendering | path traced, decals, environments | ray traced studio | **−** materials per body and per face, lighting, path traced images, decals | the environment in the viewport |
| Animation | storyboards with keyed moves, camera paths | Inventor Studio: keyed joints, cameras | **−** turntable, a motion study driving one joint, rendered to a movie | several keyed joints, camera moves, exploding in the clip |
| Simulation, structural | static stress, modal, thermal, buckling, nonlinear (cloud) | static stress and modal, on the machine | **=** against Inventor's static stress: fixed faces, forces, pressure, gravity, load cases, 14 materials and custom ones | modal, thermal and buckling studies |
| Simulation, flow | Autodesk CFD is a separate product | none built in | **+** a lattice Boltzmann wind tunnel on the device: drag, lift, coefficients, surface pressure, several bodies, a speed slice | streamlines; choosing the slice's plane |
| Drawings | views, sections, details, parts lists, balloons, hole tables | the strongest of the three | **−** views, full, half and offset section views, detail views, parts lists, balloons, hole tables, PDF and DXF | placing the detail by tap, more sheets, aligned and broken-out sections |
| Files | STEP, IGES, many meshes, cloud data | STEP, IGES, AnyCAD | [19/19 analytic STEP fixtures](step-conformance.md) passed Open and Insert. Formats include STEP, IGES, FreeCAD, Rhino, 3MF, STL, OBJ, glTF, DXF, SVG in; STEP, STL, 3MF, OBJ out | supplier assembly coverage, canvases, checkpoints and saved views |
| Platforms | Windows and Mac, cloud account | Windows | **+** native iPad (finger and Pencil first) and Mac, open source, files stay on the device | |

## Reading it

- Trigon is at Fusion's and Inventor's level in inspection, file exchange, and Inventor's
  static stress. It is ahead in where it runs (a native, offline iPad app) and in having a wind
  tunnel at all.
- It is behind in the depth of each area rather than in missing areas: every workspace exists,
  and each "lacks" cell above is a list of commands, not a missing workspace.
- The largest gaps by how often people need them: sketch dimensions between curves, more
  drawing sheets, and configuring joints and materials. `native-port-plan.md` orders them that way.
