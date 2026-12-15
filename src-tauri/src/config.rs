//! Preferências do usuário em `~/.claudinho/config.json` (ex.: `{"spotify": false}`).

use serde_json::{json, Value};
use std::path::PathBuf;

fn path() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".claudinho").join("config.json")
}

fn read() -> Value {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn get_bool(key: &str, default: bool) -> bool {
    read().get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub fn set_bool(key: &str, value: bool) {
    let mut cfg = read();
    cfg[key] = Value::Bool(value);
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&cfg) {
        if let Err(e) = std::fs::write(&p, text) {
            eprintln!("[claudinho] não consegui salvar {}: {e}", p.display());
        }
    }
}
