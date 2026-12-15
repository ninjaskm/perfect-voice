//! Windows shell around the DSP core: device selection, format
//! conversion and the WASAPI routing loop.
//!
//! Everything except `windows` is pure logic with unit tests, so it
//! builds and is verified on any platform. The COM/WASAPI layer only
//! exists on Windows. See docs/specs/SPEC-002-wasapi-vb-cable-routing.md.

pub mod cli;
pub mod convert;
pub mod device;
pub mod icon;
pub mod pipeline;
pub mod settings;
pub mod shared;
pub mod watchdog;

#[cfg(windows)]
pub mod gui;
#[cfg(windows)]
pub mod windows;
