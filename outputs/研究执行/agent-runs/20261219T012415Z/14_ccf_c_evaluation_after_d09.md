# CCF-C full-paper evaluation after D09

## Current verdict

**The correctness story improved, while the performance story became more nuanced.** The project now has an application-level logical transaction proxy with a marker file and three-mode comparison. The group mode consistently reduces device work, but the current application latency is higher. This prevents an end-to-end performance claim until the overhead is explained or reduced.

## Rubric update

| dimension | status | assessment |
|---|---|---|
| problem significance | near-ready | The workload demonstrates a concrete multi-file durability use case. |
| novelty | partial | The contribution remains the durability handoff and recovery ticket. The paper must separate device-cost savings from application latency. |
| correctness | partial-strong | Marker and all eight data files pass in 9/9 application runs. Crash-after-marker recovery remains open. |
| performance | partial-risk | Group mode cuts flushes by 92.59% and requests by 21.30%, but raises measured latency by 36.95% versus CE_OFF. This is a finding to explain, not a result to hide. |
| reproducibility | near-ready | Three cold runs per mode, fresh images and raw logs are preserved. |
| paper completeness | open | Need overhead breakdown, crash-marker matrix, concurrency/isolation matrix and final related-work integration. |

## Decision

The project is not yet ready for a CCF-C full-paper submission claim. The next step is a group-commit overhead breakdown, followed by overlapping-group concurrency and crash-marker recovery. A successful paper can still present the design as a durability-cost reduction with an explicit latency tradeoff if that tradeoff is stable and well explained.
