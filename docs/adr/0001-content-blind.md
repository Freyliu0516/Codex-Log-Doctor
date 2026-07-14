# ADR 0001: Content-blind diagnostics

Status: accepted.

Diagnostic value comes from process I/O, bounded row metadata, schema structure, and database page metadata. Reading log bodies creates disproportionate privacy and support-bundle risk. Therefore content-bearing columns are absent from every collector query and model. This is a hard capability boundary, not a default toggle.
