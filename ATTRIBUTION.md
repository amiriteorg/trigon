# Attribution

- **SolidCraft** (github.com/tangency-labs/solidcraft; MIT OR Apache-2.0): Trigon's engine,
  github.com/amiriteorg/trigon-engine, is derived from it, and Trigon depends on that engine as
  pinned git dependencies.
- **egui-wgpu** (github.com/emilk/egui; MIT OR Apache-2.0): `crates/trigon/src/host.rs`'s frame
  path (texture and buffer upload, MSAA resolve, depth/stencil pass) follows its winit painter.
