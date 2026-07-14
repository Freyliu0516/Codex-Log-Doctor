# Data flow

## Read-only diagnostic path

```text
Codex process counters ─┐
                       ├─> bounded observation ─> rate/policy evaluation
SQLite structure ──────┤                           │
DB/WAL file metadata ──┘                           v
                                            redaction/secret scan
                                                     │
                                                     v
                                            terminal/report/bundle
```

The collector does not select prompt, response, feedback, command, query, token, environment-value, or raw-payload columns. A report contains only allowlisted metadata after a final serialized-output scan.

## Mutation path

```text
requested operation
  -> deterministic plan
  -> exact schema fingerprint
  -> stopped-process and lock checks
  -> free-space check
  -> SQLite-consistent backup
  -> backup reopen + quick_check + SHA-256 manifest
  -> explicit --apply mutation
  -> schema/integrity verification
  -> completion result or common rollback state machine
```

Every failure before commit leaves the database unchanged or enters the same restoration path. Recovery artifacts are preserved when restoration itself cannot be completed safely.

## Evidence path

Test runners emit human-readable summaries and structured results. Verification documents bind those results to toolchain information, lockfile and artifact hashes, and source revisions when revisions exist. Null or missing bindings are reported as gaps; they are never substituted with a screenshot or narrative claim.
