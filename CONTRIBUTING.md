# Contributing

Keep changes aligned with the repository's three purposes: the focused user tool, auditable verification evidence, or the independently reviewable upstream reference.

Use synthetic or fully sanitized databases only. New collectors and report fields require a content canary and a field-classification update. Never commit real Codex databases, WAL/SHM files, session JSONL, raw payloads, user paths, credentials, or fixtures containing real project names.

Any mutation requires a versioned plan, exact schema gate, stopped-process check, exclusive lock, verified SQLite backup, durable manifest, post-operation integrity check, and rollback/failure-injection tests.

Before submitting a change, run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked --no-fail-fast
cargo build --workspace --release --locked
```

Run affected B01-B18 scenarios and the privacy canary checks. Commit `Cargo.lock` changes, justify each new dependency or capability, and update the threat model when a trust boundary changes.

Changes under `upstream/` must stay small, single-purpose, directly applicable to the pinned Codex commit, independent of Log Doctor crates, and covered by an upstream-owned regression test.
