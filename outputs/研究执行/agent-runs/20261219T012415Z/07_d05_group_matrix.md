# D05 expanded cross-inode crash matrix

The isolated source copy added selectors for group sizes 4, 8 and 16. Each case seeded OLD values in all members, wrote NEW values, injected a QEMU durable-shadow crash at either the data barrier or the commit metadata barrier, restored the durable shadow, and ran a separate read-only oracle.

| group size | data barrier | commit metadata barrier |
|---:|---|---|
| 4 | OLD/NO-TICKET, PASS | NEW/TICKET, PASS |
| 8 | OLD/NO-TICKET, PASS | NEW/TICKET, PASS |
| 16 | OLD/NO-TICKET, PASS | NEW/TICKET, PASS |

**Result 6/6 PASS.** The oracle observed all members in one complete generation and validated the ticket for the NEW cases. No mixed generations were observed.

Raw serial logs and pre-restore hashes are in `raw/D05-group-matrix/`. The model remains QEMU durable-shadow, with one run per cell. It is not a physical power-loss result and has no torn-sector repetition yet.
