//! CPU reference implementations of every compute template.
//!
//! Used by the coordinator (honeypot answers, correctness tests) and compiled
//! to WebAssembly as the fallback for devices without WebGPU.

pub mod nn;
pub mod pi;
pub mod pt;
pub mod rng;
pub mod sw;
