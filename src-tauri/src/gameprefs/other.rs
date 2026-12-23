pub fn read(_key: &str) -> Result<Option<String>, String> {
    Err("unsupported".into())
}

pub fn dump() -> Option<String> {
    None
}

pub fn write(_key: &str, _value: &str) -> Result<(), String> {
    Err("unsupported".into())
}

pub fn write_flag(_key: &str, _on: bool) -> Result<(), String> {
    Err("unsupported".into())
}
