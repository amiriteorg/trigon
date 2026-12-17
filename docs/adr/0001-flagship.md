# ADR-0001 · One Trigon, two first-class CAD experiences

Accepted 2026-12-17

## Decision

A designer should be able to import a supplier's STEP part, use it in an assembly,
revise the design and produce a drawing on either platform. The document,
geometry, command semantics and undo behavior must agree across both experiences.

- **iPad** is finger-first parametric CAD. One finger orbits around the point
  touched. Two fingers grab the model. Dragging sketch geometry solves constraints
  continuously under the finger.
- **macOS** is a professional desktop workspace. Design for keyboard command
  access, precise trackpad input, dense inspectors, multiple windows per document
  and measured Metal performance on Apple silicon.

MCP and the CLI are first-class command clients. Keep the same operations available
to agents as to people, including actionable errors. SO-101 and MicroDuck demonstrate
the product and supply assembly test cases. Defer new robotics features until
STEP import and assemblies meet the gates below.

When work competes, prioritize **professional CAD completion, Mac power workflows,
iPad polish, robotics, then new frontiers**, in that order. This decision supersedes
the ordering in the [historical roadmap](../roadmap.md).

## Acceptance gates

1. Publish a versioned STEP corpus with provenance, expected measurements and
   per-file results against each released engine pin. Require at least 95% of the
   entire corpus before shipping. Report skips and errors separately and count
   neither as passes. Include units, placements, topology and geometry checks.
   Passing the current 17 analytic fixtures alone cannot establish general coverage.
2. Open a multi-document SO-101 assembly, reuse part instances, exercise joints,
   check interference and confirm BOM quantities after saving and reopening.
   Distinguish sampled motion from continuous clearance and internal part fit.
3. Complete ISO and GOST dimensions and title blocks. Check projections, sections,
   dimensions and plotted scale in PDF, SVG and DXF.
4. Before new features, test corrupt STEP, degenerate fillets and self-intersecting
   sketches. Record errors, fallback behavior, recovery and document integrity.
   Evaluate a monogon kernel replacement against measured boolean and fillet
   failures on identical inputs.

## Mac acceptance sessions

| Workflow | Evidence required |
| --- | --- |
| Commands | Record a keyboard-only design session. Cover every ribbon command through ⌘K and keyboard navigation. Document remapping and the shortcut map for .trigon documents. |
| Precision | Test two-finger orbit and pan, Shift and Option modes, snapping, magnified sketch picks and inertia on an assembly with at least 500 bodies. |
| Density | Default to dense on Mac and comfortable on iPad. Preserve PanelPane anatomy. Compare the same window and text size for at least 30% more visible tree rows with readable panels, rows and dialogs. |
| Windows | Open Design, Drawing and Render on one document. Edit and undo across two windows and check all views against one shared timeline. |
| Integration | On a fresh install, exercise menus, Dock drops for .trigon and STEP, Quick Look, sandboxed reopen and PDF export without a second Finder trip. |
| Metal | Publish hardware, scene, resolution, refresh rate and captured frame times for 500+ bodies on a 120 Hz display (8.33 ms budget). Measure interactive path tracing on M5 separately. |

## Delivery

Require Alchemi review on every PR in both repositories. Follow the
[engine migration gates](../engine-maintenance.md). Track sources in Git.
Regenerate derived binaries or host them as release assets. Reject PRs introducing
more than 5 MB of binary data. Keep evidence with [comparison claims](../comparison.md).

Match repository tags to App Store versions and the exact engine revision shipped.
After the CAD gates pass, record a 30-second iPad demonstration from finger sketch
through SO-101 assembly to torque readout for the SO-101 and LeRobot communities.
Plan a separate MCP launch after the same gates.
