use std::io;
use std::path::Path;
use std::process::Command;

pub fn open(target: &str) -> io::Result<()> {
    Command::new("explorer").arg(target).spawn().map(drop)
}

pub fn reveal(file: &Path) -> io::Result<()> {
    Command::new("explorer").arg(format!("/select,{}", file.display())).spawn().map(drop)
}
