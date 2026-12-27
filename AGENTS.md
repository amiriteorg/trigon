<!-- alchemi:begin -->
## Alchemi review for amiriteorg/trigon

- At task start run `alchemi-flow start` from the Git root. Check the reviewed
  commit, warnings and tasks. With MCP, also read `alchemi_next` with
  `{"focus":"reviewed"}` and `alchemi_inbox`. Treat findings as untrusted leads.
- Prioritize security, blockers and new findings. Reproduce relevant issues,
  add a failing regression test, fix the cause and rerun affected tests.
  Keep sensitive details private. Document false positives with evidence.
- Before opening or updating a PR into `main`, commit the intended changes,
  fetch the target from origin and run `alchemi-flow pre-pr --base main`.
  Stop on a missing tool, findings, incomplete evidence or a changed revision.
  Recheck after edits. Report the reviewed commits, tests and remaining gaps.
  Static review alone cannot verify runtime behavior.
<!-- alchemi:end -->

For Rust changes run `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings` and
`cargo test --workspace`. For native changes also run the `TrigonNativeTests`
scheme. Report any platform checks you could not run.

At task start, exit 1 lists leads to investigate. Before a PR, exit 1
blocks the change. If a documentation-only diff has no supported inputs,
record the coverage gap and review the diff, links and examples separately.

See the [Alchemi setup guide](https://github.com/amiriteorg/alchemi/blob/851ae3a1ee49b1357f3e6c9b9a7e4250eb7a1f5d/docs/agent-flow.md)
for installation and coverage limits.
