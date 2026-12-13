//! truekeys-host: what the keyboard & mouse controls need from Windows and from the game image.
//!
//! Ported from TrueKeys 0.1.6 (https://github.com/FiveNine/truekeys, MIT, see
//! `crates/truekeys/LICENSE`). Differences from upstream: [`win`] and [`log`] are VIgilante's,
//! the folder is given by the layer ([`sys::set_dir`]), and its allocator, C memory functions
//! and write watchpoints are left out.

#![no_std]

extern crate alloc;

pub mod fs;
pub mod hook;
pub mod lock;
pub mod native;
pub mod log;
pub mod win;

pub mod game;
pub mod hash;
pub mod hooks;
pub mod keys;
pub mod os;
pub mod sys;
pub mod unbound;
