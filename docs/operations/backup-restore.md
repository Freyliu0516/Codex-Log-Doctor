# Backup and restore

Mutating operations create a SQLite-consistent backup through the SQLite backup API. Copying only the main database file while WAL mode is active is not an equivalent backup procedure.

The backup workflow:

1. creates the destination in the configured backup directory;
2. copies a consistent database image through SQLite;
3. flushes the destination file;
4. reopens it read-only;
5. requires `PRAGMA quick_check` to return `ok`;
6. records source fingerprint, source size, destination path, SHA-256, operation, tool version, and timestamp in an adjacent `.manifest.json`.

Keep the backup and manifest together. Do not edit either one.

To preview a rollback:

```bash
codex-log-doctor maintenance rollback --manifest PATH/TO/BACKUP.manifest.json
```

After stopping Codex and reviewing the plan:

```bash
codex-log-doctor maintenance rollback --manifest PATH/TO/BACKUP.manifest.json --apply
```

Rollback verifies the manifest version, recorded successful `quick_check`, backup SHA-256, backup health, exact schema fingerprint, and free space. It then stages and re-verifies a copy beside the active database before replacement.

The replacement transaction quarantines matching WAL/SHM sidecars, displaces the original main database, installs the staged replacement, and verifies it before commit. Any early error invokes the same restoration state machine; unrecoverable artifacts are retained for manual recovery rather than deleted.
