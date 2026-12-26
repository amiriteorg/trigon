<img src="assets/icon.png" width="96" height="96" alt="">

# Trigon

A native parametric CAD app for iPad and Mac: design, rendering, animation, simulation and
drawings, made for fingers, Apple Pencil, and the Mac's mouse, trackpad and keyboard. Its
modelling engine (sketches, constraint solver, feature timeline, B-rep kernel, file formats) is
[Trigon's engine](https://github.com/amiriteorg/trigon-engine), derived from SolidCraft.

## How it fits together

```
apple/TrigonNative   SwiftUI app and a Metal viewport, one source for iPad and Mac:
                     the ribbon, Browser, history, dialogs, workspaces (Design, Render,
                     Animation, Simulation, Drawing), selection, sketching, navigation
   │  C API (apple/TrigonNative/Engine/trigon_core.h)
   ▼
crates/trigon-core   the engine for the app: commands, scene meshes, documents, renders,
                     drawings and studies, as JSON over the C API (src/ffi.rs)
   │
   ├─ crates/trigon-studio    .trigon documents: materials, looks and scenes over the design
   ├─ crates/trigon-render    Trigon's GPU path tracer (WGSL), with an edge-aware denoiser
   ├─ crates/trigon-drawing   engineering drawings: views, hidden lines, sections, dimensions,
   │                          PDF, SVG and DXF
   ├─ crates/trigon-sim       static stress (FEM)
   ├─ crates/trigon-flow      wind tunnel (lattice Boltzmann)
   ▼
amiriteorg/trigon-engine     pinned by commit in Cargo.toml

crates/trigon        trigon-cli and trigon-mcp: the same documents without a window
```

`docs/native-port-plan.md` lists what the app does and what is next; `docs/comparison.md` holds
Trigon against SolidCraft, Fusion 360 and Inventor.

## Input

Try the [linked fixture projects](examples/README.md) or see the [iPad controls and design notes](docs/ipad-input.md).

- **Fingers:** one finger turns the model about the point it touches, two grab it (slide,
  spread and twist at once), a tap picks. A double tap on a face picks its body.
- **Selection:** bodies, faces and edges, several at once. The bar beside the navigation bar
  filters what a tap picks (Auto, Bodies, Faces, Edges) and has Add for picking several with
  fingers alone; the Browser's body rows select too. A command opened with something selected
  takes what fits its fields.
- **Pencil:** taps, sketches and hovers (pre-selection highlights) like a finger, with its own
  precision. In Design, supported Pencil gestures can show the quick tools or switch back
  to the previous sketch tool. On iPad, tap **Tools** beside the sketch ribbon for the same palette.
- **Mac:** a click picks, a drag turns, two fingers on the trackpad turn (with ⇧ they slide), a
  pinch zooms and a rotation twists, all about the point under the pointer; a wheel zooms there.
  ⇧ or ⌘ adds a click to the selection, Esc clears it and ⌘A selects every body. An iPad with a
  keyboard takes the same keys.

## Look

Graphite (#28282D) and liquid glass, monochrome, no hue: the model runs full-bleed and the chrome
floats over it. Every interface icon is Trigon's own (`tg_*` in
`apple/TrigonNative/App/Assets.xcassets/Icons`), drawn by `apple/icons/trigon_icons.py` from
shared parts; `python3 apple/icons/trigon_icons.py --sheet out.html` writes a contact sheet to
review them. App icon: `assets/icon.png`.

## Trigon documents and looks

A `.trigon` document (`crates/trigon-studio`) wraps the design, byte for byte, with Trigon's
studio: materials (one physically based model: plastics, rubber, metals, car paint with
clearcoat, glass with refraction, emission, procedural textures), which body or face each is on,
and scenes (lighting preset, exposure, background, camera, animation). A plain `.solidcraft`
design opens as a document with no looks yet.

## Command line and agents

```sh
trigon-mcp [--in design.trigon|script.json] [--allow-path DIR]...      # design tools for agents, MCP on stdio
trigon-cli render design.trigon --out image.png [--samples 32]        # GPU path tracer, denoised
trigon-cli materials                                                   # the material library
trigon-cli look design.solidcraft --out look.trigon --body Body1=paint-red-car [--face Body1:3=glass-clear] [--lighting softbox]
trigon-cli animate look.trigon --out clip/                             # turntable or exploded-view frames
```

`trigon-mcp` serves the engine's design tools (build, inspect, measure, screenshot, save, export)
under Trigon's name; files are limited to its scratch folder, the open design's folder and
`--allow-path` folders.

## Build

Needs Rust (`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`), Xcode and XcodeGen.

```sh
xcodegen --spec apple/project.yml     # writes apple/Trigon.xcodeproj
open apple/Trigon.xcodeproj           # TrigonNative (iPad), TrigonNativeMac; the engine builds first
scripts/testflight.sh                 # archive TrigonNative and upload it to TestFlight
```

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`, and the `TrigonNativeTests` scheme.

## Licence

[Apache 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), whichever you prefer. [ATTRIBUTION.md](ATTRIBUTION.md) lists the
work of others that Trigon builds on.
