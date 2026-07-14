# Supported versions

Compatibility is controlled by an exact normalized schema fingerprint, not by a broad Codex version string or a similar-looking set of columns.

## Current v1.0.0 status

| Item | Status |
|---|---|
| Built-in database profile | `codex-sqlite-logs-v2` |
| Fingerprint policy | exact runtime SHA-256, with only the exact doctor-owned guard removed for the base comparison |
| Unknown schema | structural observation only; all mutation refused |
| Upstream source baseline | `ea0fd84d948097761d0e8f14ae1e098ae0ed8eed` |
| Independent reviewer | Codex CLI v0.144.3, read-only; not a blanket compatibility claim |
| Publicly supported Codex release range | not declared until the first public signed Log Doctor release |

Codex Desktop may embed a different build from the shell CLI. Record both versions when reporting compatibility, but use the observed schema fingerprint for mutation decisions.

A new fingerprint requires a sanitized or synthetic fixture, normalized object snapshot, migration metadata, read-only tests, guard/rollback tests, privacy-canary tests, and a reviewed registry entry. Column similarity never grants write access.
