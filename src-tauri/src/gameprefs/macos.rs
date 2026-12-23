const DOMAIN: &str = "com.Irox-Games.BongoCat";

fn defaults(args: &[&str]) -> Result<std::process::Output, String> {
    std::process::Command::new("defaults").args(args).output().map_err(|e| e.to_string())
}

fn run(args: &[&str]) -> Result<(), String> {
    let out = defaults(args)?;
    out.status.success().then_some(()).ok_or_else(|| format!("defaults {}: {}", args[0], out.status))
}

/// None: no such key.
pub fn read(key: &str) -> Result<Option<String>, String> {
    let out = defaults(&["read", DOMAIN, key])?;
    Ok(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// Everything stored, one "key = value;" a line.
pub fn dump() -> Option<String> {
    let out = defaults(&["read", DOMAIN]).ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn write(key: &str, value: &str) -> Result<(), String> {
    run(&["write", DOMAIN, key, "-string", value])
}

/// An int 1, or no key at all.
pub fn write_flag(key: &str, on: bool) -> Result<(), String> {
    if on { run(&["write", DOMAIN, key, "-int", "1"]) } else { run(&["delete", DOMAIN, key]) }
}
