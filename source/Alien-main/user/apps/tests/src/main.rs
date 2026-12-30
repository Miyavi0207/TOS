#![no_std]
#![no_main]
#![allow(unused)]

#[macro_use]
extern crate Mstd;
extern crate alloc;

use alloc::{string::String, vec::Vec};

mod alloctest;
mod attrtest;
mod dirtest;
mod forktest;
mod group_syscall;
mod linktest;
mod mmmap;
mod pipe;
mod seek;
mod stat;
mod thread_create;
mod timetest;

#[no_mangle]
fn main(_argc: usize, argv: Vec<String>) -> isize {
    argv.iter().for_each(|test_name| {
        println!("run test {}", test_name);
        match test_name.as_str() {
            "help" => {
                println!("test list:");
                println!("alloc_test");
                println!("attr_test[1-2]");
                println!("fork_test");
                println!("link_test");
                println!("mmap_test");
                println!("pipe_test[1-2]");
                println!("seek_test");
                println!("stat_test");
                println!("dir_test");
                println!("dbfs_test");
                println!("dbfs_crud");
                println!("time_test");
                println!("thread_test1");
                println!("dbfs_group_syscall");
                println!("dbfs_group_syscall_e2e");
            }
            "time_test" => {
                timetest::time_test();
            }
            "dir_test" => {
                dirtest::dir_test();
            }
            "dbfs_test" => {
                // 单独跑 DBFS2（/dbfs）读写，绕开 fat32_test 里 list() 触发的
                // 内核未实现 syscall(id=1000) panic。
                dirtest::dbfs_test();
            }
            "dbfs_crud" => {
                // DBFS2 完整 增 删 改 查 演示（面向老师展示）。
                dirtest::dbfs_crud();
            }
            "alloc_test" => {
                alloctest::alloc_test();
            }
            "attr_test1" => {
                attrtest::attr_test1();
            }
            "attr_test2" => {
                attrtest::attr_test2();
            }
            "fork_test" => {
                forktest::fork_test();
            }
            "link_test" => {
                linktest::link_test();
            }
            "mmap_test" => {
                mmmap::mmap_test();
            }
            "pipe_test1" => {
                pipe::pipe_test1();
            }
            "pipe_test2" => {
                pipe::pipe_test2();
            }
            "seek_test" => {
                seek::seek_test();
            }
            "stat_test" => {
                stat::stat_test();
            }
            "thread_test1" => {
                thread_create::thread_test1();
            }
            "dbfs_group_syscall" => {
                group_syscall::dbfs_group_syscall();
            }
            "dbfs_group_syscall_e2e" => {
                group_syscall::dbfs_group_syscall_e2e();
            }
            _ => {
                println!("test {} not found", test_name);
            }
        }
    });

    0
}
