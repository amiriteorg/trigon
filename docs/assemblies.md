# Multi-document assemblies

Save each part as a separate design. Keep the parent and its parts in the same project folder so the links can travel with it. Save the parent before placing parts to give relative paths a base.

## Place a design

1. In the parent, open **File → Assembly…** and enter X, Y and Z offsets in the parent’s length unit.
2. Select **Keep joints movable** for a mechanism whose internal joints you want to drive from the parent.
3. Choose **Choose Design…** and pick a saved `.trigon`, `.sc` or `.solidcraft` file. **File → Insert…** places a design at the origin with its joints fixed.
4. For another copy of a structured design, expand **Placements** and choose **Duplicate…** under the placement you want to copy.

## Duplicate a placement

Enter the X, Y and Z offsets in the displayed unit. The offsets start at the selected placement and follow its parent’s axes. For example, a plate at X = 40 mm copied with an X offset of −25 mm lands at X = 15 mm. At least one offset must be nonzero. On iPad, tap an axis to enter a signed distance. On Mac, use Tab to move between axes, Return to duplicate and Escape to cancel.

The copy shares the same linked design and uses its embedded geometry even when the file is offline. Undo removes just the copy. Check the quantity in **Bill of materials** and use **Check Between Components** to look for overlap. Updating the link refreshes both placements, so check again if the part grows.

## Move a placement

In **File → Assembly…**, expand **Placements** and choose **Move…** under the copy you want to reposition. Enter a signed offset along the parent’s X, Y or Z axis in the displayed unit. For example, entering −10 mm on X shifts a placement from X = 25 mm to X = 15 mm. The move works offline and leaves the source file untouched.

For a rotated part, choose **Placement axes** in the Rotate section to turn about its own X, Y or Z direction. **Parent axes** is the default. The rotation direction and offset direction are independent. Both use the orientation at the start of the edit. For example, after a quarter turn about parent Z, placement X points along parent Y. Choose placement X to tilt the part around that direction. Picking a sibling as the pivot moves the rotation axis through the sibling’s origin and leaves the sibling fixed.

To copy another part’s orientation, choose **Move → Rotate → Match orientation**. The menu lists siblings with a different orientation that can be reached by rotation. The selected part turns about its own origin, then applies any offset. With a zero offset it stays in place. This works from saved placements offline and adds no joint. Choose **Set angle** to return to the manual angle and pivot.

On iPad, tap an axis to enter its distance. On Mac, use Tab to switch axes, Return to move and Escape to cancel. Undo restores the previous position.

A grounded placement shows **Grounded**. To free it, open its context menu in the browser and choose **Unground**. If a joint returns a placement to its previous position, review the warning before trying another move. Use **Check Between Components** after moving a part and after refreshing its source. A wider replacement can close an earlier gap.

## Move until contact

Choose **Move…** on an ungrounded placement and turn on **Move until contact**. Enter the maximum offset along the parent’s axes. For example, with a plate 30 mm to the left, enter −100 mm on X and zero on Y and Z. The copy travels about 30 mm toward the plate. Set **Clearance** to 2 mm to leave a gap and travel about 28 mm instead. Distances use the displayed document unit.

The engine checks the volume swept by the moving solids along the whole path, including thin obstacles between the start and end. It stops on the clear side within 0.01 mm of the limit. The result gives the distance travelled and names the blocking body. If nothing stops the placement, it travels the full offset. Undo restores the previous position.

A part already touching another can slide along it or move away. Existing overlaps and unchecked pairs, including mesh bodies, do not stop the move. Review any warnings and use **Check All Bodies** to inspect the result. Unchecked pairs still need separate inspection.

## Change joints on one placement

In **File → Assembly…**, expand **Placements** under a linked design that keeps its component structure. Choose **Make Movable…** beside one copy to give it its own joints. Two arms can share a source and move independently. If the design has no joints, the placement stays rigid.

Making a placement movable reads the source again. Use **Check for Changes** and resolve any pending update or missing file first. **Make Rigid…** also works offline. It removes that placement’s local joints and returns it to the saved pose. Undo restores the previous mode.

## Replace one copy

When a structured design has multiple placements, expand **Placements** and choose **Replace This Placement…** under the copy you want to change. Select a different saved design. The copy keeps its position and starts rigid. Its previous internal joints and pose belong to the old design. Review joint warnings, check the bill of materials, and use Undo to restore the previous copy.

The other placements keep their original source. To change the source for every copy together, use **Relink…** beside the design instead.

## Edit a linked design on Mac

Choose **Open Source** beside a checked design in **File → Assembly…**. Trigon opens the resolved file as a separate document. Save edits there, return to the parent and use **Check for Changes**. The parent keeps its saved geometry until you update the link.

On iPad, open the source in Files. On either platform, the Assembly sheet reports when a file is missing, unreadable or blocked. Use **Relink…** to select a replacement or restore access.

## Update or recover a link

Opening the parent keeps the geometry it saved. In **File → Assembly…**, use **Check for Changes** after saving edits in another document. Checking leaves the parent geometry and undo history alone.

Use **Update** on one design to refresh all its instances. **Update Changed** refreshes the available designs marked **Update available** in one undo step. The count is the number of linked definitions, even if a part appears several times. Missing sources and sources whose status is unknown stay out of the batch.

To defer a change, turn off **Include in update** for that design. **Update Selected** applies the remaining changes together. The number on the button counts the selected designs. Skipped designs keep their saved geometry and remain pending, even after saving and reopening. Reopening the sheet selects all available changes again.

If a selected file cannot be read, Trigon keeps that design’s saved geometry and reports the failure alongside the successful updates. Check the warnings for joints that need attention. Undo restores the previous geometry for the whole batch.

If the source moved or the system needs permission to read it, choose **Relink…** and pick the file again. Relinking affects every placement sharing that definition. A saved parent with embedded geometry can still be inspected while its source is missing. Keep the original part files when sharing the project so the recipient can edit and refresh them.

## Keep a part when its source is missing

Choose **Make Local…** in **File → Assembly…** to stop receiving updates for all placements of one linked design. If an update is pending, review and apply it first. To continue receiving updates after a file moves, use **Relink…** instead.

Trigon copies feature history when possible. Missing or unreadable files leave the embedded geometry without source history. Structured subassemblies keep their components. Movable placements become rigid and return to the saved pose. Review the notices in the sheet, then close it and use Undo to restore the link if needed. The source file stays untouched.

## Refresh a nested assembly

Work from the part outward. For example, if a cell contains two copies of a bracket assembly, edit and save the plate first. Open the bracket assembly, update the plate and save the assembly. Then use **Check for Changes** and **Update** in the cell. Both brackets refresh together. Undo in the cell restores both previous placements without changing the saved bracket file.

The cell checks the saved bracket file. A change to the plate alone won’t mark the cell’s link as changed.

## Export a bill of materials

In **File → Assembly…**, choose a view under **Bill of materials**.

- **Flat** totals parts across the assembly.
- **Top level** lists direct placements, counting a subassembly as a unit.
- **All levels** lists the contents beneath each subassembly. Item numbers show the hierarchy. For example, two copies of assembly 1 with two plates each show four plates at item 1.1.

Rows normally show the placement count. For parts with a material quantity, the sheet shows the total in pieces or millimetres. **Mixed units** means one row combines lengths and pieces. **Invalid quantity** means a quantity could not be calculated. Check the source properties before ordering.

Turn on **Include suppressed parts** to count parts switched off in the source configuration. The setting applies to the selected view and its CSV, even when the source is offline. It leaves geometry and source files unchanged. Turn it off to return to the active configuration’s counts. Each time you open the sheet, it starts off.

If the sheet warns that a linked design may include suppressed parts, choose **Update** beside that design, even if its file is up to date. The saved rows remain available while the source is offline.

Choose **Export CSV…** to save that view. It reflects the geometry currently in the parent, including saved copies of parts with pending updates. Exporting leaves the links and undo history alone.

## Check for overlaps

In **File → Assembly…**, choose **Check Between Components** to skip pairs inside the same top-level placement. Choose **Check All Bodies** to include internal overlaps. The panel updates after edits. Use **Between components** to switch scope without reopening the sheet.

**Check incomplete** means that the panel cannot establish clearance. Valid overlaps still appear with outlines. Check the reported body or time limit and use **Try Again**. Mesh bodies are listed as unchecked because the engine can’t measure their solid overlap.

## Command example

Run these commands in the same parent session. Paths here are examples and offsets are in millimetres.

```json
[
  ["component.insert_design", {"path": "/project/plate.trigon", "structure": true, "reuse": true, "translate": [0, 0, 0]}],
  ["component.insert_design", {"path": "/project/plate.trigon", "structure": true, "reuse": true, "translate": [25, 0, 0]}],
  ["component.links", {}],
  ["assembly.bom", {"levels": "all", "path": "/project/build.csv"}],
  ["inspect.interference", {"skip_within": "component"}]
]
```

Pass the `component` ID from a link to `component.update_links` or pass that ID and a new `path` to `component.relink`. The interference option compares separate placements and skips pairs inside each top-level placement. Omit it to inspect internal overlaps too.

To update several definitions together, pass their IDs in a single call, for example `["component.update_links", {"components": [2, 6]}]`. Inspect `updated`, `unchanged`, `failed` and `warnings` in the reply. If no selected file can be read, the command returns an error.
