# Guard operations

The guard is a reversible, schema-gated SQLite compatibility control for reducing retained TRACE or TRACE/DEBUG rows. It is not an upstream fix.

Start with a read-only status check:

```bash
codex-log-doctor status
codex-log-doctor guard status
```

Preview an enable plan:

```bash
codex-log-doctor guard enable --policy drop-trace
```

After reviewing the plan and stopping every Codex process using the database:

```bash
codex-log-doctor guard enable --policy drop-trace --apply
```

`drop-trace-debug` is also available, but it suppresses more diagnostic metadata and should be selected deliberately.

Only the exact project-owned trigger is treated as installed. An unknown `codex_log_doctor_`-prefixed trigger is a refusal condition rather than something the tool silently replaces or removes.

Disable follows the same preview/apply contract:

```bash
codex-log-doctor guard disable
codex-log-doctor guard disable --apply
```

Every applied change requires a supported exact schema, stopped Codex processes, an exclusive lock, sufficient disk space, a verified backup, and post-operation integrity checks. Preserve the backup and adjacent manifest until the result has been observed across a Codex restart.
