//! Notificação do sistema quando um turno longo do Claude termina, para quem
//! foi fazer outra coisa enquanto ele trabalhava.

use crate::state::Finished;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Turnos a partir desta duração geram notificação.
pub const LONG_TURN_MS: u64 = 10 * 60 * 1000;
const KEY: &str = "notify_long_turns";

pub fn is_enabled() -> bool {
    crate::config::get_bool(KEY, true)
}

pub fn set_enabled(on: bool) {
    crate::config::set_bool(KEY, on);
}

/// "3 min", "1 h 12 min".
pub fn duration(ms: u64) -> String {
    let m = ms / 60_000;
    if m < 60 {
        format!("{m} min")
    } else if m % 60 == 0 {
        format!("{} h", m / 60)
    } else {
        format!("{} h {} min", m / 60, m % 60)
    }
}

pub fn turn_finished(app: &AppHandle, f: &Finished) {
    if !is_enabled() || f.duration_ms < LONG_TURN_MS {
        return;
    }
    let title = format!("{} · pronto em {}", f.title, duration(f.duration_ms));
    let body = f.message.clone().unwrap_or_else(|| "O Claude terminou.".into());
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("[claudinho] não consegui mostrar a notificação: {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn duracao_legivel() {
        assert_eq!(super::duration(3 * 60_000 + 5_000), "3 min");
        assert_eq!(super::duration(60 * 60_000), "1 h");
        assert_eq!(super::duration(72 * 60_000), "1 h 12 min");
    }
}
