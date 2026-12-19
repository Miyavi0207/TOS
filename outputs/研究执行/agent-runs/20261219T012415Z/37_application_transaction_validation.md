# Application-level transaction validation

## Workload

The logical transaction updates eight data files and one commit-marker file. The marker is included in the same nine-inode group. A verifier checks every data file, the marker, and the durable ticket after recovery.

## Evidence

| case | expected state | observed state | verdict |
|---|---|---|---|
| data barrier crash | nine OLD, no valid ticket | nine OLD, ticket invalid | PASS |
| metadata commit barrier crash | nine NEW, valid ticket | nine NEW, ticket valid | PASS |
| disjoint four-caller CE_GROUP | eight NEW | eight NEW | PASS |
| overlapping CE_GROUP | one winner, three rejected, five uniform | one committed, three rejected, five NEW | PASS |
| overlapping CE_PER_INODE | four independent commits, five uniform | four committed, five NEW | PASS |

The evidence validates an application marker invariant and the absence of mixed generations in the tested QEMU model. It does not establish read isolation or arbitrary multi-syscall transaction semantics.
