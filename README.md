# Codex Log Doctor

Codex Log Doctor is a local, content-blind safety tool for diagnosing and controlling Codex SQLite log churn.

It is an independent community project. It is not affiliated with, endorsed by, or supported by OpenAI.

This repository has three jobs:

1. **User tool:** inspect Codex logging, install or remove a verified SQLite guard, create consistent backups, and validate recovery.
2. **Auditable evidence:** publish test results, privacy checks, B01-B18 workload data, build inputs, and checksums.
3. **Upstream reference:** keep a small, independently reviewable Codex persistence patch under [`upstream/`](upstream/) without changing an installed Codex executable.

## Quick start

The main path is deliberately small:

```bash
codex-log-doctor status
codex-log-doctor guard enable --policy drop-trace
codex-log-doctor guard disable
```

`status` is read-only. Guard commands print a versioned plan unless `--apply` is supplied:

```bash
codex-log-doctor guard enable --policy drop-trace --apply
codex-log-doctor guard disable --apply
```

Never apply a plan until every Codex Desktop, CLI, app-server, and agent process using the database has stopped.

## Why this exists

A bounded SQLite database can still generate sustained physical writes while rows are inserted, written to WAL, indexed, pruned, checkpointed, and replaced. The main database file may stay the same size while process write counters, `MAX(id)`, and WAL activity continue increasing.

A trigger can reject selected rows, but applying one manually is risky: the schema may have changed, Codex may still own the database, an active WAL may be omitted from a copy, and the operation may not be reversible. Codex Log Doctor adds exact schema fingerprinting, process checks, a consistent SQLite backup, an explicit plan, a rollback manifest, and post-operation validation.

## Safety boundary

The default mode is read-only, offline, and non-telemetric. Unknown schemas remain structurally observable but cannot be modified.

Every mutation requires:

- an exact supported schema fingerprint;
- no active Codex owner process;
- a project operation lock and exclusive SQLite access;
- sufficient free space;
- a SQLite-consistent backup that reopens successfully;
- recorded SHA-256 and `PRAGMA quick_check` results;
- post-operation schema and integrity verification.

Guard and maintenance commands modify a Codex-owned SQLite database only after explicit `--apply`. They are reversible compatibility controls, not a replacement for an upstream fix and not a guarantee about SSD lifetime.

See the [guard guide](docs/operations/guard.md), [backup and restore guide](docs/operations/backup-restore.md), and [recovery guide](docs/operations/recovery.md).

## Privacy boundary

The tool may read structural and numeric metadata such as schema definitions, table and column names, row IDs, timestamps, log levels, bounded targets, content-length estimates, database/WAL sizes, and process I/O counters.

By default it does not read prompt text, model replies, feedback bodies, command text, query text, tokens, authentication data, environment-variable values, or raw payloads. Potentially identifying report values are bounded, normalized, hashed, or redacted.

See [PRIVACY.md](PRIVACY.md), the [privacy contract](docs/privacy/contract.md), and [field classification](docs/privacy/field-classification.md).

## Installation

No public, signed v1.0.0 release has been published yet. Until a release is linked from this repository, build from the checked-out source and do not rely on third-party binaries of unknown origin.

Rust 1.95.0 is pinned in `rust-toolchain.toml`:

```bash
cargo build --workspace --release --locked
```

The resulting executables are:

- `codex-log-doctor`: status, plans, guard operations, reports, backup, restore, and maintenance;
- `codex-log-agent`: optional local metadata sampling and notifications;
- `codex-log-bench`: reproducible B01-B18 workload runner.

Windows GNU builds also require a complete MinGW toolchain because bundled SQLite and zstd contain C code. The intended public Windows release target is MSVC.

## Verification summary

The current local v1.0.0 snapshot records:

- upstream `codex-state` suites: 151 + 3 + 1 PASS;
- persistence regression: 100,000 TRACE plus 100,000 DEBUG iterations, zero unexpected rows, expected WARN retained;
- workspace formatting, Clippy, tests, and release build: PASS;
- B01-B18: 18/18 PASS;
- privacy E2E: source database hash unchanged and zero content-canary matches in reports and bundles;
- `cargo audit` and `cargo deny`: PASS with documented `RUSTSEC-2026-0173` maintenance exception;
- independent Codex CLI v0.144.3 read-only review: P0/P1/P2 all zero, verdict PASS.

These are strong local results, but they are not yet public release proof: the source is not bound to a published commit/tag and no signed release, SBOM, provenance statement, or immutable CI URL exists yet.

See the complete [v1.0.0 verification report](docs/verification/v1.0.0.md), [structured result](docs/verification/v1.0.0.json), and [B01-B18 catalogue](docs/benchmarks/scenarios.md).

## Upstream reference

The [`upstream/`](upstream/) directory contains a small reference change that moves default SQLite persistence from TRACE to WARN and adds an upstream sink regression test. Nothing there is applied by Codex Log Doctor to an installed Codex binary.

See the [upstream boundary](upstream/README.md), [RFC](upstream/RFC.md), [patch scope](upstream/PATCH_SCOPE.md), and [verification record](upstream/verification/results.md).

## Documentation

- [Command reference](docs/commands/reference.md)
- [Operations runbook](docs/operations/runbook.md)
- [Privacy contract](docs/privacy/contract.md)
- [Architecture and data flow](docs/architecture/overview.md)
- [Threat model](docs/architecture/threat-model.md)
- [Compatibility and supported schemas](docs/compatibility/supported-versions.md)
- [Sanitized report example](docs/examples/sanitized-report.md)
- [Known limitations](docs/limitations.md)
- [Support policy](SUPPORT.md)
- [Security policy](SECURITY.md)

## Contributing

Use synthetic or fully sanitized fixtures only. Never commit a real Codex database, WAL/SHM file, session JSONL, prompt, feedback body, credential, or unredacted crash bundle. Read [CONTRIBUTING.md](CONTRIBUTING.md) before submitting a change.

## License

Licensed under either the Apache License, Version 2.0, or the MIT License, at your option.

Codex and OpenAI are trademarks of their respective owners.
