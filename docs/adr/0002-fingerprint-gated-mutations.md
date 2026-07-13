# ADR 0002: Fingerprint-gated mutations

Status: accepted.

Column-name checks alone cannot detect trigger, index, migration, or semantic changes. Every mutation therefore requires a registered SHA-256 over PRAGMA versions, successful migration versions, normalized `sqlite_master` tables/indexes/triggers, and ordered `table_info`. Only doctor-owned guard triggers may be removed when computing the base fingerprint.
