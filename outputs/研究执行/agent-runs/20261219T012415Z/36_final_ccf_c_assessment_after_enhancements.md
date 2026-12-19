# Final CCF-C assessment after the five enhancements

## Completed enhancements

1. External reference baseline on WSL ext4 and NTFS, 10 rounds and 40 samples per backend.
2. Fault-model capability audit for dm-flakey and physical power-loss testing.
3. SMP=4 stability audit with three CE_GROUP passes and one CE_PER_INODE startup failure.
4. Overlap diagnostic on SMP=2 with CE_GROUP conflict rejection and CE_PER_INODE completion.
5. D13 disjoint baseline expanded to five fresh-image runs per mode with device counters.

## Final evidence summary

- CE_GROUP and CE_PER_INODE disjoint runs all pass with eight uniform NEW files.
- CE_GROUP reduces low-level write requests by 6.7% and flushes by 50%.
- Across five runs, CE_GROUP p50 median is 181096 us versus 195891 us for CE_PER_INODE.
- Across five runs, CE_GROUP p95 median is 301680 us versus 253386 us for CE_PER_INODE.
- Overlap on SMP=2 gives one CE_GROUP commit and three rejections, while CE_PER_INODE completes all four callers.
- CE_GROUP passes three SMP=4 stability runs. CE_PER_INODE has a reproducible startup limitation in the tested SMP=4 attempt.
- WSL ext4 reference p50/p95 is 19.11/46.29 us. NTFS through WSL is 1894.84/2696.28 us. These are reference measurements, not a matched Linux filesystem comparison.

## Final publication judgment

The project is ready for a CCF-C full-paper draft with a focused claim about DBFS2 group durability handoff, ticketed crash decisions, epoch writeback coalescing, and measured contention trade-offs. The evidence package is reproducible and includes raw logs, scripts, repeated runs, and a claim boundary matrix.

The paper should explicitly state that the fault model is QEMU durable-shadow. It should use SMP=2 for the matched baseline, report the SMP=4 CE_PER_INODE startup limitation, and avoid claims of general ACID, physical power-loss safety, or superiority to Linux filesystems.

## Remaining external dependencies

The only major evidence additions outside this workspace are a physical or dm-flakey fault model and a matched Linux ext4, XFS, or FAT32 experiment. WSL cannot open the device-mapper driver with the available permissions, so these are documented future work rather than silently approximated.
