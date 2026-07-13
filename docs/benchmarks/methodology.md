# Benchmark methodology

Each B01-B18 run creates an isolated temporary SQLite database from synthetic schema and public canary data. Scenarios exercise real SQLite transactions, WAL behavior, bounded channels, process concurrency, backup/restore code, and redaction paths where applicable.

Each JSON result records:

- emitted, persisted, and dropped events;
- logical emitted and persisted payload bytes;
- a process-write byte proxy;
- main database growth and peak WAL bytes;
- elapsed/CPU time and peak RSS;
- write amplification relative to logical persisted payload;
- row counts, schema support state, and scenario-specific assertions.

Runs are functional evidence first. Timing and RSS from a single host are not cross-machine performance promises. Release qualification should record exact source commits, Rust version, lockfile hash, OS, architecture, build profile, start/end timestamps, command lines, artifact hashes, and runner identity.

B01 compresses 3,600 deterministic one-second windows into a fast simulation; it does not sleep for an hour. B09 issues 100,000 actual non-consuming `try_send` operations against `sync_channel(512)`. Fault scenarios use real uncommitted transactions, deliberate corruption, and verified restore paths.

Release CI should retain JSONL output and sanitized command logs, not screenshots alone.
