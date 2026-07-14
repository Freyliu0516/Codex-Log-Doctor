# Schema fingerprints

The built-in Codex profile is defined by `adapters/codex/schemas/logs-v2.sql` and registered by `SupportedSchemaRegistry::with_builtin_codex_schemas`.

The fingerprint input contains normalized schema objects and is generated using the same bundled SQLite library as the observer. This avoids mismatches caused by different SQLite versions rewriting canonical DDL.

Two related digests are recognized:

1. the exact supported base schema;
2. the same schema with only the exact project-owned guard trigger excluded.

No other trigger is ignored. A foreign trigger, including an arbitrary name beginning with `codex_log_doctor_`, changes the fingerprint or causes a guard refusal.

To add support:

1. obtain schema-only information without committing a production database;
2. reproduce it as a synthetic fixture;
3. document migrations and required metadata columns;
4. calculate the normalized digest with project code;
5. add read-only, mutation refusal, guard, rollback, and privacy tests;
6. review and register the exact digest;
7. update the version matrix and verification evidence.
