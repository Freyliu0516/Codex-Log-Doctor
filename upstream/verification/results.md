# Upstream verification results

Status: **local PASS; public commit/binary evidence incomplete**.

| Check | Result | Evidence |
|---|---:|---|
| Base revision | PASS | `ea0fd84d948097761d0e8f14ae1e098ae0ed8eed` |
| Patch equivalence | PASS | reverse `git apply --check` succeeds on the modified tree |
| `codex-state` suite | PASS | 151 primary tests + 3 binary tests + 1 doctest |
| Targeted persistence regression | PASS | 1/1 in approximately 0.17 seconds |
| Stress events | PASS | 100,000 TRACE + 100,000 DEBUG iterations |
| Unexpected persisted rows | PASS | 0 |
| Expected WARN row | PASS | exactly one expected row retained |
| Formatting | PASS | no source differences; stable rustfmt reported only upstream nightly-import notices |
| Clippy for modified crate | PASS | `--all-targets --no-deps -D warnings` |
| Full patched codex-cli binary | NOT PRODUCED | Windows GNU lacks the required `rusty_v8` prebuilt artifact; Linux cross-build then lacked the OpenSSL cross toolchain |
| Patch commit / public PR | MISSING | changes remain uncommitted in the local Codex clone |

The full-dependency Clippy attempt also encountered an unrelated Rust 1.95 lint in unchanged upstream `utils/absolute-path`; the modified crate passes the scoped no-dependency gate.

An independently downloaded Codex CLI v0.144.3 reviewed the rollback state machine, real B09 queue behavior, and this WARN persistence change in a read-only sandbox. It reported no P0/P1/P2 defect and ended with `VERDICT: PASS`. That CLI was a reviewer, not a patched test binary.
