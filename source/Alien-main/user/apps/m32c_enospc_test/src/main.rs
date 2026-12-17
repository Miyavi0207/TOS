#![no_main]
#![no_std]

extern crate alloc;

use alloc::{string::{String, ToString}, vec::Vec};
use Mstd::{
    fs::{close, open, write, OpenFlags},
    println,
};

const ENOSPC: isize = 28;

#[no_mangle]
fn main(_argc: usize, _argv: Vec<String>) -> isize {
    let payload = [0x5au8; 32];
    let mut created = 0usize;

    // A fresh, deliberately small DBFS image is supplied by the QEMU runner.
    // Small files exhaust metadata/data pages before reaching the per-file size limit.
    for i in 0..10_000usize {
        let mut path = String::from("/dbfs/m32c-full-");
        path.push_str(&i.to_string());
        path.push('\0');

        let fd = open(
            path.as_str(),
            OpenFlags::O_CREAT | OpenFlags::O_EXCL | OpenFlags::O_RDWR,
        );
        if fd < 0 {
            let pass = fd == -ENOSPC;
            println!(
                "[m32c-enospc] op=open files={} ret={} expect=-28(ENOSPC) result={}",
                created,
                fd,
                if pass { "PASS" } else { "FAIL" }
            );
            return if pass { 0 } else { -1 };
        }

        let n = write(fd as usize, &payload);
        let _ = close(fd as usize);
        if n < 0 {
            let pass = n == -ENOSPC;
            println!(
                "[m32c-enospc] op=write files={} ret={} expect=-28(ENOSPC) result={}",
                created,
                n,
                if pass { "PASS" } else { "FAIL" }
            );
            return if pass { 0 } else { -1 };
        }
        created += 1;
        if created % 100 == 0 {
            println!("[m32c-enospc] progress files={}", created);
        }
    }

    println!("[m32c-enospc] FAIL no ENOSPC after {} files", created);
    -1
}
