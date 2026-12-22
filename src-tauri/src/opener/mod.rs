//! Hands links and files to the system.

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "other.rs")]
mod os;

/// `open(target)` opens a URL or folder with the default handler,
/// `reveal(file)` shows a file in the file manager.
pub use os::{open, reveal};
