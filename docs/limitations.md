# Known limitations

- Process-level physical write counters may include non-log Codex activity.
- WAL size can remain stable while existing pages continue to be rewritten.
- A SQLite trigger prevents selected rows from being retained but does not eliminate upstream event creation, formatting, queueing, transactions, or statement execution.
- Compact and rollback operations temporarily require additional free disk space.
- Codex Desktop may embed a different Codex build from the shell CLI.
- A Codex update can replace the database, change its schema, or remove a project-installed trigger.
- Unknown fingerprints are never modified, even when their columns appear compatible.
- Windows and macOS cannot provide the same process/file attribution detail as Linux `/proc` in every environment.
- Filesystem and storage-controller behavior can weaken assumptions around power-loss durability.
- Benchmark timing, RSS, and write-amplification values are host-specific functional evidence, not universal performance targets.
- The project cannot estimate remaining SSD life, device-level NAND writes, or health impact.
- The current verification snapshot is bound to an exact source commit, but it is not yet a signed release and has no SBOM, provenance statement, upstream patch commit, or immutable CI run.
