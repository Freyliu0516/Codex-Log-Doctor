# Operations runbook

Start with `status`, then use `watch --samples 10` to confirm a sustained signal. File growth alone is not evidence of physical write activity. A warning begins above 256 KiB/s for three windows and critical above 2 MiB/s. TRACE estimated-byte dominance is informational at 25%, warning at 50%, and critical at 75%. Churn requires at least 100 inserted IDs, a ratio of 10, and three consecutive windows.

Before applying a guard or maintenance plan:

1. Stop every Codex desktop, CLI, and agent process.
2. Read the printed plan and refusal reasons.
3. Confirm backup free space (at least twice the database plus 16 MiB).
4. Re-run with `--apply`.
5. Preserve the generated `.manifest.json` beside its backup.

If a change is undesirable, stop Codex and use `maintenance rollback --manifest ... --apply`. Rollback verifies the recorded SHA-256 and `quick_check` before replacing the active database.

The guard is an offline emergency control, not the preferred long-term fix. It is allowed only on a registered schema and is intentionally owned under the `codex_log_doctor_` prefix. The upstream persistence patch should be preferred once available.

Detailed procedures: [guard](guard.md), [backup and restore](backup-restore.md), and [recovery](recovery.md).
