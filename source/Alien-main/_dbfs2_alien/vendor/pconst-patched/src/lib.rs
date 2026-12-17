// #![feature(offset_of)]
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub use consts::*;

#[path = "aux_mod.rs"]
pub mod aux;
mod consts;
pub mod epoll;
pub mod io;
pub mod ipc;
pub mod net;
pub mod signal;
pub mod sys;
pub mod task;
pub mod time;


