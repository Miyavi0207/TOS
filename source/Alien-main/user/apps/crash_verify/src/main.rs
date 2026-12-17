#![no_main]
#![no_std]
#![allow(unused)]

// crash_verify：已提交数据持久性测试 · 阶段 2（重启后校验）。
//
// 用法：crash_verify <base>
//   base = "/dbfs"（持久化后端下，重启后数据应从 virtio-blk 盘读回）
//
// 功能：重启后重新挂载 /dbfs，校验 crash_write 阶段写入的文件是否完整可读。
//   - 若文件内容与预期一致 → 表明已提交数据在本次退出/强杀后跨重启保留
//   - 此测试不在事务中途断电，不能单独证明崩溃一致性
//
// 一致性结论需要额外的事务中途故障注入和状态 oracle；该程序只检查已提交数据。

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use Mstd::{
    fs::{close, open, read, seek, OpenFlags},
    println,
};

const N_FILES: usize = 8;
const FILE_PREFIX: &str = "crash";

fn path_of(base: &str, i: usize) -> String {
    let mut p = String::from(base);
    p.push('/');
    p.push_str(FILE_PREFIX);
    p.push_str(&i.to_string());
    p.push('\0');
    p
}

// 与 crash_write 相同的可预测内容
fn expected_val(i: usize, offset: usize) -> u8 {
    ((i * 37 + offset * 13 + 11) % 251) as u8
}

#[no_mangle]
fn main(_argc: usize, argv: Vec<String>) -> isize {
    let base = if argv.len() > 1 { argv[1].clone() } else { String::from("/dbfs") };
    println!("========== crash_verify @ {} ==========", base);

    let mut ok_files = 0usize;
    let mut bad_files = 0usize;
    let mut missing_files = 0usize;

    for i in 0..N_FILES {
        let p = path_of(&base, i);
        let fd = open(p.as_str(), OpenFlags::O_RDONLY);
        if fd < 0 {
            missing_files += 1;
            println!("CRASH_VERIFY,file{},MISSING", i);
            continue;
        }
        let mut buf = [0u8; 1024];
        let _ = seek(fd as usize, 0, 0);
        let n = read(fd as usize, &mut buf);
        close(fd as usize);

        let mut all_match = n == 1024;
        if all_match {
            for (offset, b) in buf.iter().take(1024).enumerate() {
                if *b != expected_val(i, offset) {
                    all_match = false;
                    break;
                }
            }
        }

        if all_match {
            ok_files += 1;
            println!("CRASH_VERIFY,file{},OK,content intact", i);
        } else {
            bad_files += 1;
            println!("CRASH_VERIFY,file{},CORRUPT,n={}", i, n);
        }
    }

    println!("");
    println!("CRASH_VERIFY,SUMMARY,ok={},corrupt={},missing={}", ok_files, bad_files, missing_files);

    if bad_files == 0 && missing_files == 0 && ok_files == N_FILES {
        println!("PERSISTENCE,PASS,all {} files intact after restart", N_FILES);
        0
    } else {
        println!(
            "PERSISTENCE,FAIL,ok={},corrupt={},missing={}",
            ok_files, bad_files, missing_files
        );
        -1
    }
}
