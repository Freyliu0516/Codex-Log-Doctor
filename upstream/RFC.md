# RFC: bounded and policy-driven SQLite log persistence in Codex

## Problem

The tracing subscriber and SQLite sink are separate policy boundaries. Environment filters applied to a console layer do not necessarily constrain the SQLite layer. A default TRACE persistence filter can therefore turn high-frequency SDK/timing events into continuous inserts, retention deletes, WAL growth, and physical writes even when the visible log level is WARN.

## Proposed contract

1. The SQLite persistence layer defaults to WARN before formatting or queueing an event.
2. A small reviewed target allowlist may retain INFO for user-visible feedback diagnostics. No target defaults to TRACE/DEBUG.
3. Events are classified as operational, feedback, timing, protocol payload, or unknown. Payload-bearing classes default to metadata-only persistence.
4. Per-event body and field caps are enforced before allocation. Oversized fields record length, hash, and truncation state, not the removed content.
5. Repeated low-value events aggregate into `(minute, level, target, event_name, count, estimated_bytes)` records rather than individual rows.
6. The SQLite writer owns bounded queues, batched inserts, documented retention, WAL checkpoint policy, and maintenance observability. Retention deletes do not run once per inserted event.
7. Configuration is versioned and exposes the effective persistence policy in diagnostics. `RUST_LOG` is not described as controlling SQLite unless it actually feeds this layer.

## Compatibility and rollout

Ship WARN as the default, with an explicit temporary `CODEX_SQLITE_LOG=trace` escape hatch. Emit one startup INFO record describing the effective policy. Compare existing and proposed sinks under the benchmark below, then remove the escape hatch after two stable releases.

## Acceptance

- 100,000 TRACE/DEBUG SDK events produce zero `logs` rows under the default policy.
- WARN/ERROR and reviewed feedback events persist and remain queryable.
- The hot-path filter runs before body formatting and queue allocation.
- No single persisted body exceeds its cap; aggregate counters are monotonic.
- A 30-minute stress run has bounded WAL and queue memory, and retention maintenance is independent of event rate.
- Migration and rollback do not require reading or rewriting historical bodies.

The reference patch changes the highest-impact default and adds a regression test. Content classification, aggregation, and maintenance decoupling should land as separately reviewable follow-ups rather than one high-risk change.
