use super::hash;

const REG: &str = r"HKCU\Software\Irox Games\BongoCat";

fn reg(args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("reg: {}", out.status))
    }
}

pub fn read(key: &str) -> Option<String> {
    let name = format!("{key}_h{}", hash(key));
    let out = reg(&["query", REG, "/v", &name]).ok()?;
    let hex = out.lines().find(|l| l.contains("REG_BINARY"))?.split_whitespace().last()?;
    let mut bytes = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    bytes.pop_if(|b| *b == 0);
    String::from_utf8(bytes).ok()
}

/// Everything stored, one "name type value" a line.
pub fn dump() -> Option<String> {
    reg(&["query", REG]).ok()
}

pub fn write(key: &str, value: &str) -> Result<(), String> {
    let name = format!("{key}_h{}", hash(key));
    let hex: String = value.bytes().chain([0]).map(|b| format!("{b:02X}")).collect();
    reg(&["add", REG, "/v", &name, "/t", "REG_BINARY", "/d", &hex, "/f"]).map(|_| ())
}
