//! Estado das sessões do Claude Code e dos pedidos de permissão pendentes.

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

const RECENT_MAX: usize = 20;
const WAITING_MAX_MS: u64 = 3 * 60 * 1000;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone, Serialize)]
pub struct Activity {
    pub tool: String,
    pub label: String,
    pub at: u64,
    pub ok: bool,
}

#[derive(Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub project: String,
    pub cwd: String,
    /// Branch do Git onde o Claude está (None fora de repositório ou em HEAD destacado).
    pub branch: Option<String>,
    /// "working" | "permission" | "idle" | "waiting"
    pub status: String,
    pub prompt: Option<String>,
    pub current: Option<Activity>,
    pub recent: VecDeque<Activity>,
    pub tools_in_turn: u32,
    /// Quando o turno atual começou (para o histórico da nuvem mostrar só ele).
    pub turn_at: Option<u64>,
    /// Última mensagem do Claude ao fim do turno (o "resumo" do que fez).
    pub last_message: Option<String>,
    pub updated_at: u64,
    pub finished_at: Option<u64>,
}

#[derive(Clone, Serialize)]
pub struct Pending {
    pub id: String,
    pub session_id: String,
    pub project: String,
    pub tool: String,
    pub title: String,
    pub detail: String,
    pub description: Option<String>,
    pub can_always: bool,
    pub created_at: u64,
}

#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub sessions: Vec<Session>,
    pub pending: Vec<Pending>,
}

pub enum Decision {
    Allow,
    AllowAlways,
    Deny,
    /// Devolve a decisão ao diálogo normal do terminal.
    Terminal,
}

#[derive(Default)]
pub struct Store {
    pub sessions: HashMap<String, Session>,
    pub pending: Vec<(Pending, Option<oneshot::Sender<Decision>>)>,
}

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn truncate(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let cut: String = t.chars().take(max).collect();
        format!("{}…", cut.trim_end())
    }
}

fn first_line(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim()
}

fn short_path(path: &str, cwd: &str) -> String {
    let rel = path
        .strip_prefix(cwd)
        .map(|p| p.trim_start_matches(['/', '\\']))
        .filter(|p| !p.is_empty())
        .unwrap_or(path);
    rel.to_string()
}

/// Branch atual lendo o `.git/HEAD` (sem chamar o `git`, é barato a cada evento).
/// Sobe as pastas até achar o `.git`; entende worktrees e submódulos (`.git` arquivo).
pub fn git_branch(cwd: &str) -> Option<String> {
    if cwd.is_empty() {
        return None;
    }
    let mut dir = Some(Path::new(cwd));
    while let Some(d) = dir {
        let dotgit = d.join(".git");
        let head = if dotgit.is_dir() {
            dotgit.join("HEAD")
        } else if dotgit.is_file() {
            let txt = std::fs::read_to_string(&dotgit).ok()?;
            let gd = txt.trim().strip_prefix("gitdir:")?.trim();
            let gd = PathBuf::from(gd);
            if gd.is_absolute() { gd } else { d.join(gd) }.join("HEAD")
        } else {
            dir = d.parent();
            continue;
        };
        let head = std::fs::read_to_string(head).ok()?;
        return head.trim().strip_prefix("ref: refs/heads/").map(str::to_string);
    }
    None
}

fn project_name(cwd: &str) -> String {
    std::path::Path::new(cwd)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| cwd.to_string())
}

/// Frase curta em português sobre o que a ferramenta está fazendo.
pub fn describe(tool: &str, input: &Value, cwd: &str) -> String {
    let path = || s(input, "file_path").or(s(input, "notebook_path")).map(|p| short_path(p, cwd));
    let text = match tool {
        "Bash" => match s(input, "description") {
            Some(d) if !d.is_empty() => d.to_string(),
            _ => format!("Rodando {}", first_line(s(input, "command").unwrap_or(""))),
        },
        "Read" => format!("Lendo {}", path().unwrap_or_default()),
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("Editando {}", path().unwrap_or_default()),
        "Write" => format!("Escrevendo {}", path().unwrap_or_default()),
        "Grep" => format!("Buscando \"{}\"", s(input, "pattern").unwrap_or("")),
        "Glob" => format!("Procurando arquivos {}", s(input, "pattern").unwrap_or("")),
        "WebFetch" => format!("Abrindo {}", s(input, "url").unwrap_or("")),
        "WebSearch" => format!("Pesquisando \"{}\"", s(input, "query").unwrap_or("")),
        "Task" | "Agent" => format!(
            "Subagente: {}",
            s(input, "description").unwrap_or("tarefa delegada")
        ),
        "TodoWrite" => "Atualizando a lista de tarefas".to_string(),
        "Skill" => format!("Usando a skill {}", s(input, "skill").unwrap_or("")),
        t if t.starts_with("mcp__") => {
            let parts: Vec<&str> = t.splitn(3, "__").collect();
            format!(
                "{} · {}",
                parts.get(1).unwrap_or(&""),
                parts.get(2).unwrap_or(&"")
            )
        }
        t => t.to_string(),
    };
    truncate(&text, 120)
}

/// Texto completo mostrado no cartão de permissão.
fn permission_detail(tool: &str, input: &Value, cwd: &str) -> String {
    match tool {
        "Bash" => s(input, "command").unwrap_or("").to_string(),
        "Edit" => {
            let file = s(input, "file_path").map(|p| short_path(p, cwd)).unwrap_or_default();
            let old = truncate(s(input, "old_string").unwrap_or(""), 300);
            let new = truncate(s(input, "new_string").unwrap_or(""), 300);
            format!("{file}\n\n- {old}\n+ {new}")
        }
        "Write" => {
            let file = s(input, "file_path").map(|p| short_path(p, cwd)).unwrap_or_default();
            let body = truncate(s(input, "content").unwrap_or(""), 500);
            format!("{file}\n\n{body}")
        }
        "WebFetch" => s(input, "url").unwrap_or("").to_string(),
        _ => truncate(
            &serde_json::to_string_pretty(input).unwrap_or_default(),
            800,
        ),
    }
}

impl Store {
    pub fn snapshot(&self) -> Snapshot {
        let mut sessions: Vec<Session> = self.sessions.values().cloned().collect();
        // Um "esperando você" antigo provavelmente já foi respondido no terminal
        // sem gerar evento (ex.: Esc): volta a "pronto".
        let stale = now_ms().saturating_sub(WAITING_MAX_MS);
        for sess in sessions.iter_mut() {
            if sess.status == "waiting" && sess.updated_at < stale {
                sess.status = "idle".into();
            }
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Snapshot {
            sessions,
            pending: self.pending.iter().map(|(p, _)| p.clone()).collect(),
        }
    }

    fn session(&mut self, ev: &Value) -> &mut Session {
        let id = s(ev, "session_id").unwrap_or("?").to_string();
        let cwd = s(ev, "cwd").unwrap_or("").to_string();
        let session = self.sessions.entry(id.clone()).or_insert_with(|| Session {
            id,
            project: project_name(&cwd),
            cwd: cwd.clone(),
            branch: None,
            status: "idle".into(),
            prompt: None,
            current: None,
            recent: VecDeque::new(),
            tools_in_turn: 0,
            turn_at: None,
            last_message: None,
            updated_at: now_ms(),
            finished_at: None,
        });
        session.updated_at = now_ms();
        // A pasta e a branch podem mudar no meio da sessão (cd, git checkout).
        if !cwd.is_empty() && cwd != session.cwd {
            session.project = project_name(&cwd);
            session.cwd = cwd.clone();
        }
        session.branch = git_branch(&session.cwd);
        session
    }

    /// Aplica um evento informativo de hook. Devolve `true` se o estado mudou.
    pub fn apply(&mut self, ev: &Value) -> bool {
        let event = s(ev, "hook_event_name").unwrap_or("");
        // Eventos de subagentes não mudam o estado da sessão principal.
        let in_subagent = ev.get("agent_id").is_some() && event != "SubagentStop";
        match event {
            "SessionStart" => {
                self.session(ev);
            }
            "SessionEnd" => {
                let id = s(ev, "session_id").unwrap_or("");
                self.sessions.remove(id);
            }
            "UserPromptSubmit" => {
                let prompt = s(ev, "prompt").map(|p| truncate(p, 200));
                let sess = self.session(ev);
                sess.prompt = prompt;
                sess.status = "working".into();
                sess.current = None;
                sess.tools_in_turn = 0;
                sess.turn_at = Some(now_ms());
                sess.last_message = None;
                sess.finished_at = None;
            }
            "PreToolUse" => {
                let tool = s(ev, "tool_name").unwrap_or("?").to_string();
                let cwd = s(ev, "cwd").unwrap_or("").to_string();
                let label = describe(&tool, ev.get("tool_input").unwrap_or(&Value::Null), &cwd);
                let sess = self.session(ev);
                if !in_subagent || sess.current.is_none() {
                    sess.current = Some(Activity { tool, label, at: now_ms(), ok: true });
                }
                if sess.status != "permission" {
                    sess.status = "working".into();
                }
            }
            "PostToolUse" | "PostToolUseFailure" => {
                let tool = s(ev, "tool_name").unwrap_or("?").to_string();
                let cwd = s(ev, "cwd").unwrap_or("").to_string();
                let label = describe(&tool, ev.get("tool_input").unwrap_or(&Value::Null), &cwd);
                let ok = event == "PostToolUse";
                let sess = self.session(ev);
                sess.recent.push_front(Activity { tool, label, at: now_ms(), ok });
                sess.recent.truncate(RECENT_MAX);
                sess.tools_in_turn += 1;
                sess.current = None;
                if sess.status != "working" {
                    sess.status = "working".into();
                }
            }
            "Notification" => {
                // `idle_prompt` só avisa que o Claude terminou e está parado: não
                // há nada para responder. "Esperando você" é só quando o terminal
                // está com uma pergunta aberta (diálogo de permissão ou de escolha).
                match s(ev, "notification_type") {
                    Some("permission_prompt") | Some("elicitation_dialog") => {
                        let sess = self.session(ev);
                        if sess.status != "permission" {
                            sess.status = "waiting".into();
                        }
                    }
                    _ => return false,
                }
            }
            "Stop" => {
                let msg = s(ev, "last_assistant_message").map(|m| truncate(m, 400));
                let sess = self.session(ev);
                sess.status = "idle".into();
                sess.current = None;
                sess.last_message = msg;
                sess.finished_at = Some(now_ms());
            }
            _ => return false,
        }
        true
    }

    pub fn add_pending(&mut self, ev: &Value, tx: oneshot::Sender<Decision>) -> String {
        let tool = s(ev, "tool_name").unwrap_or("?").to_string();
        let cwd = s(ev, "cwd").unwrap_or("").to_string();
        let input = ev.get("tool_input").cloned().unwrap_or(Value::Null);
        let suggestions = ev.get("permission_suggestions").cloned().unwrap_or(Value::Null);
        let can_always = suggestions.as_array().is_some_and(|a| !a.is_empty());
        let id = uuid::Uuid::new_v4().to_string();
        let project = {
            let sess = self.session(ev);
            sess.status = "permission".into();
            sess.project.clone()
        };
        let pending = Pending {
            id: id.clone(),
            session_id: s(ev, "session_id").unwrap_or("?").to_string(),
            project,
            title: describe(&tool, &input, &cwd),
            detail: permission_detail(&tool, &input, &cwd),
            description: s(&input, "description").map(str::to_string),
            tool,
            can_always,
            created_at: now_ms(),
        };
        self.pending.push((pending, Some(tx)));
        id
    }

    /// Remove um pedido e devolve o canal de resposta e as sugestões de regra.
    pub fn take_pending(&mut self, id: &str) -> Option<(Pending, Option<oneshot::Sender<Decision>>)> {
        let idx = self.pending.iter().position(|(p, _)| p.id == id)?;
        let (p, tx) = self.pending.remove(idx);
        if let Some(sess) = self.sessions.get_mut(&p.session_id) {
            if sess.status == "permission" && !self.pending.iter().any(|(o, _)| o.session_id == p.session_id) {
                sess.status = "working".into();
            }
        }
        Some((p, tx))
    }

    /// Esquece sessões sem atividade há mais de 3 horas.
    pub fn prune(&mut self) {
        let limit = now_ms().saturating_sub(3 * 60 * 60 * 1000);
        self.sessions.retain(|_, s| s.updated_at > limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(v: Value) -> Value {
        let mut v = v;
        v["session_id"] = json!("s1");
        v["cwd"] = json!("/tmp/proj");
        v
    }

    fn status(store: &Store) -> String {
        store.snapshot().sessions[0].status.clone()
    }

    #[test]
    fn idle_prompt_nao_vira_esperando() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "Stop", "last_assistant_message": "ok"})));
        st.apply(&ev(json!({"hook_event_name": "Notification", "notification_type": "idle_prompt"})));
        assert_eq!(status(&st), "idle");
    }

    #[test]
    fn dialogo_no_terminal_vira_esperando_e_limpa_com_proximo_evento() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"})));
        st.apply(&ev(json!({"hook_event_name": "Notification", "notification_type": "permission_prompt"})));
        assert_eq!(status(&st), "waiting");
        st.apply(&ev(json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {}})));
        assert_eq!(status(&st), "working");
        st.apply(&ev(json!({"hook_event_name": "Notification", "notification_type": "permission_prompt"})));
        st.apply(&ev(json!({"hook_event_name": "Stop"})));
        assert_eq!(status(&st), "idle");
    }

    #[test]
    fn le_a_branch_do_head_inclusive_em_worktree() {
        let root = std::env::temp_dir().join(format!("claudinho-git-{}", std::process::id()));
        let sub = root.join("repo/modulo/src");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(root.join("repo/.git")).unwrap();
        std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/feature/card-123\n").unwrap();
        assert_eq!(git_branch(sub.to_str().unwrap()).as_deref(), Some("feature/card-123"));

        // worktree: .git é um arquivo apontando para o gitdir
        let wt = root.join("wt");
        let gd = root.join("repo/.git/worktrees/wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::write(gd.join("HEAD"), "ref: refs/heads/hotfix\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        assert_eq!(git_branch(wt.to_str().unwrap()).as_deref(), Some("hotfix"));

        // HEAD destacado: sem branch
        std::fs::write(root.join("repo/.git/HEAD"), "4f2a9c0d\n").unwrap();
        assert_eq!(git_branch(sub.to_str().unwrap()), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn esperando_antigo_expira() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "Notification", "notification_type": "elicitation_dialog"})));
        st.sessions.get_mut("s1").unwrap().updated_at -= WAITING_MAX_MS + 1;
        assert_eq!(status(&st), "idle");
    }
}
