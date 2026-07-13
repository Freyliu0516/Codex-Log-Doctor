# Upstream reference implementation

Nothing in this directory is applied to an installed Codex binary by Codex Log Doctor. These files are maintained as an independently reviewable reference implementation for upstream discussion.

The user tool never patches, replaces, injects into, or rewrites an installed Codex executable. The patch in this directory is applied only by a developer to the exact source commit recorded in [`verification/codex-commit.txt`](verification/codex-commit.txt).

The current change is deliberately small:

- default the Codex SQLite persistence layer to WARN;
- keep a narrow reviewed target exception already present upstream;
- add an upstream-owned regression that emits 100,000 TRACE and 100,000 DEBUG events and verifies that only the expected WARN row persists.

It does not depend on any Codex Log Doctor crate. Broader classification, aggregation, body caps, queue policy, and maintenance changes remain separate RFC follow-ups.

Files:

- [`RFC.md`](RFC.md): proposed long-term persistence contract;
- [`PATCH_SCOPE.md`](PATCH_SCOPE.md): exact boundary of this reference change;
- [`patches/codex-persistent-log-filter.patch`](patches/codex-persistent-log-filter.patch): directly applicable patch;
- [`tests/trace_debug_not_persisted.md`](tests/trace_debug_not_persisted.md): regression purpose and expected outcome;
- [`verification/`](verification/): pinned source, toolchain, commands, results, and checksums.
