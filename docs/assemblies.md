# Multi-document assemblies

Save each part as a separate design. Keep the parent and its parts in the same project folder so the links can travel with it. Save the parent before placing parts to give relative paths a base.

## Place a design

1. In the parent, open **File → Assembly…** and enter X, Y and Z offsets in the parent’s length unit.
2. Select **Keep joints movable** for a mechanism whose internal joints you want to drive from the parent.
3. Choose **Choose Design…** and pick a saved `.trigon`, `.sc` or `.solidcraft` file. **File → Insert…** places a design at the origin with its joints fixed.
4. To place another instance, change the offsets and choose the same file. Check the bill of materials in the Assembly sheet. Use **Interference** to check the placements.

## Update or recover a link

Opening the parent keeps the geometry it saved. Reopen **Assembly…** to check source status. After editing and saving a part, use **Update** to refresh the linked definition and its instances together. Undo restores the previous geometry.

If the source moved or the system needs permission to read it, choose **Relink…** and pick the file again. Relinking affects every placement sharing that definition. A saved parent with embedded geometry can still be inspected while its source is missing. Keep the original part files when sharing the project so the recipient can edit and refresh them.

## Command example

Run these commands in the same parent session. Paths here are examples and offsets are in millimetres.

```json
[
  ["component.insert_design", {"path": "/project/plate.trigon", "structure": true, "reuse": true, "translate": [0, 0, 0]}],
  ["component.insert_design", {"path": "/project/plate.trigon", "structure": true, "reuse": true, "translate": [25, 0, 0]}],
  ["component.links", {}],
  ["assembly.bom", {}],
  ["inspect.interference", {"skip_within": "component"}]
]
```

Pass the `component` ID from a link to `component.update_links` or pass that ID and a new `path` to `component.relink`. The interference option compares separate placements and skips pairs inside each top-level placement. Omit it to inspect internal overlaps too.
