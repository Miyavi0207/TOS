# D02 pressure-flush interaction evidence

Selector 44 (`ce_pressure_257`) passed in the isolated QEMU durable-shadow environment.

| observation | result |
|---|---|
| dirty high-water mark reached | PASS |
| pressure flush fired | PASS, `pressure_delta=1` |
| oldest victim selected | PASS, `victim=2` |
| no silent bypass before old dirty epoch was handled | PASS, `bypass=0` at pressure point |
| fsync/readback/space accounting | PASS |

The run shows pressure flush can reduce dirty bytes before the next fsync, while preserving readback and allocation accounting. It does not yet prove an explicit `ce_commit_group` call cannot race with pressure flush. That overlap remains open under D08. Raw log is in `raw/D02-pressure/pressure.log`.
