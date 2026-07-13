# Support policy

Codex Log Doctor is an unofficial community tool. OpenAI does not support it, and problems with this project should not be reported as Codex product defects unless they reproduce without the tool.

## Compatibility status

Version 1.0.0 currently recognizes the exact synthetic `codex-sqlite-logs-v2` schema profile recorded under `adapters/codex/`. The upstream reference patch was tested against Codex source commit `ea0fd84d948097761d0e8f14ae1e098ae0ed8eed`.

The separately downloaded Codex CLI v0.144.3 was used as a read-only independent reviewer. That reviewer version is not itself a claim that every v0.144.3 database fingerprint is supported.

No Codex release series is declared generally supported until a public Log Doctor release publishes a version-to-fingerprint compatibility matrix. Exact fingerprint support, not a similar column layout, controls write access.

Unknown schemas may be inspected only at the structural level. Guard, compact, purge, and rollback mutations fail closed.

See the [supported-version policy](docs/compatibility/supported-versions.md) and [schema fingerprint registry](docs/compatibility/schema-fingerprints.md).

## Asking for help

Use the matching issue form:

- bug report for behavior on a supported fingerprint;
- compatibility report for a Codex/OS combination;
- schema support request for an unknown fingerprint;
- feature request for a scoped improvement.

Attach only reviewed, content-blind output. A useful compatibility report contains:

- operating system and architecture;
- Codex Desktop and CLI versions, if known;
- Codex Log Doctor version;
- schema fingerprint and whether it is reported as supported;
- stable finding codes and exit code;
- minimal reproduction steps;
- a generated Markdown or JSON report after manual review.

Never attach a raw `logs_*.sqlite`, WAL/SHM file, session JSONL, raw log body, prompt, feedback bundle, environment dump, or credential. See [SECURITY.md](SECURITY.md) before sharing diagnostics.
