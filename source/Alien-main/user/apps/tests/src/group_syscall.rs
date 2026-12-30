use Mstd::syscall::{
    sys_dbfs_cancel, sys_dbfs_commit, sys_dbfs_reserve, sys_dbfs_validate,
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

/// User-mode end-to-end reserve -> commit -> validate path for syscall 2011.
/// The inode numbers are deliberately fixed so the QEMU run is reproducible.
/// This test is separate from the historical cancel smoke test because it
/// requires a booted DBFS2 instance with the corresponding metadata available.
pub fn dbfs_group_syscall_e2e() -> isize {
    let inos = [2u64, 3u64];
    let ticket = 0x4450_5346_5353_4d02u64;

    let reserved = sys_dbfs_reserve(ticket, inos.as_ptr(), inos.len());
    if reserved != 0 {
        println!("DBFS_GROUP_SYSCALL_E2E FAIL reserve={}", reserved);
        return reserved;
    }

    let committed = sys_dbfs_commit(ticket, inos.as_ptr(), inos.len());
    let valid = sys_dbfs_validate(ticket, inos.as_ptr(), inos.len());
    if committed == 0 && valid == 1 {
        println!(
            "DBFS_GROUP_SYSCALL_E2E PASS reserve={} commit={} validate={}",
            reserved, committed, valid
        );
        return 0;
    }

    // A failed or unknown commit must leave an explicit trail in the log. The
    // cancel is best effort because UNKNOWN deliberately retains ownership.
    let cancelled = sys_dbfs_cancel(ticket);
    println!(
        "DBFS_GROUP_SYSCALL_E2E FAIL reserve={} commit={} validate={} cancel={}",
        reserved, committed, valid, cancelled
    );
    committed
}
