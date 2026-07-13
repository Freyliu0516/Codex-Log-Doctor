# Command reference

Global selectors are `--database`, `--codex-home`, and `--config`. An explicit database/home wins over environment and platform discovery.

- `status [--json]`: one read-only sample and findings.
- `diagnose [--json]`: automation-friendly status alias with stable exit codes.
- `watch [--samples N] [--plain]`: stateful sampling; `N=0` runs until interrupted.
- `report [--format json|markdown] [--output PATH] [--bundle PATH] [--age-recipient AGE_PUBLIC_KEY]`: sanitized report and optional bundle.
- `guard status`: detects the doctor-owned trigger.
- `guard enable --policy drop-trace|drop-trace-debug [--apply]`: plan or apply an exact-schema insert guard.
- `guard disable [--apply]`: plan or remove the doctor-owned guard.
- `maintenance checkpoint|compact [--apply]`: plan or run safe maintenance.
- `maintenance purge --before UNIX_TIMESTAMP [--batch-rows N] [--apply]`: deletes at most 5,000 rows per batch and sleeps between batches.
- `maintenance rollback --manifest PATH [--apply]`: verifies backup SHA-256 and SQLite health before atomic restore.
- `benchmark [--list] [--scenario B01|all]`: reproducible synthetic workloads.
- `service status|install|uninstall [--apply]`: per-user Task Scheduler, systemd-user, or LaunchAgent registration.
- `doctor`: validates configuration, discovery, read access, fingerprint support, and offline mode.

Exit codes: 0 healthy, 2 findings, 3 unsupported schema, 4 busy, 5 unsafe to modify, 6 invalid configuration, and 10 internal failure.
