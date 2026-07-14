## Purpose

Which repository responsibility does this change serve: user tool, auditable evidence, upstream reference, or packaging/documentation?

## Safety and privacy

- [ ] No production database, WAL/SHM, session JSONL, user content, path, credential, or unredacted crash output is included.
- [ ] New fields have a documented classification, bound, redaction behavior, and content-canary test.
- [ ] New mutation paths include plan, exact schema gate, stopped-process check, lock, verified backup, manifest, integrity check, and rollback tests.
- [ ] New dependencies/capabilities and trust-boundary changes are documented.

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --all-targets --locked --no-fail-fast`
- [ ] Relevant B01-B18/privacy/upstream regression checks
- [ ] `Cargo.lock`, verification evidence, and documentation updated where applicable

## Evidence

List commands, structured result files, and artifact hashes. Do not use screenshots as the only evidence.
