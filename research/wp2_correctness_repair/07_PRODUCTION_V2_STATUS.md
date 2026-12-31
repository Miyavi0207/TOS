# WP2 production ABI and reservation repair

## Status

Production fd ABI (2010–2013), persistent v2 ticket records, explicit owner-scoped overlapping reservations and last-thread cleanup are implemented. The first user-mode syscall smoke passed and 13 DBFS2 unit tests passed. These results precede the final SMP boot repair.

The initial formal attempt was stopped because the kernel was configured for one CPU while QEMU was launched with two. The boot configuration and one-time initialization barrier were repaired and a new SMP2 test kernel was built. Calibration and formal tests must use the new kernel hash. Earlier runs are qualification only.

## Scope and limitations

The test-only fault hook is gated by `wp2_fault_test`. The UUID provisioning syscall requires a fresh UUID from a trusted boot environment per newly formatted database. The current OS does not provide a trustworthy kernel random source or multi-user privilege separation.

The C4–C7 runner uses QEMU durable-shadow, not physical power loss. E1–E6 as a whole remain incomplete until the full planned experiments and statistical analysis are executed. In particular, E3b requires the WP4 unknown-outcome mechanism and its five-terminal validation. Do not treat a partial C4–C7 run as a full E3 or paper-ready result.

## Reproduction

See `run_production_faults.py` for calibration, input hashing, frozen configurations and isolated reboot verification. Use a Linux environment with QEMU RISC-V and dosfstools. Build the kernel with `qemu,fat,talloc,dbfs_persist,ce_default_on,wp2_fault_test` and the `wp2_fault_e2e` user application for `riscv64gc-unknown-none-elf`. Keep the runtime disk images on a Linux-native or memory filesystem, and archive logs separately.
