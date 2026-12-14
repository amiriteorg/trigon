# Examples

Open these in Trigon to try its tools (on iPad: Files › On My iPad › Trigon; on the Mac: double-click).

- **Planetary Gearbox.trigon**: 13 bodies (housing, sun, three planets, carrier, output shaft,
  six bolts), about 60 features and 16 sketches, with materials. Try selecting bodies, faces and
  edges (the Browser, the filter bar, double tap), the view cube, scrubbing the history marker,
  Render and Drawing. Rebuilt with:
  `python3 site/models/planetary.py > p.json && trigon-cli look p.json --out "Planetary Gearbox.trigon" --body Housing=aluminium-bead-blasted ...`
- **Speaker.trigon**: one body built from a sketch, extrusions, fillets and a hole pattern: a
  short history to scrub, roll back and edit.
