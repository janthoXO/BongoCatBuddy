use super::hash;

const REG: &str = r"HKCU\Software\Irox Games\BongoCat";

/// None: reg says no, which for a query means there is no such value.
fn reg(args: &[&str]) -> Result<Option<String>, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| e.to_string())?;
    Ok(out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned()))
}

fn run(args: &[&str]) -> Result<(), String> {
    reg(args)?.map(drop).ok_or_else(|| format!("reg {} failed", args[0]))
}

/// None: no such value.
pub fn read(key: &str) -> Result<Option<String>, String> {
    let name = format!("{key}_h{}", hash(key));
    let Some(out) = reg(&["query", REG, "/v", &name])? else { return Ok(None) };
    // an int, shown as hex
    if let Some(l) = out.lines().find(|l| l.contains("REG_DWORD")) {
        let int = l.split_whitespace().last().and_then(|v| u32::from_str_radix(v.strip_prefix("0x")?, 16).ok());
        return int.map(|v| Some((v as i32).to_string())).ok_or_else(|| format!("{name}: not readable"));
    }
    let bytes = out.lines().find(|l| l.contains("REG_BINARY")).and_then(|l| {
        let hex = l.split_whitespace().last()?;
        (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()
    });
    let mut bytes = bytes.ok_or_else(|| format!("{name}: not readable"))?;
    bytes.pop_if(|b| *b == 0);
    String::from_utf8(bytes).map(Some).map_err(|e| e.to_string())
}

/// Everything stored, one "name type value" a line.
pub fn dump() -> Option<String> {
    reg(&["query", REG]).ok()?
}

pub fn write(key: &str, value: &str) -> Result<(), String> {
    let name = format!("{key}_h{}", hash(key));
    let hex: String = value.bytes().chain([0]).map(|b| format!("{b:02X}")).collect();
    run(&["add", REG, "/v", &name, "/t", "REG_BINARY", "/d", &hex, "/f"])
}

/// An int 1, or no value at all.
pub fn write_flag(key: &str, on: bool) -> Result<(), String> {
    let name = format!("{key}_h{}", hash(key));
    if on {
        run(&["add", REG, "/v", &name, "/t", "REG_DWORD", "/d", "1", "/f"])
    } else {
        run(&["delete", REG, "/v", &name, "/f"])
    }
}
