# Security policy

## Private reporting

Do not report a security or privacy vulnerability in a public issue. Use GitHub private vulnerability reporting for this repository when available. If that channel is unavailable, contact the repository maintainers privately through the repository owner's security contact before disclosing details.

Include the affected version, platform, minimal reproduction, potential impact, and whether database integrity or content confidentiality is involved. Do not include real user content or credentials even in the initial report.

## Never publish

Do not upload or paste:

- `logs_*.sqlite`, `logs_*.sqlite-wal`, or `logs_*.sqlite-shm`;
- session JSONL or transcript files;
- prompt, model response, feedback, command, or query bodies;
- raw diagnostic or tracing payloads;
- API keys, tokens, cookies, private keys, database URLs, or environment dumps;
- unredacted support or crash bundles;
- real usernames, home paths, repository names, or customer/project names.

Use synthetic fixtures or manually reviewed content-blind reports instead.

## Database-changing operations

The following operations can modify a Codex-owned SQLite database when `--apply` is explicitly supplied:

- `guard enable` and `guard disable`;
- `maintenance checkpoint`;
- `maintenance compact`;
- `maintenance purge`;
- `maintenance rollback`.

The implementation refuses mutation for unsupported schemas, active Codex processes, lock contention, failed backups, insufficient disk space, failed hashes, or failed SQLite integrity checks. A verified backup and manifest are required before destructive replacement or rollback paths.

No safety mechanism can protect against every operating-system, hardware, administrator, or filesystem failure. Preserve backups independently before maintenance.

## Scope limits

The project reports process-level write activity and SQLite workload behavior. It does not provide an SSD lifetime guarantee, device-level NAND attribution, or a promise that all process writes came from a single database file.

## Supply-chain exception

`RUSTSEC-2026-0173` applies to `proc-macro-error2`, a build-time-only transitive dependency used by age 0.12 localization macros. The advisory describes maintenance status rather than a reported runtime vulnerability. The exception is explicit in `deny.toml` and must be removed when the dependency chain migrates.
