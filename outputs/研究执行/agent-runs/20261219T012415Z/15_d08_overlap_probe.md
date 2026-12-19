# D08 overlapping group and ticket reuse probe

A three-file sequential interleaving was executed in a fresh QEMU image.

1. Seed A/B/C with one group commit.
2. Commit A/B as an overlapping subgroup.
3. Commit A/C as a second overlapping subgroup.
4. Reuse the second ticket and require rejection.
5. Commit the retained epochs with a fresh ticket and verify all files.

Result: `seed=true overlap_ab=true overlap_ac=true duplicate_rejected=true cleanup=true readback=true VERDICT=PASS`.

This closes sequential membership and ticket-reuse behavior. It does not establish concurrent multi-hart isolation because the guest remains one hart and the calls are serialized.
