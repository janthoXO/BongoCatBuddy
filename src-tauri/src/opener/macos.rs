use std::io;
use std::path::Path;
use std::process::Command;

pub fn open(target: &str) -> io::Result<()> {
    Command::new("open").arg(target).spawn().map(drop)
}

/// Revealed, not its folder opened: macOS takes the log folder (`com.bongocatbuddy.app`) for an app bundle.
pub fn reveal(file: &Path) -> io::Result<()> {
    Command::new("open").arg("-R").arg(file).spawn().map(drop)
}
