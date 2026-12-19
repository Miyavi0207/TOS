# CCF-C full-paper evaluation after D07

## Current verdict

**Promising full-paper prototype, not submission-ready yet.** The project now has a coherent storage-systems contribution, repeatable correctness evidence, and a fair first performance comparison. It is closer to a CCF-C full-paper standard than after the single-inode ablation, but the evidence package still lacks several items expected for a complete paper.

## Rubric

| dimension | status | assessment |
|---|---|---|
| problem significance | near-ready | Cross-inode durability coordination is concrete and relevant to storage systems. |
| novelty | partial | The claim must stay focused on DBFS2/JammDB durability handoff plus CE writeback coalescing and recovery ticket. Related-work comparison needs integration. |
| correctness | partial-strong | D04 passes and the 4/8/16 inode matrix is 18/18 under the QEMU durable-shadow model. Torn-sector and physical-device evidence remain. |
| performance | partial | D07 has 3 cold runs per mode and shows 87.5% fewer flushes, 26.0% fewer requests, 13.3% fewer write bytes and 12.38% lower mean latency. More group sizes and application load are required. |
| reproducibility | near-ready | Scripts, raw logs, hashes and pinned source snapshot are preserved. Stale QEMU session cleanup must be documented in the final harness. |
| paper completeness | open | Application workload, concurrency/isolation matrix, FUSE3/pjdfstest story and final related-work tables remain. |

## Decision

Do not write the final CCF-C submission claim yet. The next blocking experiment is an application-level multi-file transaction workload using the same three modes, followed by an overlapping-group concurrency matrix. If those results preserve the correctness boundary and show a stable end-to-end benefit, the project can move to full-paper drafting.
