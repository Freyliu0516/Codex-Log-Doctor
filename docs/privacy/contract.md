# Privacy contract

Codex Log Doctor collects only what is necessary to diagnose persistence behavior:

- process counters and non-content identity hashes;
- database/WAL/SHM sizes and page metadata;
- schema object names and normalized SQL hashes;
- maximum log ID and at most 100,000 recent rows of `id`, timestamp, level, target, estimated bytes, and boolean correlation fields.

It does not select or serialize prompt text, feedback bodies, commands, tokens, SQL query text, environment values, repository names, usernames, or arbitrary log bodies. Path output is `$HOME/<project:hash>/<file:hash>` using a random per-report salt. JSON content-like keys are removed recursively and the final serialized text is scanned for common cloud keys, GitHub/OpenAI/Anthropic tokens, bearer tokens, JWTs, private-key headers, database URLs, email addresses, and unsafe bundle entry names.

The test fixture embeds `SECRET_PROMPT_CANARY_NEVER_COLLECT`; report and history tests assert it cannot appear. Binary extra bundle files are rejected because they cannot be reliably scanned. Network updates are disabled by default and the runtime has no automatic upload path.
