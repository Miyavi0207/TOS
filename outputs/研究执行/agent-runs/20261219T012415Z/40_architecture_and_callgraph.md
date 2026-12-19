# Architecture and call graph

## Architecture

```mermaid
flowchart LR
    A[Application marker workload] --> B[VFS write and fsync]
    B --> C[DBFS2 CE epoch overlay]
    C --> D{Commit API}
    D -->|per inode| E[ce_fsync]
    D -->|group ticket| F[ce_commit_group]
    E --> G[commit_epochs]
    F --> G
    G --> H[JammDB write transaction]
    H --> I[Data slices]
    H --> J[Inode metadata]
    H --> K[Space accounting]
    H --> L[ce_group_commits_v1 ticket]
    H --> M[PRE barrier, metadata, COMMIT barrier]
    M --> N[Primary device]
    M --> O[Durable shadow in QEMU]
    O --> P[Recovery verifier]
    P --> Q[OLD or NEW generation oracle]
```

## Call graph

```mermaid
flowchart TD
    A[dbfs2_adapter::dbfs_ce_commit_group] --> B[dbfs2::ce::ce_commit_group]
    B --> C[validate ticket and inode set]
    C --> D[SLICES lock]
    D --> E[freeze open epochs]
    E --> F[COMMIT_LOCK]
    F --> G[commit_epochs]
    G --> H[JammDB tx.put data and metadata]
    G --> I[tx.put durable group ticket]
    H --> J[tx.commit]
    I --> J
    J --> K[finish_ok for every epoch]
    J --> L[put_back_failed or CommitOutcomeUnknown]
```

The call graph makes the paper boundary explicit. The group API is a durability handoff and commit-time coordination point. It is not a general read-isolation transaction API.
