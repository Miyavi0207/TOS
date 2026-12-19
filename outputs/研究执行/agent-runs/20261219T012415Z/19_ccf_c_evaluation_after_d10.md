# CCF-C full-paper evaluation after D10

## Verdict

The paper evidence is now credible for a narrow crash-consistent cross-inode commit mechanism, but it is not yet ready to claim a general OS transaction layer.

## Updated assessment

- Correctness: strong for the tested sequential crash model. D10 covers the D09 application shape with eight data files plus a marker. Both data-barrier and metadata-commit recovery produce a uniform nine-member generation.
- Performance: partial-risk. D07 shows fewer device requests and flushes for grouped commit. D09 shows higher application latency, and D08 identifies the commit phase as the dominant overhead. The paper must report this tradeoff.
- Novelty: partial. The defensible contribution is a ticketed cross-inode durability protocol with an explicit recovery oracle and measured device-work reduction. A broad claim that the whole OS provides database-level transactions is still too strong.
- Reproducibility: near-ready. Source selectors, scripts, raw logs, hashes, and build features are preserved. The current run is single-hart and QEMU-shadow based.

## CCF-C full-paper status

**Promising, with two blocking evidence gaps.** Before submission, add a real SMP/concurrent-caller test and either a physical-device crash experiment or a clear limitations section with a planned validation path. The manuscript should include the negative latency result instead of presenting grouped commit as an unconditional speedup.

## Next step

Run the concurrent caller matrix with at least two harts and overlapping groups. Then update the paper's protocol and evaluation sections from the observed lock/serialization behavior.
