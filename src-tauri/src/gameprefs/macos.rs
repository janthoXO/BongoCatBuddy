const DOMAIN: &str = "com.Irox-Games.BongoCat";

pub fn read(key: &str) -> Option<String> {
    let out = std::process::Command::new("defaults").args(["read", DOMAIN, key]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Everything stored, one "key = value;" a line.
pub fn dump() -> Option<String> {
    let out = std::process::Command::new("defaults").args(["read", DOMAIN]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn write(key: &str, value: &str) -> Result<(), String> {
    let st = std::process::Command::new("defaults")
        .args(["write", DOMAIN, key, "-string", value])
        .status()
        .map_err(|e| e.to_string())?;
    st.success().then_some(()).ok_or_else(|| format!("defaults write: {st}"))
}
