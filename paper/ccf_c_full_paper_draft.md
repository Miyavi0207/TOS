# Epoch-Based Group Durability Handoff for a Database-Backed File System

## Abstract

Applications frequently update several files and then issue a sequence of `fsync` calls. A database-backed file system already has a transaction engine, yet the file-system layer may still submit each inode independently and expose recovery states that are difficult for an application to classify. We present Commit Epochs, an operating-system mechanism that freezes dirty inode epochs, validates a selected group under one commit gate, and publishes file data, inode metadata, space accounting, and a durable group ticket in one JammDB transaction. Recovery uses the ticket and the selected database root to distinguish an old group from a new group.

Our prototype integrates the mechanism into Alien and DBFS2. The crash matrix covers 2, 4, 8, and 16 inode groups with 18/18 repeated passes in the QEMU durable-shadow model. A matched five-run SMP2 baseline reduces device flushes from 16 to 8 in the eight-file group workload. The D09 application workload reduces flushes from 18 to 2 and low-level write requests from 108 to 85. The same workload shows a higher group-transaction tail latency, which we report as an explicit trade-off. The prototype does not claim general ACID isolation or physical power-loss safety.

## 1. Introduction

The paper studies a narrow systems question. Can a database-backed file system expose a crash-decidable durability handoff for a set of inode epochs while retaining the database transaction as the single persistence boundary?

The design targets applications that update a file set and need one recovery decision. Existing transaction file systems and application protocols motivate the problem. Our focus is the interaction between file-system dirty state, database copy-on-write commit, inode metadata, space accounting, and recovery evidence.

The contributions are as follows.

1. A Commit Epoch mechanism that separates writes from durable publication and merges repeated writes within an inode slice.
2. A group durability handoff that validates frozen epochs and publishes data, metadata, space accounting, and a ticket in one JammDB transaction.
3. A recovery oracle that reports OLD, NEW, ticket validity, and MIXED outcomes at application and group granularity.
4. A reproducible evaluation package covering crash points, group sizes, concurrency, device work, stage timing, and artifact commands.

## 2. Background and Design Goal

DBFS2 stores file content and metadata in JammDB buckets. A normal inode write may create dirty data in an in-memory overlay. Commit Epochs add an explicit epoch state machine with open, committing, durable, failed-retryable, and outcome-unknown states.

The design goal is a durability handoff. A successful handoff means that the selected group has one durable database decision. It does not imply read isolation among unrelated transactions or a general namespace transaction.

## 3. System Design

### 3.1 Epoch freeze

Writes enter an open epoch. `fsync` or an explicit group request freezes the selected epoch. The frozen epoch owns dirty slices, deleted slices, and pending size state. Later writes use a new open epoch and cannot overtake an older committing epoch.

### 3.2 Group commit

The group API accepts a fresh nonzero ticket and a unique inode list. It validates that every inode has an open epoch and no conflicting state. The implementation then takes one JammDB write transaction, writes data slices, deletes truncated slices, updates size and space accounting, and stores the ticket in the same root. JammDB commit provides the persistence barriers.

### 3.3 Recovery

Recovery selects the durable database root and validates ticket presence. A data barrier before the commit metadata barrier produces OLD with no valid ticket. A completed commit produces NEW with a valid ticket. Any mixed file set or malformed ticket fails the oracle.

### 3.4 Failure handling

Commit errors return the epoch to a retryable state when the outcome is known. Unknown outcomes freeze the affected inode and reject later overtaking operations until recovery resolves the state. Counters expose stale handles, blocked recovery, retries, and double-commit attempts.

## 4. Implementation

The implementation adds the CE state machine to DBFS2 and exposes a small adapter to Alien. The commit path uses `COMMIT_LOCK` for recovery exclusion and checks the database generation before creating a write transaction. Stage counters use the RISC-V `rdtime` source. QEMU uses the OpenSBI 10 MHz timer and the platform configuration now uses the same value for microsecond conversion.

## 5. Evaluation Methodology

### 5.1 Fault model

The primary model is QEMU with a primary persistent virtio disk and a durable-shadow disk. Crash points include before fsync, before data flush, data barrier, before metadata flush, metadata barrier, and after commit return. The model is deterministic and supports independent reboot oracles. It does not model physical power loss.

### 5.2 Correctness matrix

The group matrix covers 2, 4, 8, and 16 inode groups. Each cell has three repetitions. The expanded matrix has 18/18 PASS with OLD or NEW outcomes and no MIXED result. The application marker matrix covers eight data files plus one marker and reports OLD×9 or NEW×9 with matching ticket state.

### 5.3 Matched baseline

The SMP2 baseline uses four callers and eight disjoint files on fresh images. CE_GROUP and CE_PER_INODE each have five runs. CE_GROUP uses 664 low-level write requests and 8 flushes. CE_PER_INODE uses 712 requests and 16 flushes. The median p50 is 181,096 microseconds for CE_GROUP and 195,891 microseconds for CE_PER_INODE in the matched concurrent workload.

### 5.4 Application workload

The D09 workload updates eight data files and one commit marker. The five-run phase-timing repeat gives the following values.

| mode | commit latency median | flushes | low-level write requests |
|---|---:|---:|---:|
| CE_GROUP | 1,468,400 microseconds | 2 | 85 |
| CE_PER_INODE | 1,175,529 microseconds | 18 | 108 |

CE_GROUP has lower device work and higher application commit latency for this large single-transaction workload. This trade-off is central to the evaluation.

### 5.5 Concurrency

SMP4 stability runs use a kernel compiled with `SMP=4`, which generates `CPU_NUM=4`. CE_GROUP and CE_PER_INODE each pass three fresh-image runs. All four workers reach the rendezvous and all eight files report NEW.

### 5.6 External references

The same four-caller fsync protocol produces 40 samples on WSL ext4 and 40 samples on the Windows NTFS path. These are virtualization-aware references. They are not presented as matched Linux ext4, XFS, or FAT32 filesystem results because loop-image mounting is unavailable in the current WSL session.

### 5.7 POSIX compatibility scope

The artifact must not be read as a full POSIX compatibility result. A historical `/dbfs` pjdfstest run recorded 4,407 passing assertions and 450 failing assertions in the `rename` directory. The current artifact adds a buildable FUSE3 adapter and a basic create/read/write/rename/restart smoke test, but it has not produced a formal pjdfstest pass rate on that adapter. Permission-sensitive cases such as `chown`, `mknod`, and uid/gid switching still require a root-capable Linux environment.

## 6. Results and Discussion

The results show that group commit changes device work and durability granularity together. The group path shares one transaction and two persistence flushes in the D09 workload. It also creates a larger critical transaction and therefore a higher tail latency for that workload. The matched concurrent benchmark shows a modest p50 reduction for CE_GROUP, while its p95 is higher. The paper reports both views instead of reducing the evaluation to one latency number.

## 7. Limitations

The prototype does not provide general transaction isolation. The evidence covers durability handoff and crash-decidable outcomes. Physical power-loss testing, dm-flakey, formal pjdfstest pass-rate evidence, and matched Linux XFS/FAT32 baselines remain outside the current artifact. The FUSE3 adapter smoke test does not establish complete POSIX compatibility.

## 8. Reproducibility

The artifact contains the source snapshot, patched dependencies, QEMU build commands, selector-image scripts, crash matrix logs, D15 timing repeats, SMP4 stability runs, external filesystem baseline script, and report files. The exact commands and expected markers are documented in `paper/artifact_appendix.md`.

## 9. Related Work Positioning

TxFS and T2FS motivate file-system and cross-storage transactions. CFS studies atomic propagation groups. OptFS studies persistence ordering and barrier cost. SQLite demonstrates database atomic commit inside a database file. Our distinction is the DBFS2-specific durability handoff that maps frozen inode epochs, file data, inode metadata, space accounting, and a recovery ticket into one database commit. The claim is deliberately narrower than general ACID isolation or physical-device durability.

## 10. Conclusion

Commit Epochs provide a practical path from a database transaction engine to a file-system durability handoff. The Alien and DBFS2 prototype demonstrates crash-decidable multi-inode publication and measurable device-work reduction under a reproducible QEMU model. The remaining work concerns external validity and broader transaction semantics.
