# Recovery

If an applied operation reports failure, stop all Codex processes and do not delete `.pre-*`, `.rollback`, backup, manifest, WAL, or SHM artifacts.

Collect only filenames, sizes, hashes, finding codes, and the sanitized error output. Never upload the database files themselves.

Recommended order:

1. record the active database, backup, manifest, and recovery-artifact paths;
2. hash each file without opening content columns;
3. preserve a filesystem-level copy in a private location;
4. run a rollback preview with the original manifest;
5. confirm the selected database path and refusal reasons;
6. apply only after every Codex process is stopped;
7. run `status` and verify SQLite health before restarting normal use.

If rollback refuses a hash, fingerprint, or `quick_check`, do not override the check. Preserve the files and request private support with a manually reviewed, content-blind report.

Power-loss and partial-replacement behavior is covered by B15 and B16 plus phase-interruption tests in `doctor-maintenance`. See the [verification report](../verification/v1.0.0.md).
