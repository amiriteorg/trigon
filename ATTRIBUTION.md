# Attribution

- **SolidCraft** (github.com/wckdboy/solidcraft, fork of tangency-labs/solidcraft; MIT OR
  Apache-2.0): the whole application. Trigon depends on it as pinned git dependencies.
- **egui-wgpu** (github.com/emilk/egui; MIT OR Apache-2.0): `crates/trigon/src/host.rs`'s frame
  path (texture and buffer upload, MSAA resolve, depth/stencil pass) follows its winit painter.
