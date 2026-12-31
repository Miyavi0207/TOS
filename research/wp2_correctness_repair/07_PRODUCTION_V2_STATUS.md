# WP2 production ABI and reservation repair

## Status

Production fd ABI (2010–2013), persistent v2 ticket records, explicit owner-scoped overlapping reservations and last-thread cleanup are implemented. The first user-mode syscall smoke passed and 13 DBFS2 unit tests passed. The SMP2 startup configuration and one-time initialization barrier were repaired and the kernel rebuilt.

The frozen production-path C4–C7 durable-shadow matrix completed **102/102 PASS**, zero recorded experiment errors. C4 has 24, C5 has 40, C6 has 19 and C7 has 19 runs. Startup-only retries and their logs are retained. The C5 256-byte case is historical reproduction. See `evidence/smp2-c4-c7/` for the frozen manifest, layout proof, raw serial logs, per-run results and SHA256SUMS. Full disk images and binaries remain in D:/Codex/outputs/wp2-v2/smp2-formal-04.

## Scope and limitations

The test-only fault hook is gated by `wp2_fault_test`. UUID provisioning requires a fresh UUID from a trusted boot environment per newly formatted database. The current OS lacks a trustworthy kernel random source and multi-user privilege separation.

This is QEMU durable-shadow, not physical power loss. The completed C4–C7 subset does not establish full E1–E6. E1/E2/E3 remainder/E4/E5/E6 require their own planned workloads and statistics. In particular E3b depends on the WP4 unknown-outcome mechanism and five-terminal validation. No full-paper readiness claim follows from this subset.

## Reproduction

See `run_production_faults.py` for calibration, input hashing, frozen configurations and isolated reboot verification. Build the kernel with `qemu,fat,talloc,dbfs_persist,ce_default_on,wp2_fault_test` and `wp2_fault_e2e` for `riscv64gc-unknown-none-elf`. Use QEMU RISC-V and dosfstools. Keep runtime images on a Linux-native or memory filesystem and archive logs separately. The runner retains failed startup logs and only retries before the guest reports init task success.
