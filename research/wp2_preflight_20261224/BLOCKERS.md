# BLOCKERS

1. **Missing production gate**: no WRITE_GATE or active-writer drain exists.
2. **Uncovered write paths**: metadata, direct writes, copy, syncfs, and lifecycle transactions are not in a common admission protocol.
3. **Missing reservation lifecycle**: no production handle/owner/cancel/overlap/budget implementation.
4. **Missing ABI**: syscall 2010-2013 are not registered or reachable.
5. **Build environment**: initramfs is blocked by missing BusyBox configuration and RISC-V musl compiler.
6. **Fault configuration**: the supplied Fault Manifest keeps C4-C7 BLOCKED until layout/configuration freeze.
7. **Artifact hash mismatch**: the supplied Agent file hash differs from `SHA256SUMS(3)` and is recorded in `docs/WP2/PACK_AUDIT.md`.
8. **No new formal data**: without the mechanism and approved configuration, no new E1-E6 or C4-C7 results may be labeled paper evidence.

Stop conditions from the plan apply. In particular, do not run formal crash experiments while the oracle and image layout are not frozen.
