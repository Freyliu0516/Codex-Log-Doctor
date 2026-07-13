# Patch scope

## In scope

The reference patch changes exactly two Codex source files:

1. `codex-rs/state/src/log_db.rs`
   - changes the SQLite sink default from `LevelFilter::TRACE` to `LevelFilter::WARN`;
   - preserves the existing explicit target policies.
2. `codex-rs/state/src/log_db_filter_tests.rs`
   - asserts that TRACE, DEBUG, and default INFO events are not persisted;
   - asserts that the expected WARN row is persisted;
   - emits 100,000 TRACE plus 100,000 DEBUG stress events before flush.

## Out of scope

The patch does not:

- modify console filtering or redefine `RUST_LOG`;
- install a SQLite trigger;
- link or call Codex Log Doctor;
- change existing databases or historical rows;
- add event aggregation, new retention behavior, body caps, or diagnostic-mode configuration;
- produce or distribute a patched Codex binary.

Those topics are discussed in [`RFC.md`](RFC.md) and should be proposed as separate, reviewable changes.

## Review requirements

The patch must remain applicable to the base commit in `verification/codex-commit.txt`, pass the upstream `codex-state` test suite and targeted sink regression, and retain a portable patch SHA-256 in `verification/checksums.txt`.
