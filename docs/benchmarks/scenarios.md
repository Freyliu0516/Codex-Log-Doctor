# B01-B18 scenario catalogue

`codex-log-bench` runs deterministic synthetic workloads. No production Codex database or user content is required.

| ID | Scenario | Primary assertion |
|---|---|---|
| B01 | `idle-app-server-60m` | 3,600 deterministic idle windows produce no writes |
| B02 | `interactive-short-turns` | 100 bounded turns retain six metadata events each |
| B03 | `long-streaming-response` | 100,000 DEBUG deltas are filtered and terminal WARN persists |
| B04 | `websocket-frame-storm` | 100,000 websocket timing TRACE events do not reach SQLite |
| B05 | `sse-delta-storm` | 100,000 SSE TRACE events do not reach SQLite |
| B06 | `mcp-high-frequency` | reviewed `rmcp::service` INFO exception remains functional |
| B07 | `multi-process-4` | four synchronized writers retain all committed rows |
| B08 | `multi-process-16` | sixteen synchronized writers retain all committed rows |
| B09 | `queue-overflow` | a real `sync_channel(512)` accepts 512 and counts 99,488 `Full` results |
| B10 | `database-near-cap` | SQLite page cap refuses growth without database corruption |
| B11 | `wal-checkpoint-contention` | active-reader checkpoint contention remains observable and consistent |
| B12 | `restart-loop` | 100 open/write/flush/close cycles retain committed rows |
| B13 | `feedback-bundle` | reports redact identity/content and reject arbitrary bundle extras |
| B14 | `diagnostic-mode-expiry` | expired diagnostic mode returns to WARN without suppressing terminal WARN |
| B15 | `crash-during-flush` | uncommitted flush loss preserves the last committed database |
| B16 | `power-loss-simulation` | manifest-verified backup restores a deliberately corrupted active database |
| B17 | `unknown-schema` | structure is observable while mutation fails closed |
| B18 | `large-payload-redaction` | content, email, and absolute paths are removed from a payload over 1 MiB |

List or run scenarios:

```bash
codex-log-bench --list
codex-log-bench --scenario B09
codex-log-bench --scenario all
```

The upstream `codex-state` sink test remains authoritative for the actual Codex persistence filter. These synthetic scenarios complement it; they do not replace it.
