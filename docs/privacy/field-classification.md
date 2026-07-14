# Field classification

| Class | Examples | Default handling |
|---|---|---|
| Structural | table/column/index/trigger names, normalized schema | Allowed for fingerprinting and compatibility checks |
| Numeric activity | row ID, timestamp, row count, page count, freelist, sizes, I/O counters | Allowed and bounded |
| Bounded identifier | log level, target, OS, architecture, tool version | Allowed after length limits and normalization |
| Local identity | path, executable path, username, repository name | Pseudonymize, hash, or redact; never emit raw by default |
| User content | prompt, response, feedback, command, query, transcript | Prohibited |
| Secret | API key, token, cookie, credential, private key, environment value | Prohibited; final output scanner rejects or redacts |
| Raw payload | network frame, tracing body, arbitrary JSON body, binary attachment | Prohibited |

Collector SQL must enumerate allowed columns. A content-like key discovered in a structured report is removed recursively before serialization, even if a caller incorrectly populated it.

Adding a field requires a documented classification, length bound, report behavior, content canary, and tests for nested/serialized forms.
