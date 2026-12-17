//! 顺序写对照实验（M0 第二组）：1×4 KiB / 8×4 KiB / 1×32 KiB。
//!
//! ## 为什么要有这个模块
//! `dbfs_selftest` 的 part 5 只能给"一次写"一个数；要判断 CE（提交 epoch 化）值不值得做，
//! 必须看**放大如何随提交次数增长**。所以这里按"每次 write 取增量"的方式记录，
//! 而不是只报最终累计。
//!
//! ## 怎么选负载（不改 DBFS2，也不加命令行解析）
//! 用**第一块（未使用的）virtio-blk 盘的容量**当选择器：
//!   1 MiB -> A（1×4 KiB）  2 MiB -> B（8×4 KiB）  3 MiB -> C（1×32 KiB）
//! 理由：容量信息由 QEMU 的 `-drive` 直接决定，配套脚本可以一组一组地换，
//! 不需要为每个负载重新编译，也不需要改内核命令行解析。
//!
//! ## 每次运行都从**同一初始镜像**开始
//! 每组实验由脚本清零 `tools/dbfs.img` 后单独 boot（5 次重复），保证 JammDB 的页分配状态一致。
//!
//! ## 输出协议（供宿主机脚本解析）
//! `[bench] ROW wl=<A|B|C> op=<create|write1..write8|close|fsync> user=<n> a_calls=.. ... us=..`
//! 末尾打印 `[bench] DONE`，脚本据此结束 QEMU，避免靠固定 sleep。
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use vfscore::dentry::VfsDentry;
use vfscore::file::VfsFile;
use vfscore::inode::VfsInode;
use vfscore::utils::{VfsNodePerm, VfsNodeType};

use devices::blkstat::{self, Totals};
use platform::config::CLOCK_FREQ;
use timer::read_timer;

const WORKLOAD_A: usize = 1; // 1 x 4 KiB
const WORKLOAD_B: usize = 2; // 8 x 4 KiB，每次 write 各自提交
const WORKLOAD_C: usize = 3; // 1 x 32 KiB

fn wl_name(sel: usize) -> &'static str {
    match sel {
        WORKLOAD_A => "A",
        WORKLOAD_B => "B",
        WORKLOAD_C => "C",
        _ => "?",
    }
}

/// 把一个操作的增量打印成一行（字段顺序固定，脚本按 key=value 解析）。
fn row(wl: &str, op: &str, user: usize, d: &Totals, us: usize) {
    println!(
        "[bench] ROW wl={} op={} user={} a_calls={} a_bytes={} a_rcalls={} a_rbytes={} \
b_hit_r={} b_miss_r={} b_rsec={} b_hit_w={} b_miss_w={} b_rmw={} b_wsec={} \
c_rreq={} c_rsec={} c_wreq={} c_wsec={} d_rreq={} d_rsec={} d_wreq={} d_wsec={} d_flush={} us={}",
        wl,
        op,
        user,
        d.a_calls,
        d.a_bytes,
        d.a_rcalls,
        d.a_rbytes,
        d.b_hit_r,
        d.b_miss_r,
        d.b_rsec,
        d.b_hit_w,
        d.b_miss_w,
        d.b_rmw,
        d.b_wsec,
        d.c_rreq,
        d.c_rsec,
        d.c_wreq,
        d.c_wsec,
        d.d_rreq,
        d.d_rsec,
        d.d_wreq,
        d.d_wsec,
        d.d_flush,
        us
    );
}

/// 在给定窗口内执行一次操作并打印增量。
fn window<F: FnOnce() -> usize>(wl: &str, op: &str, f: F) {
    let before = blkstat::totals();
    let t0 = read_timer();
    let user = f();
    let t1 = read_timer();
    let after = blkstat::totals();
    let d = blkstat::delta(&before, &after);
    let us = t1.wrapping_sub(t0) * 1_000_000 / CLOCK_FREQ;
    row(wl, op, user, &d, us);
}

pub fn run(root_dentry: Arc<dyn VfsDentry>) {
    // 选择器：第一块 virtio-blk 的容量（单位 512B 扇区）
    let sel = devices::first_disk_mib();
    let wl = wl_name(sel);
    println!(
        "[bench] ============ seqbench begin: selector={} MiB -> workload {} ============",
        sel, wl
    );
    if sel == 0 {
        println!("[bench] ERROR: no selector disk (1/2/3 MiB); skip");
        println!("[bench] DONE");
        return;
    }

    let root = match root_dentry.inode() {
        Ok(r) => r,
        Err(_) => {
            println!("[bench] ERROR: cannot get /dbfs root inode");
            println!("[bench] DONE");
            return;
        }
    };
    let perm = VfsNodePerm::from_bits_truncate(0o666);
    let wl_s = String::from(wl);

    // ---- 建文件（单独记账：这是"元数据提交"的固定成本） ----
    let mut created: Option<Arc<dyn VfsInode>> = None;
    window(&wl_s, "create", || {
        match root.create("bench.bin", VfsNodeType::File, perm, None) {
            Ok(f) => {
                created = Some(f);
                0
            }
            Err(_) => 0,
        }
    });
    let Some(f) = created else {
        println!("[bench] ERROR: create bench.bin failed");
        println!("[bench] DONE");
        return;
    };

    // ---- 写负载 ----
    // 用堆分配，避免 32 KiB 数组压内核栈
    let payload4k: Vec<u8> = alloc::vec![0x5au8; 4096];
    let payload32k: Vec<u8> = alloc::vec![0x5au8; 32 * 1024];
    match sel {
        WORKLOAD_A => {
            window(&wl_s, "write1", || {
                f.write_at(0, &payload4k).unwrap_or(0)
            });
        }
        WORKLOAD_B => {
            for i in 0..8usize {
                let off = (i * 4096) as u64;
                let op = {
                    let mut s = String::new();
                    s.push_str("write");
                    let n = i + 1;
                    // 手工十进制，避免依赖 format 分配
                    if n >= 10 {
                        s.push('1');
                    }
                    s.push((b'0' + (n % 10) as u8) as char);
                    s
                };
                window(&wl_s, &op, || f.write_at(off, &payload4k).unwrap_or(0));
            }
        }
        WORKLOAD_C => {
            window(&wl_s, "write1", || {
                f.write_at(0, &payload32k).unwrap_or(0)
            });
        }
        _ => {}
    }

    // ---- close / fsync：按用户要求单独列出，不混入上面的写窗口 ----
    // 说明：vfscore 的默认 `flush/fsync` 就是 `Ok(())`，DBFS2 也没有覆写，
    // 所以这两个窗口的计数预期为全 0 —— 这本身就是"fsync 是空操作"的证据。
    window(&wl_s, "fsync", || {
        let _ = f.fsync();
        0
    });
    window(&wl_s, "close", || {
        let _ = f.flush();
        0
    });

    println!("[bench] ============ seqbench end: workload {} ============", wl);
    println!("[bench] DONE");
}
