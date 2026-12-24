//! Everything specific to the `claude` CLI, kept in one place so another agent backend can sit beside it later.
pub mod cli_version;
pub mod compat;
pub mod container;
pub mod env;
pub mod models;
pub mod perm;
pub mod process;
pub mod protocol;
