//! Alien 中有关进程管理的相关数据结构
//!
//! [`context`] 子模块定义了 Alien 中线程上下文的相关结构.
//! [`cpu`] 子模块中指明了 Alien 中有关进程的系统调用 和 多核的相关支持。
//! [`heap`] 子模块定义了 Alien 记录进程堆空间的相关信息的结构。
//! [`schedule`] 子模块指明了 Alien 中有关 CPU 调度的相关机制
//! [`stack`] 子模块定义了 Alien 中有关内核栈的相关结构。
//! [`task`] 子模块定义了 Alien 中有关进程控制块的定义。
use alloc::{sync::Arc, vec::Vec};
use constants::AlienResult;

pub use cpu::*;
use shim::{KTask, KTaskShim};
use smpscheduler::FifoTask;
use spin::Lazy;
pub use task::{StatisticalData, Task, TaskState};
use timer::get_time_ms;

pub use crate::task::task::FsContext;
use crate::{fs::read_all, task::schedule::schedule_now};

/// Spawn a kernel worker for in-kernel concurrency probes.
///
/// The wrapper keeps the existing kthread construction private while allowing
/// storage tests to create independent task contexts.
pub fn spawn_kernel_thread(func: fn(), name: &str) -> AlienResult<()> {
    kthread::ktread_create(func, name)
}

mod context;
mod control;
mod cpu;
/// Phase 8.1：QD=1 异步块设备自检，仅在 `blk_async_test` feature 下编译。
#[cfg(feature = "blk_async_test")]
mod blk_async_test;
mod kthread;
mod resource;
pub mod schedule;
mod stack;
mod task;

/// 初始进程（0号进程）
pub static INIT_PROCESS: Lazy<Arc<Task>> = Lazy::new(|| {
    let mut data = Vec::new();
    read_all("/tests/init", &mut data);
    assert!(data.len() > 0);
    let task = Task::from_elf("/tests/init", data.as_slice()).unwrap();
    Arc::new(task)
});

/// 将初始进程加入进程池中进行调度
pub fn init_task() {
    #[cfg(feature = "ce_default_on")]
    {
        // vfs::init_filesystem() has completed before init_task(), so the
        // experiment switch applies to the DBFS mount used by user workloads.
        dbfs2_adapter::dbfs_ce_set_enabled(true);
        println!("[ce-default] enabled=true");
    }
    kthread::ktread_create(kthread_init, "kthread_test").unwrap();
    // Phase 8.2 异步块设备自检（`blk_async_test` feature）必须**独占**块设备：
    // 否则并发运行的 INIT 用户态进程会走 `BlockDevice::read`（同步 virtio-blk 读），
    // 与在飞异步请求共享同一 virtqueue，触发 R4「sync+async 同时 in-flight」→ virtqueue 楔死 → EIO。
    // 因此自检构建下不启动 INIT，仅保留 kthread_init（块设备自检）及其 worker，满足 R4 隔离。
    // `fsync_test` 与 `blk_async_test` 同理：测量构建下不启动 INIT。
    // 理由不是"隔离块设备"，而是本机没有 `/tests/init`（源码包不含 initrd），
    // `INIT_PROCESS` 的 `assert!(data.len() > 0)` 会直接 panic，导致 kthread 永不被调度。
    #[cfg(not(any(feature = "blk_async_test", feature = "fsync_test")))]
    {
        let task = INIT_PROCESS.clone();
        GLOBAL_TASK_MANAGER.add_task(Arc::new(FifoTask::new(task)));
    }
    println!("Init task success");
}

fn kthread_init() {
    println!("kthread_init start...");
    // Phase 8.1：必须在 task 上下文里跑，否则 async 会静默降级成同步读。
    #[cfg(feature = "blk_async_test")]
    blk_async_test::run();
    // M1.1 验收：必须在 task 上下文里跑（要 `current_task()` 的 fd 表）。
    #[cfg(feature = "fsync_test")]
    crate::fs::fsync_test::run();
    let mut time = get_time_ms();
    loop {
        let now = get_time_ms();
        if now - time > 1000 {
            // println!("kthread_init tick at {}", now);
            time = now;
        }
        do_suspend();
    }
}

impl KTask for Task {
    fn to_wait(&self) {
        self.update_state(TaskState::Waiting)
    }
    fn to_wakeup(&self) {
        self.update_state(TaskState::Ready)
    }
    fn have_signal(&self) -> bool {
        self.access_inner().signal_receivers.lock().have_signal()
    }
}
pub struct DriverTaskImpl;
impl KTaskShim for DriverTaskImpl {
    fn take_current_task(&self) -> Option<Arc<dyn KTask>> {
        take_current_task().map(|t| t as Arc<dyn KTask>)
    }

    fn current_task(&self) -> Option<Arc<dyn KTask>> {
        let task = current_task();
        task.map(|t| t.clone() as Arc<dyn KTask>)
    }
    fn put_task(&self, task: Arc<dyn KTask>) {
        let task = task.downcast_arc::<Task>().map_err(|_| ()).unwrap();
        GLOBAL_TASK_MANAGER.add_task(Arc::new(FifoTask::new(task)));
    }
    fn suspend(&self) {
        do_suspend();
    }

    fn schedule_now(&self, task: Arc<dyn KTask>) {
        schedule_now(task.downcast_arc::<Task>().map_err(|_| ()).unwrap());
    }
    fn transfer_ptr_raw(&self, ptr: usize) -> usize {
        let task = current_task().unwrap();
        task.transfer_raw(ptr)
    }
    fn transfer_buf_raw(&self, src: usize, size: usize) -> Vec<&mut [u8]> {
        let task = current_task().unwrap();
        task.transfer_buffer(src as *const u8, size)
    }
}

// online test has no sort.src
// pub static SORT_SRC: &[u8] = include_bytes!("../../../tests/testbin-second-stage/sort.src");
