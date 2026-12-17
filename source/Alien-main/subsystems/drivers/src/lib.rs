#![no_std]
extern crate alloc;

pub mod blkstat;
/// M1.5 崩溃注入与易失/持久双镜像模型（见模块文档）。
pub mod crash;
pub mod block_device;
pub mod gpu;
pub mod hal;
pub mod input;
pub mod net;
pub mod rtc;
pub mod uart;
