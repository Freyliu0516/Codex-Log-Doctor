# Privacy policy

Codex Log Doctor is content-blind by design. Its default diagnostic path reads only the structural and numeric metadata necessary to identify a Codex log database and measure persistence behavior.

## Allowed metadata

The default collector may read:

- SQLite schema definitions, table names, column names, indexes, triggers, and migration metadata;
- exact schema fingerprints and normalized schema hashes;
- log row IDs and bounded row counts;
- timestamps and timestamp precision fields;
- log levels;
- bounded target identifiers;
- content lengths or estimated byte counts, without reading the content itself;
- database, WAL, and SHM file sizes and SQLite page/freelist state;
- process IDs, start times, executable identity hashes, CPU/RSS, and cumulative process I/O counters.

Structural observation is still allowed for an unknown schema. Content columns are not selected, and mutation is refused.

## Prohibited content

By default the tool must not read, serialize, retain, or upload:

- user prompts;
- model responses;
- feedback bodies;
- command bodies or shell history;
- query text or SQL supplied by a user;
- tokens, API keys, cookies, credentials, or authentication data;
- environment-variable values;
- session transcript bodies;
- raw network or tracing payloads;
- arbitrary log body fields.

Configuration cannot enable raw-content collection. `privacy.include_content=true` is rejected.

## Reports and bundles

Paths are converted to report-scoped pseudonyms. Potentially identifying strings are length-bounded, normalized, hashed, or redacted. JSON keys associated with content are removed recursively, and final serialized output is scanned for common secrets, tokens, private-key headers, database URLs, email addresses, and absolute paths.

Support bundles accept only generated, scanned entries with safe names. Arbitrary binary extras are rejected because they cannot be reliably inspected. Encryption with an age recipient is available for support bundles, but users must still review every output before sharing it.

## Verification

Synthetic fixtures contain the public canary `SECRET_PROMPT_CANARY_NEVER_COLLECT`. Unit, fuzz, report, history, benchmark, and support-bundle checks assert that this value does not escape. See [redaction tests](docs/privacy/redaction-tests.md) and the [v1.0.0 verification report](docs/verification/v1.0.0.md).

## Network behavior

The default runtime is offline and contains no automatic upload path. Update checks are disabled by default. The project does not operate a telemetry or log-collection service.
