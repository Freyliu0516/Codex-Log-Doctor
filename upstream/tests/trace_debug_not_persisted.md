# TRACE/DEBUG persistence regression

The authoritative regression is an upstream `codex-state` test named:

```text
sqlite_sink_drops_low_level_opentelemetry_sdk_logs
```

It initializes the real state runtime and SQLite log layer with the production default filter, then emits:

- one TRACE, one DEBUG, and one INFO event that must be dropped by the WARN default;
- one websocket timing TRACE event covered by an explicit OFF target;
- 100,000 additional TRACE events;
- 100,000 additional DEBUG events;
- one WARN event that must remain queryable.

After flush, the query must return exactly the expected WARN row. Any unexpected persisted low-level row fails the test.

Run from the pinned Codex checkout's `codex-rs` directory:

```bash
cargo test -p codex-state sqlite_sink_drops_low_level_opentelemetry_sdk_logs --locked
```

The local recorded result is 1/1 PASS in approximately 0.17 seconds. The complete `codex-state` suite also passed. See [`../verification/results.md`](../verification/results.md).

Codex Log Doctor B03-B05 and B09 provide complementary workload evidence but do not replace this production-sink test.
