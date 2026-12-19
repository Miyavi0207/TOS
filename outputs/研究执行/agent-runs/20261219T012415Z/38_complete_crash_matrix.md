# Complete crash matrix summary

## Matrix

| scope | fault point | group sizes or members | result |
|---|---|---|---|
| CE_GROUP | data barrier | 2, 4, 8, 16 inode cells | OLD, no ticket, PASS |
| CE_GROUP | commit metadata barrier | 2, 4, 8, 16 inode cells | NEW, valid ticket, PASS |
| application marker | data barrier | 8 data plus marker | OLD×9, ticket invalid, PASS |
| application marker | commit metadata barrier | 8 data plus marker | NEW×9, ticket valid, PASS |
| transaction matrix | uncommitted and pre-data flush | two values | OLD/OLD, PASS |
| transaction matrix | data barrier | two values | OLD/OLD, PASS |
| transaction matrix | commit barrier | two values | NEW/NEW, PASS |
| transaction matrix | commit returned | two values | NEW/NEW, PASS |
| overlap | shared inode conflict | 3 and 5 inode probes | uniform generations, PASS |

The expanded 4/8/16 group crash matrix has 18/18 PASS across three repeats per cell. The complete observed outcomes are OLD or NEW with no MIXED result. All results are inside the QEMU durable-shadow model.
