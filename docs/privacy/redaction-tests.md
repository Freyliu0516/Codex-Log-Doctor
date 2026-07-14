# Redaction and privacy tests

The shared synthetic fixture embeds `SECRET_PROMPT_CANARY_NEVER_COLLECT` in a prohibited content column. Tests exercise:

- read-only sampling without selecting content;
- recursive removal of prompt, feedback, command, query, token, and payload keys;
- Windows and Unix absolute-path pseudonymization;
- email, bearer token, JWT, cloud-key, GitHub/OpenAI/Anthropic-token, private-key, and database-URL scanning;
- report serialization and Markdown rendering;
- support-bundle entry-name validation and arbitrary-extra rejection;
- optional age encryption;
- agent history serialization;
- payloads larger than 1 MiB;
- fuzzed nested JSON structures.

The privacy E2E procedure hashes the source SQLite database before and after report generation, then scans the report and every support-bundle entry for the canary. The expected results are:

```text
source database hash unchanged: PASS
report canary hits: 0
support bundle canary hits: 0
```

See [PRIVACY.md](../../PRIVACY.md) and the [v1.0.0 verification report](../verification/v1.0.0.md).
