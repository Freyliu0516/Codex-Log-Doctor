# Sanitized report example

This example was generated from a synthetic database containing a public privacy canary. It contains no production Codex rows, user paths, prompts, feedback, commands, tokens, or raw payloads.

---

# Codex Log Doctor report

Generated: `2026-07-13T15:07:00.962671400Z`

Database: `$PATH/<project:bf7cccba7adc>/<file:e41157db2a4a>`

Schema supported: `true`

Database bytes: `176128`

WAL bytes: `0`

## Findings

- **Critical / High** `TraceDominant`: TRACE dominates recent persisted log metadata.
- **Warning / High** `RustLogIneffective`: `RUST_LOG=warn` did not prevent persisted TRACE metadata.

---

The stable finding codes and bounded numeric metadata are safe to use in a compatibility issue after manual review. The source database and support bundle must not be attached.
