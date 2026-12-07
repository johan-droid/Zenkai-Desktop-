//! Library facade for `zenkai-ui`.
//!
//! The crate's binary (`main.rs`) keeps its own private `mod` tree; this lib
//! target exists only so out-of-crate consumers (the cargo-fuzz harness in
//! `rust/fuzz`) can link against the novel parser without changing how the
//! binary is built.

pub mod novel;
