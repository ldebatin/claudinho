//! Instala/remove os hooks HTTP do Claudinho no ~/.claude/settings.json,
//! preservando todos os outros hooks e configurações do usuário.

use crate::server::{PORT, TOKEN_HEADER};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::PathBuf;

/// (evento, timeout em segundos)
const EVENTS: &[(&str, u64)] = &[
    ("SessionStart", 5),
    ("UserPromptSubmit", 5),
    ("PreToolUse", 5),
    ("PostToolUse", 5),
    ("PostToolUseFailure", 5),
    ("PermissionRequest", 600),
    ("Notification", 5),
    ("PreCompact", 5),
    ("Stop", 5),
    ("SessionEnd", 2),
];

fn hook_url() -> String {
    format!("http://127.0.0.1:{PORT}/hook")
}

fn settings_path() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or("não achei a pasta home")?;
    Ok(home.join(".claude").join("settings.json"))
}

fn read_settings() -> Result<Value, String> {
    let path = settings_path()?;
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("settings.json inválido: {e}"))
}

fn write_settings(value: &Value) -> Result<(), String> {
    let path = settings_path()?;
    if path.exists() {
        let backup = path.with_extension("json.claudinho-bak");
        fs::copy(&path, backup).map_err(|e| e.to_string())?;
    } else if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(&path, text + "\n").map_err(|e| e.to_string())
}

fn is_ours(handler: &Value) -> bool {
    handler.get("url").and_then(Value::as_str) == Some(hook_url().as_str())
}

/// Tira os handlers do Claudinho de todos os eventos; apaga grupos que ficarem vazios.
fn strip_ours(hooks: &mut Map<String, Value>) {
    for groups in hooks.values_mut() {
        if let Some(arr) = groups.as_array_mut() {
            for group in arr.iter_mut() {
                if let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                    handlers.retain(|h| !is_ours(h));
                }
            }
            arr.retain(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .map_or(true, |h| !h.is_empty())
            });
        }
    }
    hooks.retain(|_, groups| groups.as_array().map_or(true, |a| !a.is_empty()));
}

pub fn is_installed() -> bool {
    read_settings()
        .ok()
        .and_then(|s| s.get("hooks").cloned())
        .and_then(|h| h.get("PermissionRequest").cloned())
        .and_then(|g| g.as_array().cloned())
        .is_some_and(|groups| {
            groups.iter().any(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .is_some_and(|hs| hs.iter().any(is_ours))
            })
        })
}

/// Os hooks instalados cobrem todos os eventos desta versão? (uma versão nova
/// do app pode ouvir eventos a mais, ex.: `PostToolUseFailure`)
pub fn is_current() -> bool {
    let Ok(settings) = read_settings() else { return false };
    EVENTS.iter().all(|(event, _)| {
        settings["hooks"][*event].as_array().is_some_and(|groups| {
            groups.iter().any(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .is_some_and(|hs| hs.iter().any(is_ours))
            })
        })
    })
}

/// Acrescenta os hooks do Claudinho (removendo versões antigas deles antes).
fn add_ours(settings: &mut Value, token: &str) -> Result<(), String> {
    let root = settings.as_object_mut().ok_or("settings.json não é um objeto")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"hooks\" não é um objeto")?;
    strip_ours(hooks);
    for (event, timeout) in EVENTS {
        let group = json!({
            "hooks": [{
                "type": "http",
                "url": hook_url(),
                "timeout": timeout,
                "headers": { TOKEN_HEADER: token }
            }]
        });
        let list = hooks.entry(*event).or_insert_with(|| json!([]));
        match list.as_array_mut() {
            Some(arr) => arr.push(group),
            None => *list = json!([group]),
        }
    }
    Ok(())
}

fn remove_ours(settings: &mut Value) {
    let Some(root) = settings.as_object_mut() else { return };
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        strip_ours(hooks);
        if hooks.is_empty() {
            root.remove("hooks");
        }
    }
}

pub fn install(token: &str) -> Result<(), String> {
    let mut settings = read_settings()?;
    add_ours(&mut settings, token)?;
    write_settings(&settings)
}

pub fn uninstall() -> Result<(), String> {
    let mut settings = read_settings()?;
    remove_ours(&mut settings);
    write_settings(&settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "model": "opus",
            "hooks": {
                "Stop": [{ "hooks": [{ "type": "command", "command": "/bin/status" }] }],
                "StopFailure": [{ "hooks": [{ "type": "command", "command": "/bin/status" }] }]
            }
        })
    }

    #[test]
    fn install_preserva_hooks_existentes_e_e_idempotente() {
        let mut s = sample();
        add_ours(&mut s, "tok").unwrap();
        add_ours(&mut s, "tok").unwrap();
        let stop = s["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "o hook do usuário fica e o nosso entra uma vez só");
        assert_eq!(stop[0]["hooks"][0]["command"], "/bin/status");
        assert_eq!(stop[1]["hooks"][0]["headers"][TOKEN_HEADER], "tok");
        assert_eq!(s["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], 600);
        assert_eq!(s["model"], "opus");
    }

    #[test]
    fn uninstall_volta_ao_original() {
        let mut s = sample();
        add_ours(&mut s, "tok").unwrap();
        remove_ours(&mut s);
        assert_eq!(s, sample());
    }

    #[test]
    fn uninstall_sem_outros_hooks_remove_a_chave() {
        let mut s = json!({ "model": "opus" });
        add_ours(&mut s, "tok").unwrap();
        remove_ours(&mut s);
        assert_eq!(s, json!({ "model": "opus" }));
    }
}
