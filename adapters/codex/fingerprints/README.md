# Codex fingerprint registry

The built-in v2 fingerprint is derived at runtime from `logs-v2.sql` using the same bundled SQLite library as the observer. This avoids a false mismatch caused by SQLite rewriting canonical DDL differently across versions. `SupportedSchemaRegistry::with_builtin_codex_schemas` registers both the exact fingerprint and the base fingerprint that removes only `codex_log_doctor_` triggers.

A new Codex schema is never accepted by column similarity. Add a sanitized fixture, migration versions, normalized object snapshot, regression tests, and a reviewed registry entry together.
