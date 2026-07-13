# Threat model

Protected assets are Codex availability, database integrity, prompt/log confidentiality, disk capacity, and user control over mutations.

Primary threats include:

- schema drift causing an unsafe query or trigger;
- concurrent Codex writers and stale WAL/SHM state;
- crafted schema objects or a foreign trigger using a similar name;
- malicious content resembling report structure;
- secret leakage through paths, diagnostics, bundles, or crash output;
- interrupted compaction or replacement;
- backup corruption or manifest substitution;
- symlink/path confusion;
- decompression, queue, or history growth;
- compromised dependencies or unsigned release assets.

Controls include fixed SQL allowlists, explicit read-only database opens, `trusted_schema=OFF`, short busy timeouts, exact normalized fingerprints, exact project-owned trigger recognition, stopped-process and exclusive-lock checks, report-scoped pseudonyms, recursive and final-pass redaction, safe bundle names, bounded samples/history/queues, consistent SQLite backups, fsync where supported, SHA-256, `quick_check`, same-directory replacement, and a transaction object whose drop path performs restoration after every partial phase.

Unknown schemas fail closed for mutation. Arbitrary support-bundle extras are rejected. Default operation is offline and non-telemetric.

Residual risks remain:

- process-level I/O can include non-log writes;
- Windows and macOS file attribution is weaker than Linux `/proc` data;
- an administrator or compromised operating system can bypass process and filesystem protections;
- power-loss durability depends on filesystem and storage semantics;
- a newly released Codex schema remains read-only until reviewed and registered;
- a trigger reduces retained rows but cannot eliminate upstream formatting, queueing, transaction, or statement-execution work;
- the project cannot estimate SSD life or device-level NAND write amplification.

Findings state confidence and avoid claiming per-file physical-write attribution when only process-level counters are available.
