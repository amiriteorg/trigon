# Trigon native: porting SolidCraft's features

Goal: the native iPad and Mac app does everything SolidCraft does (and Fusion 360 and Inventor
users expect), in Trigon's own interface. The engine already has the features. Each one needs
three things in the app: a ribbon button where SolidCraft puts it, a dialog for its inputs, and
picking in the viewport that fills that dialog.

## How: one command spec, one dialog

Writing a Swift dialog for each of 200 commands would be 200 copies of the same code. Instead,
each command is **data**: a `CommandSpec` holds its engine id, label, icon, its inputs
(selections of faces, edges, bodies, profiles, a plane, an axis, a point; numbers with units;
choices; toggles), and how they become engine parameters. One `DialogPanel` shows any spec, and
one routine fills its selections from viewport picks. Porting a command means adding one spec
entry and a test of the parameters it sends. A command that needs more than that, such as sketch
tools or joints, gets its own small piece and still reuses the spec's fields.

Rules for every step:

- Each step ships on its own: a spec and its test, checked in the simulator, committed.
- Engine work goes in `crates/trigon-core`, with a Rust test that fails first. The app only
  calls the C API.
- Nothing ships greyed out without saying "coming".

## Order

Each phase is ordered by how often people need the command.

### 1. Foundation
- [x] Data-driven `CommandSpec` and generic dialog. Existing commands move onto it, with no
      change in behaviour (the existing tests stay green).
- [x] **Combine**: join, cut, intersect bodies (`solid.combine`); keep tools.

### 2. Sketching
- [x] Sketch on any face: a flat one is the plane, a curved one its tangent plane at the tap
      (`trigon.sketch_on_face`); Emboss wraps the sketch onto a cylinder.
      Known kernel limit: an emboss profile may not cross a cylinder's seam. The engine's
      cylinder is two faces joined at 45° and 225°. Fix that in the SolidCraft kernel.
- [x] Tools: line, 2-point and centre rectangle, circle, 3-point circle, 3-point and centre
      arc, polygon, slot, point.
- [x] Sketch on an origin plane or a construction plane (a Plane menu; every menu of origin
      planes offers the design's construction planes), and edit an existing sketch.
- [ ] Project to a curved surface (`sketch.project_to_surface`) and project edges (`sketch.project`).
- [x] Ellipse (centre, long axis, a point on the short side).
- [x] Spline (tap its points, then Done, or the first point again to close it) and Text (the
      panel's words and height, one tap places it; its outlines are profiles).
- [x] Tangent arc (on from the end of a line or arc tapped first); Centerline (selected lines
      made axes).
- [x] More tools: 3-point rectangle (a side, then how far across), edge polygon (one side, built
      to its left), conic (its ends, then the apex; a parabola).
- [x] Modify: trim and extend (a tap), offset (the curve's chain, then the side), fillet (two
      curves); distance and radius in the sketch panel.
- [x] Modify: chamfer (two lines, the panel's distance); mirror (Select the curves, then the
      mirror line last).
- [x] Pattern (Select the curves): a row along X (how many, how far apart) or round the
      origin (how many).
- [x] Move (X, Y and a turn about the origin; or a copy there), Scale (about the origin),
      Copy and Paste (into this sketch or another): the panel's Move page for the selection.
- [x] Turn, scale and the round pattern about a point typed in (the origin by default).
- [ ] Modify: a pattern along a picked line; picking the point by tapping.
- [x] Select tool: tap curves; constraints offered for what fits (horizontal/vertical,
      parallel, perpendicular, equal, tangent, coincident); a curve's dimension (length,
      diameter, radius); construction; delete. Edit Sketch from the Browser or History.
- [x] Constraints: concentric (two circles or arcs), symmetric (two curves, then the line),
      fix (anything selected).
- [x] Constraints: midpoint (two lines: the second's middle onto the first's) and collinear.
- [x] Dimensions between two curves: parallel lines' distance, other lines' angle, a line and
      a circle's gap, two circles' centres (the panel names which, in mm or degrees).
- [ ] Constraints: a point onto a line's middle (picking sketch points); showing constraints
      and dimensions on the sketch.
- [ ] 3D sketch: line, spline, point.

### 3. Solid
- [x] Extrude to object, through all, to next, symmetric, two sides, taper and start offset.
- [x] Revolve options: flipped, symmetric, two sides, to object.
- [x] Loft (sections: tap each sketch, in order) and Sweep (a profile sketch along curves of
      another, tapped in order; twist). A tap outside a sketch picks the nearest shown curve.
- [ ] Sweep and loft options: rails, orientation, scale; a single profile of a sketch with
      several.
- [x] Rib, web, coil.
- [x] Draft, split body (through the tapped point), offset face, scale, torus, thread.
- [ ] Split face, replace face, delete face, thicken.
- [ ] Align, pattern on path, mirror features.
- [x] Construct: offset plane, plane at angle, midplane, tangent plane (via a sketch on a curve).
- [ ] Construct: planes through 3 points, 2 edges, perpendicular, along path; axes; points.

### 4. History and parameters
- [x] One feature menu in the Browser and History: edit, suppress, move earlier or later,
      delete (each one undo step), roll history here.
- [ ] Edit any feature in its own command dialog (today: the inspector); drag to reorder;
      folders.
- [x] Parameters table: user parameters (add, delete while unused) and every feature's and
      dimension's input as an expression that can use them; Return applies (one undo step).
- [ ] Parameters: favourites, comments, rename, import and export.
- [x] Configurations (`config.*`): parameters and feature suppression; joints and materials not yet.

### 5. Inspect
- [x] Measure: area, length, diameter, distance and angle of one or two faces or edges; the
      design's volume, area and mass with nothing picked.
- [x] Centre of mass (Measure with nothing picked): the bodies' centres weighted by mass, listed
      and marked by a cross drawn through the part.
- [ ] Component properties (per component, not per body).
- [x] Section analysis: a clip plane across X, Y or Z at any depth, either side, with
      hatched caps; picking ignores the cut-away part.
- [x] Interference: every pair of bodies that overlaps, the overlap's volume, outlined in the
      viewport; checked again after each change.
- [x] Zebra (stripe count) and draft analysis (pull direction, angle), drawn by Trigon's
      shader.
- [x] Curvature map (Inspect): each face coloured by how tightly it bends, blue flat to red at
      the panel's radius or tighter (trigon-core fits each triangle's shape operator to its
      normals); shown while the panel is open, following every change.
- [ ] Curvature comb.

### 6. Surface, sheet metal, plastic
- [x] Surface tab: extrude, revolve, sweep, loft, patch, offset, thicken, stitch.
- [x] Surface Modify: trim (by a plane or a tapped face, keeping the tapped side), untrim,
      extend (natural, tangent, curvature), blend (G0/G1/G2), ruled, reverse normal, unstitch.
- [ ] Surface: boundary, match, fair; trim by sketch curves.
- [x] Sheet Metal tab: rule (thickness, bend radius), base and edge flange, hem, fold along a
      sketch line, unfold and refold, convert a plate, flat pattern as DXF.
- [ ] Sheet metal: contour flange, perforate, bend table, rule library; a fold across a bend
      (engine: not supported yet).
- [x] Plastic tab: boss (with its screw hole), snap fit (hook direction), lip or groove on a
      rim, rest, plastic rule (wall, draft).
- [ ] Plastic: rule library and assigning rules to bodies; boss ribs, draft and fillet.

### 7. Assemble
- [x] Components from bodies; Joint (rigid, revolute, slider, cylindrical, ball, planar) between a
      tapped face of each part, with angle and offset; Drive Joint to an angle or distance.
- [x] The Browser's Components: every placed component, a pin on grounded ones, Ground and
      Unground in its menu.
- [ ] Components: new, insert design, library parts and fasteners; activate, rename, nesting
      shown as a tree.
- [x] Joints: as-built (two parts where they stand), limits, rigid group, gear (teeth or radii,
      external or ring), rack and pinion, screw (one cylindrical joint or a pair), motion link;
      their joint menus list the design's joints.
- [x] Joints: cam (needs a profile pick), contact sets.
- [ ] Motion: drive, motion link, motion study, trace; exploded views.
- [ ] Contact sets and interference.

### 8. Insert and manage
- [x] Insert (File menu): STEP, IGES, FreeCAD, Rhino as solid bodies; 3MF, STL, OBJ, glTF as
      meshes; one undo step. Export: STEP, STL, 3MF, OBJ, to share or save.
- [x] Mesh tab: Insert Mesh, Convert Mesh (a constant-section mesh to editable faces; engine
      limit: other meshes are refused with the reason), export STL, 3MF, OBJ. Utilities tab:
      Parameters, Insert, every export, the inspection tools.
- [x] Insert DXF and SVG (File ▸ Insert): into the sketch being edited, or a new sketch on XY.
      Engine limits: an SVG's rounded corners (rx) come in square; SVG y runs down.
- [x] Canvases and decals (drawn in the viewport; decals placed on a tapped face).
- [ ] Units, materials, checkpoints, saved views.

### 9. Workspaces, deeper
- [x] Render: materials, lighting, path traced images.
- [x] Simulation: static stress (fixed faces, forces).
- [x] Drawing: views, sheet, PDF and DXF.
- [x] Animation: turntable clip to movie.
- [x] Simulation: pressure loads.
- [x] Simulation: gravity (the body's own weight from its material's density), alone or with
      a force or pressure; results to three significant figures.
- [x] Simulation: load cases (each its own loads over the study's fixed faces and material; a
      new case copies the one shown); Solve runs them all, a table of each case's stress and
      safety factor with the worst marked, a tap shows that case's field.
- [x] Simulation materials: steel, stainless, aluminium 6061 and 7075, titanium, brass, copper,
      grey cast iron, ABS, PLA, PETG, nylon, polycarbonate, acetal (one handbook table:
      stiffness, Poisson ratio, yield, density).
- [x] Wind tunnel (Simulation ▸ Study): a tapped body in air or water at a speed along an axis,
      Quick (150 k cells) or Fine (1 M); drag, lift, their coefficients, Reynolds number, and
      the body coloured by surface pressure (trigon-flow's lattice Boltzmann solver).
- [x] Custom material (the menu's Custom…: stiffness, Poisson ratio, yield, density).
- [x] Several bodies in the wind tunnel (tap each), run together, coloured on one pressure
      scale. Quick is 200 k cells and 12 flow times; parts thinner than a few cells need Fine.
- [x] Simulation: a flow slice (the air's speed on a vertical plane along the flow through the
      bodies' middle, a length ahead to three behind), drawn in the Wind Tunnel panel on the
      results ramp with the part in graphite: the wake shows.
- [ ] Simulation: streamlines; choosing the slice's plane.
- [x] Render: a material on one face (Appearance: This face | Whole body), drawn in the
      viewport over the body's, path traced, saved, undone.
- [x] Render: decals in path traced images.
- [ ] Render: environment preview in the viewport.
- [x] Animation: a motion study clip (Turntable | Motion): a joint driven from one value to
      another over the clip, saved as the study Motion; preview poses it live and puts the
      design back after (no undo steps, saved at rest); Render Clip poses each frame.
- [x] Exploded View (Assemble): the parts pushed apart by a scale (the design keeps the view,
      one undo step) and shown, or assembled again (no undo step). The app adds an undo step
      only when the engine recorded one (`trigon.history`).
- [ ] Animation: several keyed joints, camera moves, exploding in the clip.
- [x] Drawing: a parts list (bill of materials) on the title block, from the components (a
      design without components lists its bodies), switched in the Sheet panel.
- [x] Drawing: a section view (Front, Top or Right cut through the middle): what is behind
      the cut face hidden, the face hatched, SECTION A-A, the cutting plane with arrows on the
      neighbouring view.
- [x] Drawing: half and offset sections (the plane stepping between depths along the view,
      ISO 128-44; the cutting plane jogs between them on the neighbouring view).
- [x] Drawing: balloons on the isometric view, one per parts list row, numbered as the list,
      clear of the part and of each other, a leader to a dot on the part.
- [x] Drawing: a hole table (the top view's holes tagged A1… clear of the part's lines, listed
      with X, Y from the view's corner and size, on the parts list or title block).
- [x] Drawing: a detail view (the top view's smallest hole, or its middle, circled and lettered,
      drawn twice as large where the sheet has room, labelled with its scale).
- [x] Drawing: a half section (Sheet ▸ Half section): the view's right half cut and hatched, the
      left drawn whole; the cutting plane from the middle across the cut half, one arrow.
- [ ] Drawing: offset sections, choosing the detail's place by tapping, more sheets.
- [ ] Drawing: a known flaw: Speaker's half section draws six short lines, the mesh rows of the
      base's inner fillet, from the middle to the next row vertex (3.2 mm) as if they were
      creases. Not the sliver dropping (snapping clip points instead left them unchanged).
