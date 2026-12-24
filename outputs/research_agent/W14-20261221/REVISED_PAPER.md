# Epoch-Based Group Durability Handoff for a Database-Backed File System

## Abstract

A database-backed file system can publish multiple inode updates in one database transaction, but its writeback layer must first identify the updates that belong to the handoff. We describe Commit Epochs, a prototype in Alien/DBFS2 that freezes explicitly selected inode epochs and publishes their data, size changes, space accounting and a group ticket in one JammDB write transaction. In specified QEMU durable-shadow fault scenarios, test oracles observed complete old or new file sets. In the D15 application workload, group commit issued 85 write requests and 2 flushes versus 108 and 18 for per-inode commit. Median commit time increased from 1.176 to 1.468 seconds. The prototype provides a scoped durability handoff; general transaction isolation and physical power-loss safety remain unverified.

## 1. Introduction

Applications often update related files and need to reason about their state after a crash. A sequence of per-file synchronization calls can leave a prefix of updates durable. A database-backed file system has an underlying transaction engine, but the engine alone does not identify which dirty file updates an application intends to publish together.

We study the handoff between the file-system writeback layer and that engine. The prototype accepts an explicit set of inode epochs, validates and freezes the set, and submits it in a single database transaction. We evaluate the resulting recovery states and device work, including the latency cost observed for a large group.

## 2. Motivation and scope

Consider a data file, an index and a manifest. If each file is synchronized independently, a crash between calls can expose a combination of generations. A group handoff can place the selected updates behind one database commit boundary. This requires care when pressure writeback or a concurrent request reaches a member before the group is frozen.

Our boundary covers selected dirty epochs in one DBFS2 instance. Updates already published by earlier writeback are outside that boundary. The interface does not provide a general application transaction over arbitrary operations or isolation for concurrent readers.

## 3. Design

Each inode may have an open epoch containing dirty slices, deletions and pending size changes. The explicit group entry checks for a nonzero ticket and a nonempty list of distinct inodes. Under the state-table lock it checks all members for an open epoch and conflicting in-flight or committing state before moving the selected epochs into committing state. Later writes can enter a newer epoch.

The commit path holds a commit gate, checks the database handle generation and starts one JammDB write transaction. It applies the frozen slice changes, size updates and space accounting. For a group request it also writes the ticket and member epoch identifiers in the same transaction. The database commit supplies the persistence barriers. A failed validation rejects the group before this transaction is created.

The ticket records the identity of a published group while the record is retained. The observed data atomicity also holds in the tested no-ticket variant. Ticket lookup requires a unique identifier and appropriate retention; the existing validator checks membership and nonzero recorded epochs without accepting a caller-supplied expected epoch.

## 4. Implementation

The prototype runs in Alien with the DBFS2 adapter and a JammDB backend. The commit gate serializes the database publication path with recovery. A stale handle is rejected before starting a transaction. If commit fails with an unknown outcome, affected inode state blocks later commits until recovery resolves it. The implementation exposes stage counters and a nonblocking path for selected operations. Busy overlapping requests may be rejected.

The RISC-V timing measurements use the 10 MHz time counter in the tested QEMU configuration. The original lock phase includes work beyond lock acquisition. A later diagnostic version separately measures acquisition and ticket insertion. Instrumentation overhead has not been independently quantified.

## 5. Recovery model

The automatic recovery path examines the selected database root and probes per-inode state. The test oracle separately reads the files and classifies the set as OLD, NEW or MIXED, with ticket checks where applicable. The oracle is not an automatic group recovery algorithm. Unknown outcomes remain unknown when evidence conflicts.

The QEMU durable-shadow model copies recorded writes to a shadow image at successful flushes. Fault injection also retains selected prefixes of writes at specified barriers. Recovery uses the restored shadow image and a new guest boot. This model covers the tested points and prefixes; it does not enumerate all reorderings or establish physical power-loss safety.

## 6. Evaluation

### 6.1 Correctness

The D05 repeated matrix contains 4, 8 and 16 inode groups, data and metadata barrier points, and three repetitions per cell, for 18 runs. The oracle observed the expected OLD or NEW state in those runs. Two-inode evidence is separate. W09 adds eight specified partial-write or barrier scenarios for four files. The 256-byte case did not establish a tear of critical metadata. W10 checks five files representing data, an index, a manifest and a commit marker at six fault points, once per point. The recovered contents and reference chain matched the expected generation. This is an application-shaped test, with no full database application integration.

The pressure and concurrency tests cover selected interleavings. When pressure publishes a member first, the original group can be rejected. When a frozen group encounters pressure, the tested path can choose an unrelated inode. In the tested overlapping cases, conflicting requests were rejected. These bounded runs do not prove all schedules free of deadlock or establish serializable reads.

### 6.2 Device work and latency

Table 1 reports the D15 SMP2 application workload, which updates eight data files and a marker. Each mode has five timing runs. The count is the reported device work for this workload. Commit time is the measured outer commit interval.

| Mode | Write requests | Flushes | Median commit time (microseconds) |
|---|---:|---:|---:|
| Group | 85 | 2 | 1,468,400 |
| Per inode | 108 | 18 | 1,175,529 |

Table 1. D15 device counts and median commit time. Group commit reduces reported write requests by 21.3% and flushes by 88.9%, while median commit time increases by 24.9%. Both modes complete the same file updates; per-inode mode provides a different cross-file guarantee during intermediate crashes.

In the separate W07 diagnostic environment, the application commit medians were 413,410 and 281,622 microseconds for group and per-inode modes. Most measured commit time was within the database commit phase. The measurements do not isolate the cause of the difference. The diagnostic and D15 timings are not pooled because their environments and instrumentation differ.

The four-caller disjoint diagnostic recorded 8 versus 16 flushes. Five runs per mode provide limited information about typical behavior and do not support stable tail quantiles. We do not report the maximum of four workers as p95. The external FAT32 attempts included failures, and ext4 did not produce a valid measurement in the attempted run. These results do not establish an advantage over Linux file systems.

## 7. Related work

Amino and Inversion already use database services to support file-system semantics. TxFS exposes application ACID transactions through a file-system journal, and the HotOS proposal considers transactions across storage abstractions. exF2FS supports transactions spanning files in a log-structured file system. Our prototype focuses on the interaction of DBFS2 inode epochs, pressure writeback and explicit group publication; the database-backed architecture and multi-file transactions have prior art.

CFS uses transactional flash propagation groups. OptFS separates ordering and durability requirements, while CCFS uses streams to constrain update ordering. SQLite WAL provides database transactions and checkpointing. ALICE analyzes application crash protocols. These mechanisms provide comparison points for persistence boundaries and test oracles. DurableFS and SquirrelFS address persistent-memory crash consistency with different mechanisms. See the accompanying reference list for sources.

## 8. Limitations

The prototype does not establish general ACID isolation, arbitrary group recovery, or physical power-loss safety. The shadow model covers selected faults and depends on the modeled barriers. The ticket contract has limitations and its persistence is not necessary for the tested data atomicity. We have not established complete DBFS2 POSIX compatibility through Linux FUSE3 or integrated a real database application. External baseline failures prevent reliable cross-file-system performance rankings. The performance samples cannot establish stable p95 or p99 latency.

## 9. Artifact and provenance

The accompanying artifact appendix identifies the source snapshot, raw logs, audit commands and test modifications. Alien and the inherited DBFS2 design and port require explicit attribution to their original authors. The upstream undergraduate report describes the earlier DBFS design and Alien/FUSE integration. Formal author and institution details and the allocation of new contributions require confirmation before submission.

## 10. Conclusion

Explicit epoch selection connects file-system writeback to a single database commit for the selected updates. The tested fault scenarios support the scoped handoff, and the application workload shows a device-work reduction accompanied by increased commit time. Broader isolation, hardware behavior and external application performance remain open.

## References

- Hu et al., [TxFS: Leveraging File-system Crash Consistency to Provide ACID Transactions](https://doi.org/10.1145/3318159), ACM TOS, 2019.
- Hu et al., [From Crash Consistency to Transactions](https://doi.org/10.1145/3102980.3102997), HotOS, 2017.
- Wright et al., [Extending ACID Semantics to the File System](https://www.fsl.cs.sunysb.edu/docs/amino-tos06/amino.pdf), ACM TOS, 2007.
- Olson, [The Design and Implementation of the Inversion File System](https://dsf.berkeley.edu/papers/S2K-93-28.pdf), USENIX Winter, 1993.
- Oh et al., [exF2FS: Transaction Support in Log-Structured Filesystem](https://www.usenix.org/conference/fast22/presentation/oh), FAST, 2022.
- Min et al., [Lightweight Application-Level Crash Consistency on Transactional Flash Storage](https://www.usenix.org/conference/atc15/technical-session/presentation/min), USENIX ATC, 2015.
- Chidambaram et al., [Optimistic Crash Consistency](https://doi.org/10.1145/2517349.2522726), SOSP, 2013.
- Pillai et al., [Application Crash Consistency and Performance with CCFS](https://doi.org/10.1145/3119897), ACM TOS, 2017.
- SQLite project, [Write-Ahead Logging](https://www.sqlite.org/wal.html), documentation.
- Pillai et al., [All File Systems Are Not Created Equal](https://research.cs.wisc.edu/adsl/Publications/alice-osdi14.html), OSDI, 2014.
- Kalita et al., [DurableFS: A File System for Persistent Memory](https://arxiv.org/abs/1811.00757), preprint, 2018.
- LeBlanc et al., [SquirrelFS: using the Rust compiler to check file-system crash consistency](https://www.usenix.org/conference/osdi24/presentation/leblanc), OSDI, 2024.
- [基于数据库的文件系统设计与实现](https://github.com/Godones/dbfs-doc/blob/b43d225b91bff8d501d514c13afa638193250445/doc/undergraduate.md), upstream report. Author and institution to be confirmed.
