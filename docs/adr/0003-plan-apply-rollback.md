# ADR 0003: Plan, apply, rollback

Status: accepted.

All write commands are plans by default. `--apply` does not weaken preconditions: stopped processes, exact schema, exclusive locking, disk headroom, consistent backup, fsync, hash, and `quick_check` remain mandatory. The manifest is committed before mutation so rollback evidence survives an interrupted action.
