pub fn read(_key: &str) -> Option<String> {
    None
}

pub fn dump() -> Option<String> {
    None
}

pub fn write(_key: &str, _value: &str) -> Result<(), String> {
    Err("unsupported".into())
}
