<img src="assets/icon.png" width="96" height="96" alt="">

# Trigon

[Trigon's engine](https://github.com/amiriteorg/trigon-engine)'s parametric CAD (sketches, constraint solver,
feature timeline, B-rep kernel) as a native iPadOS app, with Apple Pencil as a first-class input.
It also runs on macOS.

## How it fits together

```
apple/   SwiftUI app + CanvasView (UIKit): owns the CAMetalLayer, reads Pencil, touches, keys,
         drives frames with a 120 Hz CADisplayLink
   │  C API (apple/Trigon/trigon.h)
   ▼
crates/trigon/src/ffi.rs    the only unsafe code: exported symbols, the layer → wgpu surface
crates/trigon/src/host.rs   egui + wgpu on Metal; turns platform input into SolidCraft's input
crates/trigon/src/pickers.rs  SolidCraft's Open/Save asks, answered by the view's document picker
   │
   ▼
SolidCraft (solidcraft-engine, solidcraft-ui-egui, solidcraft-pathtrace), pinned by commit in
Cargo.toml to amiriteorg/trigon-engine (derived from SolidCraft)
```

`crates/trigon/src/setup.rs` is what both hosts do to SolidCraft: the brand, the services, the
renderers.

## Trigon on SolidCraft

Trigon tracks SolidCraft through these branches, merged in `trigon/integration`:

- **Brand hook** (`trigon/brand-hook`): SolidCraft's `Brand` (name, logo, colours, links, and
  features a host can switch off, and the version on the application bar). Trigon sets its name,
  logo and version, and turns off the update check and
  Report a bug, since SolidCraft's release feed and tracker aren't Trigon's. Storage folders, file
  formats and the `.solidcraft` extension stay SolidCraft's.
- **Agents** (`trigon/invincible-agent`): Invincible (`invincible-agent acp`) as a built-in agent on
  the Mac, and **Remote agents**: ACP over `ws://`/`wss://`, which is how the iPad talks to an agent
  running on a Mac or a server (iPadOS can't start programs). Tokens are kept in the Keychain. Remote
  agents can chat but can't drive the CAD tools yet (see SolidCraft's docs/agent-chat.md).
- **GPU path tracer** (`trigon/pathtracer`): `solidcraft-pathtrace`, a progressive, physically based
  path tracer in Rust and WGSL (principled BSDF, environment importance sampling with MIS). Trigon
  installs it for final renders; Render › Render Image offers **Path traced (GPU)** with samples
  per pixel (`trigon/render-pathtrace`), and render jobs and agents can ask for it too
  (`render.start` with mode `final`).
- **Touch layout** (`trigon/touch-layout`): see Look.

On the Mac, `cargo run -p trigon` opens SolidCraft in an eframe window (`src/desktop.rs`). The iPad
app also runs on Apple silicon Macs as a "Designed for iPad" app.

## Apple Pencil and touch

- **Every Pencil sample**: coalesced touches (240 Hz) go to SolidCraft, not one per frame.
- **Hover** (M2 iPad Pro and later): the tip hovering above the glass moves SolidCraft's pointer,
  so you get pre-selection highlights and snap previews before you touch down.
- **Double tap / squeeze** follow the system setting: "switch to previous" sends Esc (finish or
  cancel the current tool), the palette actions open SolidCraft's command palette at the tip.
- **Fingers**: a tap presses buttons and picks, a drag from empty space orbits freely (about
  what it touched, past straight up or down; a flick keeps turning), two fingers pan, pinch zooms
  toward what is under the fingers, two fingers twisting turn the model with them, touch and
  hold opens the context menu, a two-finger tap undoes and a three-finger tap redoes. A tapped
  text field gets Trigon's number pad beside it (ABC for the system keyboard), so the model
  stays in view; a field a tool opens under the finger doesn't bring up a keyboard. The same with "Only Draw with Apple Pencil" on.
- Trackpad and mouse: iPadOS pointer with hover and scrolling. Hardware keyboard: SolidCraft's
  shortcuts; the software keyboard shows only while a text field is being edited.
- **The software keyboard** comes up when you tap a text field, not when a dialog focuses one by
  itself (Extrude's distance, for example); a hardware keyboard types into it either way.
- A tap is split across frames (hover, press, release) because SolidCraft picks what was hovered
  the frame before, the way a mouse always hovers first.

## Look

- **Theme:** `assets/trigon-theme.json`, a SolidCraft theme file after the icon: graphite chrome,
  silver for what you touch, a studio-dark viewport, selection kept blue. Trigon picks it unless
  you chose another theme (Preferences › Interface).
- **Touch layout** (SolidCraft's `trigon/touch-layout`, on by default on iPad): controls at least
  40 points tall, larger dialog headers and footers, bigger checkboxes, sliders, scroll bars and
  resize grips in egui's own widgets, and the smallest text 1.5 points larger. The ribbon keeps its
  sizes (its buttons are already large). Toggle it in Preferences › Interface › Scale.
- **Icon:** `assets/icon.png` (app icon, opaque) and `assets/logo-128.png` (app bar, transparent),
  the glass trefoil, placed by its optical centre rather than its bounding box. The source's faint
  alpha speckle is cut away: only the trefoil's own region is kept.
- **Native app icons:** every `tg_*` icon in `apple/TrigonNative/App/Assets.xcassets/Icons` is Trigon's own,
  drawn by `apple/icons/trigon_icons.py` from shared parts (graphite and silver, no hue);
  `python3 apple/icons/trigon_icons.py --sheet out.html` writes a contact sheet to review them.
- **Interface icons:** `assets/icons/trigon/<id>.svg` are drawn instead of SolidCraft's icon of that
  id (and its aliases): bold line art with one blue accent, for reading at arm's length. So far the
  navigation bar and the Model and Sketch tabs' main tools. They use SolidCraft's icon format and
  paint roles (`assets/icons/ui/STYLE_GUIDE.md` there); a new file is picked up by the next build.

## Trigon documents and looks

Trigon has its own materials and renderer system. A `.trigon` document (`crates/trigon-studio`)
wraps the SolidCraft design, byte for byte, with Trigon's studio: materials (one physically
based model: plastics, rubber, metals, car paint with clearcoat, glass with refraction, emission,
and procedural textures that need no UVs), which body or face each is on, and scenes (lighting
preset, exposure, background, camera). A plain `.solidcraft` design opens as a document with no
looks yet. The built-in library starts with 14 materials. `crates/trigon-render` traces them
(glass with refraction, clearcoat, emission; procedural textures are next), a face's Trigon
material over its body's over SolidCraft's own looks, lit by the scene's preset: `studio`,
`softbox` (dark room, bright boxes: metals), `sunset`, `overcast` or `dark`. Opening and saving `.trigon` in the app is
next; `trigon-cli look` and `render` work with documents now.

## Command line and agents

`trigon-cli` (desktop builds) and its MCP shortcut `trigon-mcp`:

```sh
trigon-mcp [--in design.solidcraft|script.json] [--allow-path DIR]...   # design tools for agents, MCP on stdio
trigon-cli render design.solidcraft --out image.png [--samples 32]     # GPU path tracer, denoised
trigon-cli materials                                                    # Trigon's material library
trigon-cli look design.solidcraft --out look.trigon --body Body1=paint-red-car [--face Body1:3=glass-clear] [--lighting softbox]
trigon-cli render look.trigon --out image.png                           # with its materials
```

`trigon-mcp` serves SolidCraft's design tools (build, inspect, measure, screenshot, save,
export) under Trigon's name; files are limited to its scratch folder, the open design's folder
and `--allow-path` folders. `trigon-cli render` renders a design or script with Trigon's path
tracer (or `--preview` with the CPU renderer).

## Build

Needs Rust (`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`), Xcode and XcodeGen.

```sh
xcodegen --spec apple/project.yml          # writes apple/Trigon.xcodeproj
open apple/Trigon.xcodeproj                # Run: the Rust core builds first (scripts/build-rust.sh)
cargo run -p trigon                        # macOS window
```

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`.

## Not done yet

- Files: Open, Save and Export use the iPadOS document picker, starting in Files › On My iPad ›
  Trigon. Save picks a folder (SolidCraft saves atomically, which needs the folder) and writes
  the suggested name, numbered if taken; the picker's button reads "Open" there. A file opened
  from outside Trigon's folder can't be saved back in place (no folder access): use Save As.
- An "iPad" navigation preset in SolidCraft, so one-finger orbit doesn't depend on the chosen
  preset's middle-button mapping.
- Pencil pressure and tilt are not passed on yet (SolidCraft has no use for them). Predicted
  touches aren't used: a CAD stroke must not commit guessed points.
- Idle frames: the display link keeps ticking while nothing changes (the core skips the work).
- Only tested in the iOS Simulator so far, not on an iPad with a Pencil.
- The version on the app bar is still SolidCraft's, and the empty agent panel still talks about an
  agent "installed on this computer".
- SolidCraft's form checkboxes are drawn by its own widget and stay small in the touch layout.
