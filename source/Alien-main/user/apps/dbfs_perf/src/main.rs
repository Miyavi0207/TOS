#![no_main]
#![no_std]
#![allow(unused)]

// DBFS2 性能基准（M2）：顺序吞吐 / 随机 IOPS / 延迟 / 扩展性（文件大小·数量·目录深度）。
//
// 计时使用 get_time_of_day；用户态 rdcycle 在本内核配置下会触发异常。
// 输出统一 CSV 行，方便脚本抓取绘图。每个测量跑 REPEAT 次取均值。
//
// 用法：dbfs_perf <base>  其中 base = "/dbfs" 或 "/tests"，做 DBFS2 vs fat32 对照。

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use Mstd::{
    fs::{close, mkdirat, open, read, seek, unlinkat, write, OpenFlags},
    println,
    time::TimeVal,
};

const AT_FDCWD: isize = -100;
const REPEAT: usize = 3; // 每个测量重复次数

// ---- 微秒计时 ----
struct Stopwatch {
    t0: TimeVal,
}

impl Stopwatch {
    fn start() -> Self {
        let t0 = TimeVal::now();
        Self { t0 }
    }
    fn stop(&self) -> usize {
        let t1 = TimeVal::now();
        let start = self.t0.tv_sec * 1_000_000 + self.t0.tv_usec;
        let end = t1.tv_sec * 1_000_000 + t1.tv_usec;
        end.saturating_sub(start)
    }
}

fn path_of(base: &str, sub: &str) -> String {
    let mut p = String::from(base);
    p.push_str("/perf/");
    p.push_str(sub);
    p.push('\0');
    p
}

fn ensure_dir(base: &str) {
    let mut d = String::from(base);
    d.push_str("/perf\0");
    let _ = mkdirat(AT_FDCWD, d.as_str(), OpenFlags::O_RDWR);
}

// ---- 顺序写吞吐 ----
fn seq_write(base: &str, size: usize) {
    ensure_dir(base);
    let p = path_of(base, "seq_w");
    // Keep the userspace stack footprint small; the kernel's default app stack
    // is much smaller than a typical host thread stack.
    let mut buf = [0xabu8; 512];
    let mut total_usec = 0usize;
    for _ in 0..REPEAT {
        let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
        if fd < 0 {
            println!("PERF,seq_write,{},{},ERR,open failed", base, size);
            return;
        }
        let sw = Stopwatch::start();
        let mut written = 0usize;
        while written < size {
            let chunk = core::cmp::min(buf.len(), size - written);
            for i in 0..chunk {
                buf[i] = ((written + i) % 251) as u8;
            }
            let n = write(fd as usize, &buf[..chunk]);
            if n != chunk as isize {
                println!(
                    "PERF,seq_write,{},{},ERR,short write at {}: {} of {} bytes",
                    base, size, written, n, chunk
                );
                close(fd as usize);
                return;
            }
            written += chunk;
        }
        total_usec += sw.stop();
        close(fd as usize);
    }
    let mb = size as f64 / (1024.0 * 1024.0);
    let sec = (total_usec / REPEAT) as f64 / 1_000_000.0;
    println!(
        "PERF,seq_write,{},{},OK,{:.2},MB/s,avg_us={}",
        base, size, mb / sec, total_usec / REPEAT
    );
}

// ---- 顺序读吞吐 ----
fn seq_read(base: &str, size: usize) {
    ensure_dir(base);
    let p = path_of(base, "seq_r");
    let mut buf = [0xabu8; 512];
    // 先写一次
    let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    if fd < 0 {
        println!("PERF,seq_read,{},{},ERR,open failed", base, size);
        return;
    }
    let mut written = 0usize;
    while written < size {
        let chunk = core::cmp::min(buf.len(), size - written);
        for i in 0..chunk {
            buf[i] = ((written + i) % 251) as u8;
        }
        let n = write(fd as usize, &buf[..chunk]);
        if n != chunk as isize {
            println!(
                "PERF,seq_read,{},{},ERR,setup short write {} of {}",
                base, size, n, chunk
            );
            close(fd as usize);
            return;
        }
        written += chunk;
    }
    close(fd as usize);

    let mut total_usec = 0usize;
    let mut rbuf = [0u8; 512];
    for _ in 0..REPEAT {
        let fd = open(p.as_str(), OpenFlags::O_RDONLY);
        if fd < 0 {
            println!("PERF,seq_read,{},{},ERR,reopen failed", base, size);
            return;
        }
        let sw = Stopwatch::start();
        let mut readn = 0usize;
        while readn < size {
            let chunk = core::cmp::min(rbuf.len(), size - readn);
            let r = read(fd as usize, &mut rbuf[..chunk]);
            if r <= 0 {
                println!(
                    "PERF,seq_read,{},{},ERR,short read at {}: {}",
                    base, size, readn, r
                );
                close(fd as usize);
                return;
            }
            for (i, byte) in rbuf[..r as usize].iter().enumerate() {
                if *byte != ((readn + i) % 251) as u8 {
                    println!(
                        "PERF,seq_read,{},{},ERR,content mismatch at {}",
                        base,
                        size,
                        readn + i
                    );
                    close(fd as usize);
                    return;
                }
            }
            if r as usize > chunk {
                println!("PERF,seq_read,{},{},ERR,oversized read {}", base, size, r);
                close(fd as usize);
                return;
            }
            readn += r as usize;
        }
        total_usec += sw.stop();
        close(fd as usize);
    }
    let mb = size as f64 / (1024.0 * 1024.0);
    let sec = (total_usec / REPEAT) as f64 / 1_000_000.0;
    println!(
        "PERF,seq_read,{},{},OK,{:.2},MB/s,avg_us={}",
        base, size, mb / sec, total_usec / REPEAT
    );
}

// ---- 随机写 IOPS ----
fn rand_write(base: &str, size: usize, ops: usize) {
    ensure_dir(base);
    let p = path_of(base, "rand_w");
    let buf = [0x5au8; 512];
    let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    if fd < 0 {
        println!("PERF,rand_write,{},{},ERR,open failed", base, ops);
        return;
    }
    // Pre-size and initialize the file outside the timed random-write window.
    let mut initialized = 0usize;
    while initialized < size {
        let chunk = core::cmp::min(buf.len(), size - initialized);
        let n = write(fd as usize, &buf[..chunk]);
        if n != chunk as isize {
            println!(
                "PERF,rand_write,{},{},ERR,initialization short write {} of {}",
                base, ops, n, chunk
            );
            close(fd as usize);
            return;
        }
        initialized += chunk;
    }
    let mut total_usec = 0usize;
    let mut rng = 0x12345678u64;
    for _ in 0..REPEAT {
        let sw = Stopwatch::start();
        for _ in 0..ops {
            // 伪随机 offset（xorshift）
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let off = (rng % (size as u64 / 512)) as isize * 512;
            if seek(fd as usize, off, 0) < 0 {
                println!("PERF,rand_write,{},{},ERR,seek failed", base, ops);
                close(fd as usize);
                return;
            }
            if write(fd as usize, &buf) != buf.len() as isize {
                println!("PERF,rand_write,{},{},ERR,short write", base, ops);
                close(fd as usize);
                return;
            }
        }
        total_usec += sw.stop();
    }
    let sec = (total_usec / REPEAT) as f64 / 1_000_000.0;
    let iops = ops as f64 / sec;
    println!(
        "PERF,rand_write,{},{},OK,{:.2},IOPS,avg_us={}",
        base, ops, iops, total_usec / REPEAT
    );
    close(fd as usize);
}

// ---- 随机读 IOPS ----
fn rand_read(base: &str, size: usize, ops: usize) {
    ensure_dir(base);
    let p = path_of(base, "rand_r");
    let mut buf = [0x5au8; 512];
    let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    if fd < 0 {
        println!("PERF,rand_read,{},{},ERR,open failed", base, ops);
        return;
    }
    // 先填满
    let mut written = 0usize;
    while written < size {
        let chunk = core::cmp::min(512, size - written);
        let n = write(fd as usize, &buf[..chunk]);
        if n != chunk as isize {
            println!(
                "PERF,rand_read,{},{},ERR,setup short write {} of {}",
                base, ops, n, chunk
            );
            close(fd as usize);
            return;
        }
        written += chunk;
    }
    let mut rbuf = [0u8; 512];
    let mut total_usec = 0usize;
    let mut rng = 0x87654321u64;
    for _ in 0..REPEAT {
        let sw = Stopwatch::start();
        for _ in 0..ops {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let off = (rng % (size as u64 / 512)) as isize * 512;
            if seek(fd as usize, off, 0) < 0 {
                println!("PERF,rand_read,{},{},ERR,seek failed", base, ops);
                close(fd as usize);
                return;
            }
            if read(fd as usize, &mut rbuf) != rbuf.len() as isize {
                println!("PERF,rand_read,{},{},ERR,short read", base, ops);
                close(fd as usize);
                return;
            }
        }
        total_usec += sw.stop();
    }
    let sec = (total_usec / REPEAT) as f64 / 1_000_000.0;
    let iops = ops as f64 / sec;
    println!(
        "PERF,rand_read,{},{},OK,{:.2},IOPS,avg_us={}",
        base, ops, iops, total_usec / REPEAT
    );
    close(fd as usize);
}

// ---- 延迟（单次小写操作，测事务开销）----
fn latency_write(base: &str, ops: usize) {
    ensure_dir(base);
    let p = path_of(base, "lat_w");
    let mut buf = [0x33u8; 64];
    let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR | OpenFlags::O_TRUNC);
    if fd < 0 {
        println!("PERF,latency_write,{},{},ERR,open failed", base, ops);
        return;
    }
    let mut total_usec = 0usize;
    for _ in 0..REPEAT {
        let sw = Stopwatch::start();
        for i in 0..ops {
            let _ = seek(fd as usize, (i % 64) as isize * 64, 0);
            let _ = write(fd as usize, &buf);
        }
        total_usec += sw.stop();
    }
    let avg_usec = (total_usec / REPEAT) as f64 / ops as f64;
    println!(
        "PERF,latency_write,{},{},OK,{:.2},us/op",
        base, ops, avg_usec
    );
    close(fd as usize);
}

// ---- 扩展性：文件数量 ----
fn scale_files(base: &str, n: usize) {
    ensure_dir(base);
    let sw = Stopwatch::start();
    for i in 0..n {
        let mut p = String::from(base);
        p.push_str("/perf/sf_");
        p.push_str(&i.to_string());
        p.push('\0');
        let fd = open(p.as_str(), OpenFlags::O_CREAT | OpenFlags::O_RDWR);
        if fd >= 0 {
            let _ = write(fd as usize, b"x");
            close(fd as usize);
        }
    }
    let u = sw.stop();
    let avg_usec = u as f64 / n as f64;
    println!(
        "PERF,scale_files,{},{},OK,{:.2},us/file,total_us={}",
        base, n, avg_usec, u
    );
}

// ---- 扩展性：目录深度 ----
fn scale_depth(base: &str, depth: usize) {
    ensure_dir(base);
    let mut cur = String::from(base);
    cur.push_str("/perf");
    let sw = Stopwatch::start();
    for i in 0..depth {
        cur.push_str("/d");
        cur.push_str(&i.to_string());
        let mut c = cur.clone();
        c.push('\0');
        let _ = mkdirat(AT_FDCWD, c.as_str(), OpenFlags::O_RDWR);
    }
    let u = sw.stop();
    println!(
        "PERF,scale_depth,{},{},OK,{:.2},us",
        base, depth, u as f64
    );
}

fn reset_heap_stats_window() -> bool {
    let fd = open("/proc/heapstats\0", OpenFlags::O_RDWR);
    if fd < 0 {
        println!("HEAPSTATS,ERR,cannot open /proc/heapstats");
        return false;
    }
    let n = write(fd as usize, b"reset\n");
    close(fd as usize);
    if n != 6 {
        println!("HEAPSTATS,ERR,cannot reset peak window, write={}", n);
        false
    } else {
        true
    }
}

fn print_heap_stats() {
    let fd = open("/proc/heapstats\0", OpenFlags::O_RDONLY);
    if fd < 0 {
        println!("HEAPSTATS,ERR,cannot reopen /proc/heapstats");
        return;
    }
    let mut buf = [0u8; 512];
    let n = read(fd as usize, &mut buf);
    close(fd as usize);
    if n <= 0 {
        println!("HEAPSTATS,ERR,read={}", n);
        return;
    }
    if let Ok(stats) = core::str::from_utf8(&buf[..n as usize]) {
        println!("HEAPSTATS,BEGIN");
        for line in stats.lines() {
            println!("HEAPSTATS,{}", line);
        }
        println!("HEAPSTATS,END");
    } else {
        println!("HEAPSTATS,ERR,invalid utf8");
    }
}

#[no_mangle]
fn main(_argc: usize, argv: Vec<String>) -> isize {
    let base = if argv.len() > 1 {
        argv[1].clone()
    } else {
        String::from("/dbfs")
    };
    println!("========== DBFS2 性能基准 @ {} ==========", base);
    let heap_window = reset_heap_stats_window();
    if heap_window {
        println!("HEAPSTATS,WINDOW_START,base={}", base);
    }

    // 顺序吞吐：文件大小扫描
    // Keep this exploratory QEMU profile bounded; larger host-backed FAT
    // writes are prohibitively slow under the current single-core emulator.
    let sizes = [4096usize, 65536];
    for &s in &sizes {
        println!("PERF,progress,seq_write,{},{}", base, s);
        seq_write(&base, s);
    }
    for &s in &sizes {
        println!("PERF,progress,seq_read,{},{}", base, s);
        seq_read(&base, s);
    }

    // 随机 IOPS
    println!("PERF,progress,rand_write,{}", base);
    rand_write(&base, 262144, 100);
    println!("PERF,progress,rand_read,{}", base);
    rand_read(&base, 262144, 100);

    // 延迟
    println!("PERF,progress,latency_write,{}", base);
    latency_write(&base, 100);

    // 扩展性
    let counts = [10usize, 30];
    for &n in &counts {
        println!("PERF,progress,scale_files,{},{}", base, n);
        scale_files(&base, n);
    }
    for &d in &[1usize, 8] {
        println!("PERF,progress,scale_depth,{},{}", base, d);
        scale_depth(&base, d);
    }

    if heap_window {
        print_heap_stats();
    }

    println!("========== DBFS2 性能基准完成 ==========");
    0
}
