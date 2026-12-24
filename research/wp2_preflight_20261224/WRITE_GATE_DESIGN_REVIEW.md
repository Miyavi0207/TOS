# WRITE_GATE_DESIGN_REVIEW

## Proposed minimal state

The plan's `WRITE_GATE` should be treated as a design target, not as existing code. A safe reviewable design needs:

1. an admission bit for new ordinary writers
2. an active-writer count incremented before a JammDB write transaction is created
3. a release path covering commit, error, drop, and panic-equivalent cleanup
4. a waitable drain that does not hold `SLICES`, `COMMIT_LOCK`, a VFS lock, or a spin lock while waiting
5. a frozen member set and epoch snapshot established only after the drain reaches zero
6. pressure and metadata paths using the same admission decision
7. explicit timeout and unknown-result recovery behavior

## Current gap

No such object or state transition exists in the source. `COMMIT_LOCK` serializes CE commit only. It does not prevent a new ordinary metadata transaction, direct write, or pressure transaction from starting before or during `ce_commit_group`.

## Review result

`CONDITIONAL GO` for a design-only patch review. `NO-GO` for production implementation until the call-chain and lock review resolves the bypasses and demonstrates a non-blocking lock order. Do not add the gate in this preflight package because the research plan forbids production source changes during preflight.
