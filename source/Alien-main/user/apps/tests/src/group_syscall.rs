use Mstd::syscall::{
    sys_dbfs_cancel, sys_dbfs_reserve, sys_dbfs_validate,
};

/// User-mode smoke test for the production 2010-2013 DBFS2 ABI.
/// It exercises pointer copying, reservation ownership, cancellation and the
/// durable-ticket validation path without claiming a full commit experiment.
pub fn dbfs_group_syscall() -> isize {
    let inos = [2u64, 3u64];
    let ticket = 0x4450_5346_5353_4d01u64;

    let reserved = sys_dbfs_reserve(ticket, inos.as_ptr(), inos.len());
    assert_eq!(reserved, 0, "reserve syscall failed: {}", reserved);

    let cancelled = sys_dbfs_cancel(ticket);
    assert_eq!(cancelled, 0, "cancel syscall failed: {}", cancelled);

    let valid = sys_dbfs_validate(ticket, inos.as_ptr(), inos.len());
    assert_eq!(valid, 0, "cancelled ticket unexpectedly validates: {}", valid);

    println!(
        "DBFS_GROUP_SYSCALL_SMOKE PASS reserve={} cancel={} validate={}",
        reserved, cancelled, valid
    );
    0
}
