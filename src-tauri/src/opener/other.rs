use std::io;
use std::path::Path;
use std::process::Command;

pub fn open(target: &str) -> io::Result<()> {
    Command::new("xdg-open").arg(target).spawn().map(drop)
}

/// No common way to select a file, so this opens its folder.
pub fn reveal(file: &Path) -> io::Result<()> {
    Command::new("xdg-open").arg(file.parent().unwrap_or(file)).spawn().map(drop)
}
