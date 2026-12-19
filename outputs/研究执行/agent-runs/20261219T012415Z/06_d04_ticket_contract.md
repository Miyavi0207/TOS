# D04 ticket contract evidence

- Source patch added `ce_group_ticket_validate(ticket, inos)` to DBFS2 and adapter.
- Validation checks version byte, record length, exact inode membership, duplicate inode rejection and non-zero epoch numbers.
- Selector 114 was compiled in the isolated GitHub source copy and run under QEMU durable-shadow.

| check | result |
|---|---|
| zero ticket rejected | PASS |
| duplicate inode group rejected | PASS |
| two 4 KiB writes committed | PASS |
| exact ticket payload validated | PASS |
| wrong member set rejected | PASS |

Raw log: `raw/D04-contract/contract.log`. This remains a durability-decision check. It does not establish isolation or physical power-loss safety.
