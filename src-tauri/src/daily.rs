//! Resumo do dia no menu da bandeja: turnos, tempo com o Claude trabalhando,
//! pedidos de permissão e o que cada sessão fez. Fica em
//! `~/.claudinho/resumo.json` (sobrevive a reinícios) e zera à meia-noite.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Day {
    /// Data local, "2026-12-16".
    pub date: String,
    pub turns: u32,
    pub busy_ms: u64,
    pub longest_ms: u64,
    pub permissions: u32,
    /// Por título da sessão (worktree, branch ou pasta).
    pub by_title: BTreeMap<String, Work>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub turns: u32,
    pub busy_ms: u64,
}

impl Day {
    /// Começa outro dia se a data mudou.
    fn roll(&mut self, today: &str) {
        if self.date != today {
            *self = Day { date: today.to_string(), ..Day::default() };
        }
    }

    fn turn(&mut self, today: &str, title: &str, ms: u64) {
        self.roll(today);
        self.turns += 1;
        self.busy_ms += ms;
        self.longest_ms = self.longest_ms.max(ms);
        let w = self.by_title.entry(title.to_string()).or_default();
        w.turns += 1;
        w.busy_ms += ms;
    }

    fn permission(&mut self, today: &str) {
        self.roll(today);
        self.permissions += 1;
    }

    /// Linha do título do submenu.
    pub fn headline(&self) -> String {
        if self.turns == 0 && self.permissions == 0 {
            return "Resumo de hoje".into();
        }
        format!("Resumo de hoje: {} · {}", plural(self.turns, "turno", "turnos"), duration(self.busy_ms))
    }

    /// Linhas do submenu (só leitura).
    pub fn lines(&self) -> Vec<String> {
        if self.turns == 0 && self.permissions == 0 {
            return vec!["Nenhum turno hoje ainda".into()];
        }
        let mut out = vec![
            format!("Turnos: {} (o maior: {})", self.turns, duration(self.longest_ms)),
            format!("Claude trabalhando: {}", duration(self.busy_ms)),
            format!("Permissões pedidas: {}", self.permissions),
        ];
        let mut sessions: Vec<_> = self.by_title.iter().collect();
        sessions.sort_by(|a, b| b.1.busy_ms.cmp(&a.1.busy_ms).then(a.0.cmp(b.0)));
        if !sessions.is_empty() {
            out.push(String::new()); // separador
        }
        const MAX: usize = 8;
        for (title, w) in sessions.iter().take(MAX) {
            out.push(format!("{title} · {} · {}", plural(w.turns, "turno", "turnos"), duration(w.busy_ms)));
        }
        if sessions.len() > MAX {
            out.push(format!("e mais {}", plural((sessions.len() - MAX) as u32, "sessão", "sessões")));
        }
        out
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "menos de 1 min", "12 min", "1 h 5 min".
fn duration(ms: u64) -> String {
    if ms < 60_000 {
        "menos de 1 min".into()
    } else {
        crate::notify::duration(ms)
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn path() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".claudinho").join("resumo.json")
}

static DAY: Mutex<Option<Day>> = Mutex::new(None);

fn with_day<T>(f: impl FnOnce(&mut Day) -> T) -> T {
    let mut guard = DAY.lock().unwrap();
    let day = guard.get_or_insert_with(|| {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    f(day)
}

fn save(day: &Day) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(day) {
        let _ = std::fs::write(p, text);
    }
}

/// Um turno terminou.
pub fn record_turn(title: &str, ms: u64) {
    with_day(|d| {
        d.turn(&today(), title, ms);
        save(d);
    });
}

/// Chegou um pedido de permissão.
pub fn record_permission() {
    with_day(|d| {
        d.permission(&today());
        save(d);
    });
}

/// O resumo de hoje (vazio se o salvo é de outro dia).
pub fn current() -> Day {
    with_day(|d| {
        let mut d = d.clone();
        d.roll(&today());
        d
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_turnos_por_sessao_e_zera_no_dia_seguinte() {
        let mut d = Day::default();
        d.turn("2026-12-16", "48494", 5 * 60_000);
        d.turn("2026-12-16", "48494", 12 * 60_000);
        d.turn("2026-12-16", "feature/16005", 30_000);
        d.permission("2026-12-16");
        assert_eq!(d.turns, 3);
        assert_eq!(d.longest_ms, 12 * 60_000);
        assert_eq!(d.headline(), "Resumo de hoje: 3 turnos · 17 min");
        let lines = d.lines();
        assert_eq!(lines[0], "Turnos: 3 (o maior: 12 min)");
        assert_eq!(lines[2], "Permissões pedidas: 1");
        assert_eq!(lines[4], "48494 · 2 turnos · 17 min");
        assert_eq!(lines[5], "feature/16005 · 1 turno · menos de 1 min");

        d.permission("2026-12-17");
        assert_eq!(d.turns, 0);
        assert_eq!(d.permissions, 1);
        assert!(d.by_title.is_empty());
    }

    #[test]
    fn dia_vazio() {
        let d = Day::default();
        assert_eq!(d.headline(), "Resumo de hoje");
        assert_eq!(d.lines(), vec!["Nenhum turno hoje ainda".to_string()]);
    }
}
