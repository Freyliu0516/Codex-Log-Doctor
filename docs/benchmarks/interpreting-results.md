# Interpreting benchmark results

A scenario passes only when its functional assertions and observed persisted-row count both match expectations.

High dropped counts are expected in filtering and backpressure scenarios. For example, B04/B05 intentionally drop every low-level event, while B09 intentionally fills a 512-entry queue and reports 99,488 rejected sends. A green PASS means the intended policy held, not that every emitted event was persisted.

Write amplification is calculated from the process-write proxy divided by logical persisted payload bytes. Small persisted payloads can produce a numerically large ratio because SQLite writes whole pages; B10 is the clearest example. Do not equate this metric with device-level NAND write amplification or SSD wear.

Peak WAL size is not total physical I/O. WAL pages may be rewritten while the filename size remains stable. Likewise, process counters can include non-log activity. Interpret multiple signals together: emitted/persisted rows, `MAX(id)`, database growth, WAL state, process writes, and scenario assertions.

Compare runs only when source revisions, lockfile, toolchain, build profile, operating system, architecture, and command line are fixed. See the [verification report](../verification/v1.0.0.md) for the current local sample.
