# Trigon roadmap: from capable to an alternative to Fusion, Inventor and SolidCraft

What stands between Trigon and being the CAD program someone picks over Fusion 360, Inventor or
SolidCraft on a Mac or iPad, in the order it gets done. Each item is checked off only when it
works in the app, has a test where one can be written, and is on the iPad. The feature-by-feature
comparison is [comparison.md](comparison.md); the port's history is
[native-port-plan.md](native-port-plan.md).

## 1. Render: a studio you can see live

The viewport lights every model with one fixed look; the Render workspace's lighting, rotation,
exposure and background only reach the path tracer. In Render, the viewport becomes the studio.

- [x] The lighting environment (Studio, Softbox, Sunset, Overcast, Dark) lights the model in the
      viewport: reflections and diffuse light (its irradiance) from the same map the path
      tracer uses, turned and exposed as it does, through the same tone curve.
- [x] Rotation, intensity and exposure change the viewport as they are dragged.
- [x] The background as set: the environment itself, a colour (with a colour well), or a
      checker for transparent.
- [x] A ground under the model with a soft contact shadow.
- [x] Switching the ground shadow off (Scene panel, saved with the scene; older scenes keep it on).
- [x] A shadow cast from the environment's brightest light, and a ground in the path tracer:
      the path tracer catches upper-hemisphere shadows on a seamless floor under the model
      (colour and transparent backgrounds, rotating with the environment and following the Shadow
      switch), and the viewport casts a live 1024×1024 PCSS soft shadow from the environment's
      dominant light.
- [x] Rough metals as bright as the path tracer makes them: a GPU GGX-prefiltered specular mip
      chain (`prefilter_env_kernel`), 2D GGX BRDF integration LUT (`brdf_lut_kernel`),
      off-specular dominant reflection direction, and Fdez-Agüera multiscattering energy
      compensation keep bead-blasted aluminium's sides as luminous as a render.
- [x] Materials read as materials: full optical properties (`ior`, `transmission`, `clearcoat`,
      `clearcoat_roughness`, `emission`) reach the viewport; metals mirror the environment,
      plastics show soft dielectric gloss, car paints carry clearcoat, lights glow, and glass is
      drawn in a two-pass see-through Fresnel pipeline.
- [x] Changing a material on a body or face shows at once, before any render.
- [x] A camera for the render: framing (Keep This View, Go To, Update, Clear), focal length
      (14–200 mm) and thin-lens depth of field (f-stop and focus distance) in the Scene panel,
      saved with the scene in `.trigon`.
- [x] Progressive path tracing in the viewport (refines while still), stoppable at any time:
      Ray Trace toggle in the Render ribbon with floating progress/Stop pill, non-destructive
      denoised checkpoints (`Tracer::rgba8_denoised`), reusable shared GPU context, immediate
      pause/resume on camera or scene changes, and backdrop-only Metal compositing over Studio
      and Clear backgrounds.
- [x] Your own HDR environment from Files: pick `.hdr` (Radiance RGBE/XYZE, including 4K/8K
      downsampled with energy-preserving box filtering) or `.exr` (via ImageIO) from the Scene
      panel, embedded in `.trigon` with Undo/Redo and live lighting across the Metal studio,
      directional cast shadow, offline renders, and progressive Ray Trace.
- [x] Drag and drop: a material dragged from the library onto the model goes on the body it
      lands on (and selects it).
- [ ] A picture dragged in from Photos or Files becomes a decal on the face it lands on (built;
      not yet tried with a real drag from another app).
- [x] A larger library, 80 materials in seven groups: plastics in eight colours (gloss, matte,
      soft-touch) and translucent; metals (steel, titanium, brass, bronze, cast iron, zinc,
      nickel, silver and anodised aluminium in five colours, beside the originals); glass
      (clear, frosted, four tints, polycarbonate); rubber and silicone; paints; ceramics;
      lights. Any material in any colour from the panel's colour well.
- [x] Wood, stone, fabric and leather: 23 materials across four new categories (oak, walnut,
      maple, cherry, ebony, bamboo; Carrara & Nero marble, speckled granite, architectural
      concrete, slate, warm terrazzo; natural linen, charcoal cotton, indigo denim, grey wool
      felt, olive canvas, crimson knit; saddle, black pebbled, natural tan & oxblood leather,
      charcoal suede) driven by UV-free 3D procedural textures (concentric cathedral wood grain,
      warped marble veins & Voronoi crystal flecks, triplanar plain/twill textile weave, and
      Voronoi pebbled hide) shared across the GPU path tracer and live Metal studio viewport.
- [x] Swatches rendered in the studio instead of drawn: reusable GPU `SwatchStudio` traces each
      library material on a 30 mm studio sphere (128×128, 48 spp, à-trous denoised, straight-alpha
      silhouette) via `tc_render_swatch`, prioritized by visible category and PNG-cached on disk
      under `Caches/TrigonSwatches/`.

## 2. One coherent look

- [x] A written design system (type scale, spacing, radii, colours, motion) in `Theme`, and every
      panel, dialog and bar using only it; a check that fails on raw sizes outside it
      (`docs/design-system.md`, `Theme` tokens in `Commands.swift`, and `DesignSystemTests` in
      `AppearanceTests.swift`).
- [x] One panel anatomy everywhere: header, sections with captions, fields, actions at the foot
      (`PanelPane`, `PanelHeader`, `PanelSection`, `PanelField`, and `PanelFooter` in
      `Chrome.swift`, used across all 16 right-hand panels and dialogs, enforced by
      `DesignSystemTests`).
- [x] Icons: one family, one stroke weight, one optical size, for every command (`trigon_icons.py`
      generates 167 dark+light vector icons in a 64×64 viewBox normalised to `[4..60]` with
      canonical stroke weights `{0, 2.6, 4.4, 7.6}`; `Theme.Icon` tokens and unified `tg_*` bars
      across Ribbon, AppBar, NavBar, SelectionBar, HistoryBar and ViewCube, guarded by
      `DesignSystemTests`).
- [x] Light appearance as well as dark (File ▸ Appearance: Dark, Light or System; Dark by
      default): every theme colour has both, the view cube follows, the setting reaches every
      window including the document browser.
- [x] A light 3D view in the light appearance: a pale ground, the grid soft grey, sketch
      lines, handles and marks in ink; coloured lines (construction, axes) as they are.
- [x] Motion: panels, menus and selection all on the shared spring; Reduce Motion honoured
      (`View.trigonAnimation`, Reduce Motion transitions/press scale in `Theme.Motion`, instant
      camera flights in `ViewportModel`, guarded by `DesignSystemTests`).
- [x] Empty states that say what to do next (empty design, no selection, no results)
      (`EmptyState`, `EmptyHint`, `EmptyDesignPrompt`, and ribbon search no-results with matching
      tab jumps in `Commands.swift` and `Chrome.swift`, across every workspace and panel).

## 3. Tooling that is quicker and clearer

- [x] Every modelling dialog previews its result live as its values change (no undo step
      until OK; Cancel puts the design back; a tap for the dialog picks the real geometry, not
      the preview), and says why when its values cannot make the feature.
- [ ] Every feature edits in its own dialog from the timeline (not only the inspector).
- [x] Drag handles for fillet and chamfer: an arrow on the picked edge, into the corner,
      setting the radius (or distance) as it is dragged, the result previewed live.
- [x] Drag handles for Shell (into the body, the wall's thickness), Press Pull and Offset
      Face (out of the face, either way).
- [x] Move's gizmo: an arrow per axis (X red, Y green, Z blue) from the bodies' middle,
      dragged to set that axis's offset, the move previewed live.
- [x] A turn ring on the gizmo: dragged round, it turns the bodies about their middle in 5°
      steps (the move now pivots there, not at the world origin).
- [x] Revolve's angle ring: about the revolve axis (the sketch's X or Y, or a world axis), level
      with the profiles; dragged round, it sets the angle (1° to 360°), the revolve previewed live.
- [x] A command ring (press and hold empty space): New Sketch, Extrude, Fillet, Shell, Move,
      Combine, Box and Hole round the finger, kept on screen; a tap opens one.
- [ ] The ring's commands chosen by what is used most. (On the Mac a right-click on empty space
      calls the same hold, so the ring should open there; not yet tried by hand.)
- [x] Sketch constraints and dimensions drawn on the sketch: H, V, ∥, ⊥, =, tangent,
      concentric, collinear, midpoint, symmetric and fix marked at the curves they hold;
      distances, lengths, radii, diameters and angles with their values; they follow the view.
- [x] A dimension edited by tapping its value (a number, parameter or formula, or removed);
      a constraint removed by tapping its mark.
- [x] Sketch dimensions that take expressions and parameter names (`width / 2`), as the
      Parameters table and feature inputs do; the sketch follows when the parameter changes.
- [x] Dimensions between points from the Select tool: a tap takes a point (a corner, an end, a
      centre) before a curve; two points dimension aligned, horizontal or vertical, a point and
      a curve their distance apart.
- [x] How constrained the sketch is: curves still free drawn bright, held ones muted, and the
      freedoms left (or "Fully constrained") in the sketch panel, from the solver's analysis.
- [x] Undo and redo say what each step is ("Undo Fillet"); held, they list the latest ten by
      name, to go back or forward several at once.
- [ ] Command search that runs the command and explains what it needs.
- [x] Reorder features from the history: a chip's Move To…, then a tap on the chip where it
      goes (the strip says so, with Cancel), through `timeline.reorder`.
- [ ] Reorder by dragging a chip onto another: built, but in the simulator the drag never
      reached the drop (the chip's long-press menu or the strip's scrolling may take it), so
      it is unverified on a device.
- [ ] Selection: window and lasso selection by drag; select tangent chains of edges.

## 4. Modelling depth

- [x] Sweep with a twist, an end scale or a guide rail; loft with a guide rail or a centre line
      (the engine had them; the dialogs now offer them). A 4 x 4 square swept 50 mm grows to
      1867 mm³ at scale 2 and 3467 mm³ along a rail, as the frustum gives.
- [ ] Split face, replace face, delete face (direct editing).
- [x] Construction from taps: planes through two edges and tangent to a curved face; axes
      through a cylinder, on an edge and through two planes; points at a round edge's centre
      and where two edges meet (beside offset, angled and mid planes).
- [x] Construction geometry drawn in the 3D view, in construction amber: planes as a square
      outline, axes as a long line, points as a small cross, sized to the model.
- [x] Construction axes to turn about: Revolve, Surface Revolve and a circular Pattern offer
      the design's axes after X, Y and Z (planes were already offered in every plane menu).
- [x] Construction geometry in the Browser: a Construction folder lists each plane, axis and
      point with its eye (and the folder's own), saved with the design; hidden ones are not drawn.
- [ ] Construction geometry to tap in the 3D view (rather than choose by name).
- [ ] Construction: 3-point plane, plane along a path, point along a path (need vertex picks).
- [x] Patterns along a path (a sketch's curves), and of a feature of the design (a hole, a
      boss) as well as of bodies: Pattern's Of and Type. Four of a hole cut through a plate take
      out four holes; a cube along a line makes five cubes.
- [x] Fillet shapes: Varying (from Radius at the end nearest the tap to End radius), Smooth
      (curvature-continuous) and Chord, besides Round. Varying 2 to 6 mm along a 40 mm edge
      takes out 148.8 mm³, as (1 - pi/4) L (r1² + r1 r2 + r2²) / 3 gives.
- [ ] Corner setback fillets (they need a corner, a vertex, picked).
- [ ] Nested components and inserting other designs and library parts.
- [x] Sheet metal: Path Flange (a contour flange from a sheet edge along a sketch's lines) and
      the bend table out as CSV beside the flat pattern's DXF.
- [x] Sheet metal: Jog (a step along a line), Bead (ribs along lines) and Perforate (a hole field,
      drawn or cut) in the Modify group.
- [x] Sheet metal: Tab (a sketch's profiles join a panel through the sheet; it unfolds with it).
- [ ] Sheet metal: corner joins (the engine names corner edges; the app needs to pick them).

## 5. Drawings, simulation, animation

- [ ] Drawings: several sheets, placing views and details by tap, aligned and broken-out
      sections, dimensions placed by tap.
- [x] Simulation: natural frequencies (Frequencies in the study panel): the lowest modes of a
      body held by its fixed faces, each mode's movement coloured on the body. Subspace
      iteration on the stress study's own voxel model; a steel cantilever's first mode is within
      0.2% of beam theory (`trigon-sim/tests/acceptance.rs`).
- [x] Mode shapes animated: the body shown swings in its mode (on the GPU, a sixteenth of its size
      each way every 1.6 s), its edges hidden while it does.
- [x] Simulation: steady heat (Heat in the study panel): faces held at a temperature, faces
      heated with a power, the temperatures coloured on the body. A steel bar reads 20.00 and
      220.00 C at its ends where Fourier's law gives 20 and 220.
- [x] Heat lost to the air (convection): every face not held loses h (T - T_air); a body
      cooled by the air needs no held face. A copper cube in air reads its 61.67 C exactly.
- [x] Simulation: linear buckling (Buckling in the study panel): the load factors at which the
      stress study's loads buckle the body, each buckled shape shown and swinging. A steel
      column's factor is within 0.2% of Euler's fixed-free load.
- [x] Thermal stress: a stress (or buckling) study's body warmed to a temperature, or by the Heat
      study's set-up (which has its own held and heated faces now). A steel bar warmed 100 K
      grows 0.1218 mm (alpha dT L = 0.12) and, clamped at both ends, carries 254.7 MPa (252).
- [x] Heat lost by radiation (an emissivity with the air): a copper cube radiating 1 W reads
      75.25 C where Stefan-Boltzmann gives 75.25.
- [x] Heat over time (Over time in the Heat study): implicit Euler with each material's heat
      capacity, the hottest temperature charted against time. A copper cube in air after one
      time constant reads 46.30 C where the lumped solution gives 46.34.
- [ ] Simulation: contact between bodies; nonlinear materials.
- [ ] Wind tunnel: streamlines, a chosen slice plane.
- [x] Explode in the clip: a turntable can explode its parts out and back as it turns.
- [ ] Animation: several keyed joints, camera moves; a storyboard.

## 6. Files and documents

- [ ] Saved views and checkpoints in the document.
- [x] Units per document (File ▸ Units: mm, cm, m, in; metric first, mm by default): saved in
      the `.trigon` file, the design itself always in mm. Dialog lengths, typed sketch
      dimensions and their badges, live sketch sizes and Measure read in them.
- [x] Units in the feature inspector (a bare number typed there is in the unit shown) and in the
  study's displacement readouts.
- [x] Drawings in the units shown: dimensions, hole sizes, the hole table and the title block.
- [ ] Export drawings and renders straight to Files and the share sheet from every workspace.
