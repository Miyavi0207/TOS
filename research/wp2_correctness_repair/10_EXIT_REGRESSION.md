# Scheduler exit regression and E4 rerun

The first SMP4 handoff run was interrupted after wait4 hit an Arc reference-count assertion. Its partial logs are retained in evidence/e4-handoff-interrupted and must not be pooled with the replacement run.

The scheduler now releases a zombie's kernel stack after switching back to its scheduler stack. Reference counts are no longer asserted at wait/reap. A separate regression exposed zero-length user buffers being aligned down and queried despite having length zero. transfer_buffer now returns an empty vector immediately for that case.

The exploratory SMP4 exit regression passed 20/20 (k=8, c=4/8, both modes, five boots each). Kernel SHA256 d0893bb9484fe32703100de1d1cece3d4ad1ea1b3c37413fe7d97d09b13769b9. This is a regression test, not the formal E4 result. Formal E4 uses this kernel and the preregistered windows.
