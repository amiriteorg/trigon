<img src="assets/icon.png" width="96" height="96" alt="">

# Trigon

[SolidCraft](https://github.com/wckdboy/solidcraft)'s parametric CAD (sketches, constraint solver,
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
   │
   ▼
SolidCraft (solidcraft-engine, solidcraft-ui-egui), pinned by commit in Cargo.toml
```

On the Mac, `cargo run -p trigon` opens SolidCraft in an eframe window (`src/desktop.rs`). The iPad
app also runs on Apple silicon Macs as a "Designed for iPad" app.

## Apple Pencil and touch

- **Every Pencil sample**: coalesced touches (240 Hz) go to SolidCraft, not one per frame.
- **Hover** (M2 iPad Pro and later): the tip hovering above the glass moves SolidCraft's pointer,
  so you get pre-selection highlights and snap previews before you touch down.
- **Double tap / squeeze** follow the system setting: "switch to previous" sends Esc (finish or
  cancel the current tool), the palette actions open SolidCraft's command palette at the tip.
- **Only Draw with Apple Pencil** (system setting) on: fingers navigate (one finger orbits, two pan,
  pinch zooms) and only the Pencil picks and sketches. Off: a finger picks as well.
- Trackpad and mouse: iPadOS pointer with hover and scrolling. Hardware keyboard: SolidCraft's
  shortcuts; the software keyboard shows only while a text field is being edited.
- A tap is split across frames (hover, press, release) because SolidCraft picks what was hovered
  the frame before, the way a mouse always hovers first.

## Build

Needs Rust (`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`), Xcode and XcodeGen.

```sh
xcodegen --spec apple/project.yml          # writes apple/Trigon.xcodeproj
open apple/Trigon.xcodeproj                # Run: the Rust core builds first (scripts/build-rust.sh)
cargo run -p trigon                        # macOS window
```

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`.

## Not done yet

- Files: no document picker or Files-app integration yet, so SolidCraft's Open, Save and Export
  dialogs don't work on iPad. Next: `UIDocumentPickerViewController` / a SwiftUI `DocumentGroup`
  behind SolidCraft's `Services`.
- Preferences aren't saved between launches on iPad (the desktop eframe window saves them).
- An "iPad" navigation preset in SolidCraft, so one-finger orbit doesn't depend on the chosen
  preset's middle-button mapping.
- Pencil pressure and tilt are not passed on yet (SolidCraft has no use for them). Predicted
  touches aren't used: a CAD stroke must not commit guessed points.
- Idle frames: the display link keeps ticking while nothing changes (the core skips the work).
- Only tested in the iOS Simulator so far, not on an iPad with a Pencil.
