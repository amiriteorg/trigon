# Engine maintenance decision log

## Suppressed parts in BOM exports

Compared `assembly.bom` with [SolidCraft main at 1bf89ae004](https://github.com/tangency-labs/solidcraft/tree/1bf89ae00496ccb4fde221ae1ea22eb911a5d820).
Both versions support `show_suppressed_parts`. The native sheet passes
the same option to the list and the CSV exporter. Run
`cargo test --locked -p trigon-core --test assemblies offline_bom_retains_suppressed`
to check both outputs with the source offline.

## Move until contact

[Engine PR #7](https://github.com/amiriteorg/trigon-engine/pull/7) merged into
`feat/host-document-links` at `ae766220c22dd187497c1fc5078cbdf7583b89ef`.
Its tree matches the reviewed revision `2efa6762061bd8c820f1b9bbfb500d1239f216be`.

The compatible engine adapts [SolidCraft #32342](https://github.com/tangency-labs/solidcraft/commit/65fa6396459553c0881bd19158fcace5aaec32c2),
including its swept-volume and exact-face distance revisions. Trigon
sends the maximum translation and the requested clearance to
`occurrence.move`. The native sheet checks all candidate solids.
The engine also accepts a narrower `until_contact.against` list.
Run `cargo test --locked -p trigon-core --test assemblies linked_copy_stops`
to verify that two copies of one offline file can stop against each other
and retain their positions after undo, redo and reopening.

## 2026-12-19 · Move linked placements

Compared the pinned engine’s `move_occurrence` with
[SolidCraft main at a04dce878a](https://github.com/tangency-labs/solidcraft/tree/a04dce878a240584f248ca927836ca20060cd85b).
The relative translation path matches. Trigon uses an occurrence ID and
parent-axis offsets, preserving grounding and the engine’s joint checks.
Run
`cargo test --locked -p trigon-core --test assemblies moving_one_linked_copy`
to check the offline move, overlap, undo, redo and source refresh.

## 2026-12-19 · Compare linked placements with SolidCraft

Reviewed [SolidCraft main at 2e34587e1c](https://github.com/tangency-labs/solidcraft/tree/2e34587e1c246dbce92b509ae07a7022344798c8).
The implementation of `occurrence.copy` matches Trigon’s compatible pin.
Trigon’s Assembly sheet passes the selected occurrence ID and a relative
translation. Run `cargo test --locked -p trigon-core --test assemblies` to
check offline copying, shared updates, BOM quantity and interference.

For the next engine update, compare changes since this revision in
`crates/engine/src/cmd/component*.rs` and `crates/doc/src/bom*` against
the compatible branch.

## Linked bills of materials

The previous engine pin was `a679f896abc8ed52777cf79c2fbaec954e370524`
on `feat/host-document-links`. Its tree matches the reviewed revision
`39f0a50401d1f2c9139eb4b9a12b7b5e2e4d6557`.

[Engine PR #6](https://github.com/amiriteorg/trigon-engine/pull/6) adapts
[linked suppression](https://github.com/tangency-labs/solidcraft/commit/0ac954702a)
and [source quantities and part numbers](https://github.com/tangency-labs/solidcraft/commit/08570043ef).
Trigon keeps source refresh explicit. An older structured link without a
suppression record can still open offline. Its BOM warns when affected
parts appear. Choose **Update** beside that design even if the source
file has not changed. A recorded empty set needs no such refresh.

Run `cargo test --locked -p trigon-core --test assemblies offline_bom`.
Both tests remove the source before reopening the parent. The cable
must remain CAB-500 at 1,050 mm even when the parent defines a different
span. PN-040 must appear only when suppressed parts are requested.

## 2026-12-19 · Adopt the geometry repairs

The previous pin was
`4e3f311c69e7dbbd167909d3d47bd1f7e880b7d9`, the merge of
[engine PR #4](https://github.com/amiriteorg/trigon-engine/pull/4) into
`feat/host-document-links`. Its tree matches the reviewed revision
`3e42f7b0eff187d283c1ac77bc12030e535f605e`.

The five former workspace failures passed on the rebuilt engine. They cover
the crossed-cylinder shell in the naming corpus, the crossed-vane union,
a shared-edge loft and two sequential fillet cases. The separate fillet rig
reported 255 passes and 16 known failures. All 3,384 cases in the five
affected SolidCore comparison units matched the previous pin.

Verify the pin with `cargo test --locked -p trigon-core --lib --test assemblies --test step_conformance`.

## 2026-12-18 · Adopt the compatible engine merge

All nine direct engine dependencies use
`2d9893c61c128a94085630bbf05d8c3c68a6767b`, the merge of
[engine PR #3](https://github.com/amiriteorg/trigon-engine/pull/3) into
`feat/host-document-links`. Its tree matches the reviewed revision
`7af0e827b24d5e09a806d4af143ce1e8721e8f0e`. Trigon remains on SolidCraft 0.63.

The merge includes the G2 corner fixes, folded STEP rim recovery and a
primitive placement fix that preserves a picked point when focus advances to
Target Bodies. The plugin runtime now requires Wasmtime 48.0.12 to address
RUSTSEC-2026-0691 through RUSTSEC-2026-0693.

Verify the pin with `cargo test --locked -p trigon-core --lib --test assemblies --test step_conformance`.

## 2026-12-18 · Verify assembly motion, drawings and full turns

Trigon pins all nine dependencies to `8576cbd43d06e4e44ea5e0525c8c0dc34893739c`
on the SolidCraft 0.63 line. This revision rejects interference queries when
a body’s exact bounds cannot be computed. Previously a cancelled bounds
calculation could silently eliminate an overlapping pair.

Motion traces now follow a directed graph of placements, joints and links.
A grounded placement stops traversal into unrelated mechanisms. The same
revision splits projected cylinder rims at silhouette tangencies and reports
the face limit when an oversized round reaches an exposed end wall, allowing
the taper fit to close at the tip.

The Truck patch on engine main changes sweep and seam code that SolidCore
doesn’t use. The compatible branch replays the original macOS command
sequences for seeds 36 and 71 and checks the full-turn bounds, analytic
volume, final validity, join volume and SolidCore topology. Run these checks
from the engine checkout with the following command.

```sh
cargo test --profile ci --locked -p solidcraft-engine --lib --test integration -- cancelled_bounds_cannot full_turn_filleted full_turn_drilled \
  motion_trace_stops_at_ground a_trace_at_the_end a_cylinders_sides fillet_fit_taper
```

## 2026-12-17 · Pin the host document branch

Trigon’s nine direct engine dependencies use `cbafda15159f473ee31514ae58f62fdb2fcf25e5`
from `feat/host-document-links` (SolidCraft 0.63). This advances the previous
`3aa5c2072a` pin while retaining support for linked Trigon documents.
The engine’s `main` at `a22465f345` is a separate 0.20 line. It lacks
`solidcraft-engine-app`, `solidcraft-mcp-server` and `cad-values`. The full-turn
fix on that line targets a different kernel and is outside this pin.

## 2026-12-17 · Separate the Pages repair from history migration

The engine has two diverging tips. GitHub served an untruncated recursive tree
for `main` on this date. Count files with `git ls-tree -r REV | wc -l`. API
entries also include directories.

| Engine ref | Revision | Files | Sum of blob bytes | Packed tip blobs without screenshot GIFs and MP4s |
| --- | --- | ---: | ---: | ---: |
| main | bf0f6d64e6 | 2,328 | 96,927,796 | 22,858,558 |
| trigon/upstream-2026-12-13 | 1086efcd6c | 19,260 | 694,770,192 | 246,008,015 |

The second row records the upstream base of the host document branch.
The last column is a local estimate, excluding commits and trees. Reproduce in a
full engine checkout for each revision with the following pipeline.

```sh
git ls-tree -r "$rev" |
  awk '!/docs\/screenshots\/.*\.(mp4|gif)$/ {print $3}' |
  git pack-objects --stdout --no-reuse-delta | wc -c
```

Even a history-free copy of the pinned branch exceeded the 150 MB target in this
measurement. Removing all blobs above 1 MB would lose Rust source, translations,
fixture data and licences. The action matrix baseline is a reviewed regression
oracle. Recreating it from the candidate code would erase the comparison.

## Local preparation

The local engine branch `chore/source-assets` at `b2a2cb9235` contains 2,326
files totaling 54,505,951 blob bytes. Four recordings were replaced with
byte-verified links to their original publisher. Packaging now compiles the
macOS catalog with Xcode 26 or verifies a pinned download on older Xcode.
The two additions to CI and one packaging script account for the remaining
file-count change. The font and its OFL licence moved without content changes.

The original 2,328-file requirement applies to the unmodified main snapshot.
Compare the approved post-cleanup tree with its rewritten counterpart before
publishing. Neither the local size change nor the recursive GitHub API results
for both original branches establish the size of a new clone.

## Migration gates

1. Confirm a green Pages build including the release web app's offline update
   test. Keep deployment conditional on site configuration. Review each PR
   with Alchemi.
2. Inventory both tips and compare media against immutable hosted copies.
   Preserve provenance, licences, source and test inputs. Record intentional
   path changes separately from the history rewrite.
3. Before any shared rewrite, obtain owner approval for both refs and the
   exception to the engine's main-branch rule. Keep the annotated
   `archive/pre-history-rewrite` tag and both old tips in a separate verified
   archive. A tag on the live remote keeps the old objects reachable.
4. Rehearse git-filter-repo on an isolated mirror. Compare complete trees to
   the approved post-relocation tips, including modes and blob IDs. Require
   identical file counts across the rewrite itself. Measure a fresh full clone
   with no local alternates or shallow history, including both branches. Keep
   the 150 MB gate open until it passes.
5. Map the pinned branch via the commit map. Update every engine revision
   together and refresh Cargo.lock. Test locked Rust builds, both Apple hosts
   and the STEP corpus against the rewritten pin before switching consumers.
   Verify the recursive tree API for each new tip and retain the rollback map.

No shared rewrite or pin change has been approved by this entry.
