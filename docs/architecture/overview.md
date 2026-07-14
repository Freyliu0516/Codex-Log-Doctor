# Architecture overview

Codex Log Doctor is intentionally narrower than a general SQLite administration platform. Its architecture supports three repository responsibilities: a safe user tool, auditable verification, and a separate upstream reference patch.

The runtime separates observation, interpretation, privacy, and mutation so a display or reporting path cannot silently gain write authority:

1. `doctor-os` samples filesystem metadata and per-process cumulative I/O, CPU, RSS, PID, start time, and executable identity hashes.
2. `doctor-sqlite` opens SQLite with an explicit read-only URI, `query_only`, a short busy timeout, a bounded cache, and `trusted_schema=OFF`. It reads schema structure and an allowlist of numeric/bounded metadata.
3. `doctor-core` computes monotonic deltas and treats a process restart or counter reset as a new baseline.
4. `doctor-policy` converts consecutive observation windows into stable finding codes, severity, confidence, evidence, and suggested actions.
5. `doctor-privacy` and `doctor-report` remove prohibited content keys, pseudonymize paths, scan serialized output, and optionally age-encrypt support bundles.
6. `doctor-maintenance` is the only crate with database mutation authority. It owns exact fingerprint gates, stopped-process checks, locks, SQLite backups, SHA-256 manifests, `quick_check`, atomic replacement, and rollback.
7. `doctor-cli`, `doctor-agent`, and `doctor-tui` orchestrate those capabilities without bypassing the lower-layer contracts.

The optional agent stores metadata-only compressed history only when explicitly enabled. Retention defaults to seven days and 50 MiB total. It has no automatic upload path.

The upstream patch does not link any Log Doctor crate and is not called by the runtime. See [`upstream/README.md`](../../upstream/README.md).

See also the [data flow](data-flow.md), [threat model](threat-model.md), and architecture decisions under `docs/adr/`.
