# Examples

Open these in Trigon to try its tools (on iPad: Files › On My iPad › Trigon; on the Mac: double-click).

- **Planetary Gearbox.trigon**: 13 bodies (housing, sun, three planets, carrier, output shaft,
  six bolts), about 60 features and 16 sketches, with materials. Try selecting bodies, faces and
  edges (the Browser, the filter bar, double tap), the view cube, scrubbing the history marker,
  Render and Drawing. Rebuilt with:
  `python3 site/models/planetary.py > p.json && trigon-cli look p.json --out "Planetary Gearbox.trigon" --body Housing=aluminium-bead-blasted ...`
- **Speaker.trigon**: one body built from a sketch, extrusions, fillets and a hole pattern: a
  short history to scrub, roll back and edit.

## Fixture practice projects

On iPad, open **Files → On My iPad → Trigon → Examples**. On Mac, use **File → Open Example**.
Keep the four files together. For experiments, copy the folder first so you can return to the originals.

| Document | What to try | What to check |
| --- | --- | --- |
| [Fixture Plate](Fixture%20Plate.trigon) | Edit the mounting sketch and inspect its closed regions. | The 100 × 60 × 6 mm plate has a 30 mm central opening and four 8.4 mm mounting holes. |
| [Fixture Spacer](Fixture%20Spacer.trigon) | Select the annular profile and inspect the extrusion. | The sleeve is 12 mm tall with a 16 mm outside diameter and an 8.4 mm bore. |
| [Fixture Pin](Fixture%20Pin.trigon) | Step back before the socket cut, then return to the end of the history. | The 8 mm shaft and 14 mm head form one body. The hexagonal recess is 2 mm deep. |
| [Fixture Assembly](Fixture%20Assembly.trigon) | Inspect the bill of materials, move one pin, then undo. | Three source documents supply nine placements. The four pins and four spacers share their respective sources. |

**Try a source update.** Shorten the spacer extrusion in your copy, save the spacer, then use Update Links in the assembly. All four sleeves should shorten together. Undo the update in the assembly. The edited source remains saved.

**Try working offline.** Copy just the assembly to another folder and open it. Check the cached model and parts list. Copy the three source documents beside it, reopen, then check links again.

To rebuild the set, run `cargo run --locked -p trigon-core --example fixture -- /path/to/new-folder` with a directory that does not exist yet. The generator stores relative filenames. Run `cargo test --locked -p trigon-core --test projects` to verify the documents in this repository.
