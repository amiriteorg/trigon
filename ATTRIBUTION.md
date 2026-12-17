# Attribution

- **SolidCraft** (github.com/tangency-labs/solidcraft; MIT OR Apache-2.0): Trigon's engine,
  github.com/amiriteorg/trigon-engine, is derived from it, and Trigon depends on that engine as
  pinned git dependencies.
- **egui-wgpu** (github.com/emilk/egui; MIT OR Apache-2.0): `crates/trigon/src/host.rs`'s frame
  path (texture and buffer upload, MSAA resolve, depth/stencil pass) follows its winit painter.
- **STEP conformance** ([dan335/step-conformance](https://github.com/dan335/step-conformance/tree/96f30bb/corpus/generated),
  CC0 1.0). The analytic STEP parts under `crates/trigon-core/tests/step-conformance` come
  from the engine's fixture set plus [plate_900_holes and torus_ring](https://github.com/dan335/step-conformance/tree/3f6d18bc32aa636210e1fd6b1081dfe1ebe3e869/corpus/generated).
  Reference measurements follow the generator profiles and the SolidCraft
  [kernel tests](https://github.com/amiriteorg/trigon-engine/blob/1086efcd6c9f37911810d3b3c0b6f3610cfb98f9/crates/kernel-solidcore/src/step_in/tests.rs)
  (MIT OR Apache-2.0).
