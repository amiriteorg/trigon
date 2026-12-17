# STEP import conformance

| Date | Trigon | Engine revision | Corpus | Open | Insert | Both |
| --- | --- | --- | --- | ---: | ---: | ---: |
| 2026-12-17 | Development | 1086efcd6c | Analytic v1 | 19/19 | 19/19 | 100% |
| 2026-12-17 | Development | cbafda1515 | Analytic v1 | 19/19 | 19/19 | 100% |

Run the native core's [integration test](../crates/trigon-core/tests/step_conformance.rs)
from the repository root. It prints one result per file and operation.

```sh
cargo test --locked -p trigon-core --test step_conformance -- --nocapture
```

The [TestFlight script](../scripts/testflight.sh) runs both tests before loading
signing settings. It stops on failure or a missing summary and saves the results
beside the archive in `step-conformance.log`.

A part passes when both Open and Insert produce closed solids with the expected
body and kernel face counts, relative volume error below 0.1%, and each bounding
box corner within 0.1% of the reference diagonal. The test checks the fixture
inventory against its expected measurements and fails on any regression.
Append a row per release with the shipped engine revision. The release floor
is 95% of all fixtures, including skips and errors in the denominator.

The [CC0 corpus](../crates/trigon-core/tests/step-conformance) covers units,
placements, repeated instances, small and distant geometry, analytic surfaces,
NURBS and perforated plates up to 900 holes. See [provenance](../ATTRIBUTION.md).
This measures the shared native core. Supplier assemblies, colours, PMI, the
Apple file pickers and downstream editing need separate coverage.

A separate failure test passes a truncated STEP file to both commands and
checks the existing design, undo and redo. It does not contribute to the pass rate.
