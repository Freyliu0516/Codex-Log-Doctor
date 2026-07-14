# Fixture policy

Fixtures are synthetic. Content columns contain the canary `SECRET_PROMPT_CANARY_NEVER_COLLECT`; no production Codex database may be committed. Generate the canonical fixture through `doctor-test-support::create_database` so schema and privacy tests share one source of truth.
