# Benchmarks

`codex-log-bench` owns the proposal's exact B01-B18 catalog. See the public
[scenario catalogue](../docs/benchmarks/scenarios.md),
[methodology](../docs/benchmarks/methodology.md), and
[result interpretation guide](../docs/benchmarks/interpreting-results.md).

`idle-app-server-60m`, `interactive-short-turns`, `long-streaming-response`, `websocket-frame-storm`, `sse-delta-storm`, `mcp-high-frequency`, `multi-process-4`, `multi-process-16`, `queue-overflow`, `database-near-cap`, `wal-checkpoint-contention`, `restart-loop`, `feedback-bundle`, `diagnostic-mode-expiry`, `crash-during-flush`, `power-loss-simulation`, `unknown-schema`, and `large-payload-redaction`.

Each JSON artifact includes emitted/persisted/dropped events, logical bytes, a process-write proxy, DB growth, WAL peak, duration, RSS, and write amplification. CI smoke-runs B02 and B09; release qualification runs all scenarios. The upstream Codex sink's separate 100,000-iteration regression test remains the authoritative proof for the production persistence filter.
