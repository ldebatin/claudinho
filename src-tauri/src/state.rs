//! Estado das sessões do Claude Code e dos pedidos de permissão pendentes.

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

const RECENT_MAX: usize = 20;
const WAITING_MAX_MS: u64 = 3 * 60 * 1000;
/// Pergunta do Claude (AskUserQuestion) sem resposta por mais que isso some da nuvem.
/// Recusar a pergunta gera evento, então este é só um limite de segurança.
const QUESTION_MAX_MS: u64 = 30 * 60 * 1000;
/// Uma compactação sem sinal de fim por mais que isso é dada como encerrada.
const COMPACTING_MAX_MS: u64 = 5 * 60 * 1000;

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
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

/// Pergunta do Claude ao usuário (ferramenta AskUserQuestion), respondida no terminal.
#[derive(Clone, Serialize)]
pub struct Question {
    /// Rótulo curto (ex.: "Distribuição").
    pub header: String,
    pub question: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
    /// Quantas perguntas vieram juntas (a nuvem mostra a primeira).
    pub total: usize,
}

#[derive(Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub project: String,
    pub cwd: String,
    /// Raiz do checkout do Git (repositório principal ou worktree), para
    /// diferenciar abas na mesma branch em worktrees diferentes.
    pub worktree: Option<String>,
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
    /// Tokens na conversa (lidos do transcript).
    pub context_tokens: Option<u64>,
    /// Onde a última compactação automática da sessão disparou.
    pub compact_at: Option<u64>,
    /// O Claude está compactando a conversa agora.
    pub compacting: bool,
    /// Pergunta aberta no terminal (AskUserQuestion).
    pub question: Option<Question>,
    #[serde(skip)]
    pub compacting_since: u64,
    #[serde(skip)]
    pub compactions: u32,
    /// Raiz da worktree onde as ferramentas estão mexendo, quando a sessão foi
    /// aberta em outra pasta (ex.: aberta no repositório principal, editando
    /// `transpofrete-cards/48494/...` por caminho absoluto).
    #[serde(skip)]
    work_root: Option<PathBuf>,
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
    /// O que "Sempre" libera, ex.: "Bash(npm test:*)".
    pub always_label: Option<String>,
    pub created_at: u64,
}

#[derive(Clone, Serialize)]
pub struct Snapshot {
    pub sessions: Vec<Session>,
    pub pending: Vec<Pending>,
    /// Sessão que o usuário fixou na lista do mascote (None: foco automático).
    pub focus: Option<String>,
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
    /// Sessão fixada pelo usuário na lista do mascote.
    pub focus: Option<String>,
    /// Turnos que acabaram de terminar (para a notificação de turno longo).
    pub finished: Vec<Finished>,
}

/// Um turno que terminou.
#[derive(Clone, Debug)]
pub struct Finished {
    /// Título da sessão: worktree, senão branch, senão pasta.
    pub title: String,
    pub duration_ms: u64,
    pub message: Option<String>,
}

/// Regra que o botão "Sempre" grava, e como mostrá-la ("Bash(npm test:*)").
///
/// Usa a sugestão do próprio Claude Code quando existe; senão, monta uma regra
/// estreita: o comando Bash exato, o domínio do WebFetch ou a ferramenta MCP.
/// Regras vão sempre para `localSettings` (`.claude/settings.local.json` do
/// projeto, fora do git): uma sugestão "só nesta sessão" deixaria de valer ao
/// abrir outra aba e o mesmo pedido voltaria.
pub fn always_rule(ev: &Value) -> Option<(Value, String)> {
    let suggested: Vec<Value> = ev
        .get("permission_suggestions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .cloned()
                .map(|mut u| {
                    // Modo (ex.: aceitar edições) continua só nesta sessão:
                    // gravado no projeto, mudaria todas as sessões futuras.
                    if s(&u, "type") != Some("setMode") && s(&u, "destination") == Some("session") {
                        u["destination"] = Value::from("localSettings");
                    }
                    u
                })
                .collect()
        })
        .unwrap_or_default();
    let updates = if suggested.is_empty() {
        let tool = s(ev, "tool_name")?;
        let input = ev.get("tool_input").unwrap_or(&Value::Null);
        let content = match tool {
            "Bash" => {
                let cmd = s(input, "command")?.trim();
                if cmd.is_empty() || cmd.contains('\n') || cmd.chars().count() > 200 {
                    return None;
                }
                Some(cmd.to_string())
            }
            "WebFetch" => {
                let url = s(input, "url")?;
                let host = url.split("://").nth(1)?.split(['/', '?', '#']).next()?.rsplit('@').next()?;
                let host = host.split(':').next()?;
                if host.is_empty() {
                    return None;
                }
                Some(format!("domain:{host}"))
            }
            t if t.starts_with("mcp__") => None,
            _ => return None,
        };
        let mut rule = serde_json::json!({ "toolName": tool });
        if let Some(c) = content {
            rule["ruleContent"] = Value::from(c);
        }
        vec![serde_json::json!({
            "type": "addRules",
            "rules": [rule],
            "behavior": "allow",
            "destination": "localSettings"
        })]
    } else {
        suggested
    };
    let label = updates.iter().filter_map(update_label).collect::<Vec<_>>().join(", ");
    (!label.is_empty()).then(|| (Value::Array(updates), label))
}

fn update_label(u: &Value) -> Option<String> {
    match s(u, "type")? {
        "addRules" | "replaceRules" => {
            let rules = u.get("rules")?.as_array()?;
            let parts: Vec<String> = rules
                .iter()
                .filter_map(|r| {
                    let tool = s(r, "toolName")?;
                    Some(match s(r, "ruleContent") {
                        Some(c) => format!("{tool}({})", truncate(c, 80)),
                        None => tool.to_string(),
                    })
                })
                .collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        "setMode" => Some(match s(u, "mode")? {
            "acceptEdits" => "aceitar edições nesta sessão".to_string(),
            m => format!("modo {m} nesta sessão"),
        }),
        "addDirectories" => {
            let dirs: Vec<&str> = u.get("directories")?.as_array()?.iter().filter_map(Value::as_str).collect();
            (!dirs.is_empty()).then(|| format!("acesso a {}", dirs.join(", ")))
        }
        _ => None,
    }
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

/// Onde o Claude está no Git.
#[derive(Debug, Default, PartialEq)]
pub struct GitInfo {
    /// Nome da worktree (ex.: `18981`), só numa worktree criada com
    /// `git worktree add`. No repositório principal e em submódulos é None.
    pub worktree: Option<String>,
    /// Branch atual (None em HEAD destacado).
    pub branch: Option<String>,
    /// Pasta onde está o `.git` (raiz do checkout).
    pub root: Option<PathBuf>,
}

/// Lê o `.git` sem chamar o `git` (é barato a cada evento). Sobe as pastas até
/// achar o `.git`. Numa worktree, o `.git` é um arquivo que aponta para
/// `<repo>/.git/worktrees/<nome>`; a worktree é a pasta onde ele está.
/// Submódulos também têm `.git` arquivo, mas apontam para `.git/modules/`.
pub fn git_info(cwd: &str) -> GitInfo {
    if cwd.is_empty() {
        return GitInfo::default();
    }
    let mut dir = Some(Path::new(cwd));
    while let Some(d) = dir {
        let dotgit = d.join(".git");
        let mut linked = false;
        let head = if dotgit.is_dir() {
            Some(dotgit.join("HEAD"))
        } else if dotgit.is_file() {
            std::fs::read_to_string(&dotgit).ok().and_then(|txt| {
                let gd = PathBuf::from(txt.trim().strip_prefix("gitdir:")?.trim());
                let gd = if gd.is_absolute() { gd } else { d.join(gd) };
                linked = gd.parent().and_then(Path::file_name).is_some_and(|n| n == "worktrees");
                Some(gd.join("HEAD"))
            })
        } else {
            dir = d.parent();
            continue;
        };
        let branch = head
            .and_then(|h| std::fs::read_to_string(h).ok())
            .and_then(|h| h.trim().strip_prefix("ref: refs/heads/").map(str::to_string));
        let worktree = linked.then(|| d.file_name().map(|n| n.to_string_lossy().to_string())).flatten();
        return GitInfo { worktree, branch, root: Some(d.to_path_buf()) };
    }
    GitInfo::default()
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
        for sess in sessions.iter_mut() {
            let limit = if sess.question.is_some() { QUESTION_MAX_MS } else { WAITING_MAX_MS };
            if sess.status == "waiting" && sess.updated_at < now_ms().saturating_sub(limit) {
                sess.status = "idle".into();
                sess.question = None;
            }
            if sess.compacting && now_ms().saturating_sub(sess.compacting_since) > COMPACTING_MAX_MS {
                sess.compacting = false;
            }
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Snapshot {
            sessions,
            pending: self.pending.iter().map(|(p, _)| p.clone()).collect(),
            focus: self.focus.clone().filter(|id| self.sessions.contains_key(id)),
        }
    }

    fn session(&mut self, ev: &Value) -> &mut Session {
        let id = s(ev, "session_id").unwrap_or("?").to_string();
        let cwd = s(ev, "cwd").unwrap_or("").to_string();
        let session = self.sessions.entry(id.clone()).or_insert_with(|| Session {
            id,
            project: project_name(&cwd),
            cwd: cwd.clone(),
            worktree: None,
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
            context_tokens: None,
            compact_at: None,
            compacting: false,
            question: None,
            compacting_since: 0,
            compactions: 0,
            work_root: None,
        });
        session.updated_at = now_ms();
        // A pasta e a branch podem mudar no meio da sessão (cd, git checkout).
        if !cwd.is_empty() && cwd != session.cwd {
            session.project = project_name(&cwd);
            session.cwd = cwd.clone();
            session.work_root = None;
        }
        session.refresh_git();
        session
    }

    /// Se a ferramenta mexe numa worktree (caminho absoluto no `file_path` ou no
    /// comando do Bash), ela passa a ser o título da sessão.
    fn follow_worktree(&mut self, ev: &Value) {
        let Some(root) = worktree_in(ev.get("tool_input").unwrap_or(&Value::Null)) else { return };
        let Some(sess) = s(ev, "session_id").and_then(|id| self.sessions.get_mut(id)) else { return };
        if sess.work_root.as_ref() != Some(&root) {
            sess.work_root = Some(root);
            sess.refresh_git();
        }
    }
}

impl Session {
    /// Título da sessão: worktree, senão branch, senão pasta (igual à nuvem).
    pub fn title(&self) -> String {
        self.worktree.clone().or_else(|| self.branch.clone()).unwrap_or_else(|| self.project.clone())
    }

    /// Worktree e branch: da worktree onde as ferramentas mexem, se houver;
    /// senão, do `cwd` da sessão.
    fn refresh_git(&mut self) {
        let from = self.work_root.as_ref().map(|r| r.to_string_lossy().to_string());
        let git = git_info(from.as_deref().unwrap_or(&self.cwd));
        self.worktree = git.worktree;
        self.branch = git.branch;
    }
}

/// Primeira worktree que aparece nos caminhos absolutos do `tool_input`.
pub(crate) fn worktree_in(input: &Value) -> Option<PathBuf> {
    static ABS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        // Unix (/...) e Windows (C:\... ou C:/...).
        regex::Regex::new(r#"(?:^|[\s'"=])(/[^\s'"`;|&()<>]+|[A-Za-z]:[\\/][^\s'"`;|&()<>]*)"#).unwrap()
    });
    let mut paths: Vec<String> = ["file_path", "notebook_path", "path"]
        .iter()
        .filter_map(|k| input.get(*k).and_then(Value::as_str))
        .filter(|p| Path::new(p).is_absolute() || p.starts_with('/'))
        .map(str::to_string)
        .collect();
    if let Some(cmd) = input.get("command").and_then(Value::as_str) {
        paths.extend(ABS.captures_iter(cmd).map(|c| c[1].to_string()));
    }
    paths.iter().find_map(|p| {
        let git = git_info(p);
        git.worktree.and(git.root)
    })
}

impl Store {
    /// Aplica um evento informativo de hook. Devolve `true` se o estado mudou.
    pub fn apply(&mut self, ev: &Value) -> bool {
        let event = s(ev, "hook_event_name").unwrap_or("");
        // Eventos de subagentes não mudam o estado da sessão principal.
        let in_subagent = ev.get("agent_id").is_some() && event != "SubagentStop";
        // Qualquer evento depois da compactação (o Claude voltou a trabalhar, o
        // turno acabou, a sessão recomeçou compactada) encerra a animação.
        if !matches!(event, "PreCompact" | "Notification") {
            if let Some(sess) = s(ev, "session_id").and_then(|id| self.sessions.get_mut(id)) {
                sess.compacting = false;
                // A pergunta foi respondida (ou recusada) no terminal.
                if !matches!(event, "PreToolUse") {
                    sess.question = None;
                }
            }
        }
        match event {
            "PreCompact" => {
                let sess = self.session(ev);
                sess.compacting = true;
                sess.compacting_since = now_ms();
                sess.current = None;
                if sess.status != "permission" {
                    sess.status = "working".into();
                }
            }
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
                self.session(ev);
                self.follow_worktree(ev);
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
                sess.last_message = msg.clone();
                sess.finished_at = Some(now_ms());
                if let Some(start) = sess.turn_at {
                    let title = sess.title();
                    self.finished.push(Finished {
                        title,
                        duration_ms: now_ms().saturating_sub(start),
                        message: msg.map(|m| truncate(&m, 160)),
                    });
                }
            }
            _ => return false,
        }
        true
    }

    pub fn add_pending(&mut self, ev: &Value, tx: oneshot::Sender<Decision>) -> String {
        let tool = s(ev, "tool_name").unwrap_or("?").to_string();
        let cwd = s(ev, "cwd").unwrap_or("").to_string();
        let input = ev.get("tool_input").cloned().unwrap_or(Value::Null);
        let always_label = always_rule(ev).map(|(_, label)| label);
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
            can_always: always_label.is_some(),
            always_label,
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

    /// O Claude fez uma pergunta (AskUserQuestion): guarda para a nuvem mostrar.
    /// A resposta é dada no terminal; não vira pedido de permissão.
    pub fn ask(&mut self, ev: &Value) -> bool {
        let questions = ev["tool_input"]["questions"].as_array().cloned().unwrap_or_default();
        let Some(first) = questions.first() else { return false };
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let question = Question {
            header: text(first, "header"),
            question: truncate(&text(first, "question"), 300),
            options: first["options"]
                .as_array()
                .map(|opts| {
                    opts.iter()
                        .map(|o| QuestionOption {
                            label: truncate(&text(o, "label"), 80),
                            description: truncate(&text(o, "description"), 160),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            multi_select: first.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
            total: questions.len(),
        };
        let sess = self.session(ev);
        sess.status = "waiting".into();
        sess.current = None;
        sess.question = Some(question);
        true
    }

    /// Atualiza o uso de contexto lido do transcript. Uma compactação nova no
    /// transcript também encerra a animação de "arrumando as malas".
    pub fn set_context(&mut self, session_id: &str, usage: crate::context::Usage) -> bool {
        let Some(sess) = self.sessions.get_mut(session_id) else { return false };
        let before = (sess.context_tokens, sess.compact_at, sess.compacting, sess.worktree.clone());
        // Última worktree usada segundo o transcript (vale também depois de reiniciar o app).
        if usage.work_root.is_some() && usage.work_root != sess.work_root {
            sess.work_root = usage.work_root;
            sess.refresh_git();
        }
        sess.context_tokens = usage.tokens.or(sess.context_tokens);
        sess.compact_at = usage.compact_at.or(sess.compact_at);
        if usage.compactions > sess.compactions {
            if sess.compactions > 0 || sess.compacting {
                sess.compacting = false;
            }
            sess.compactions = usage.compactions;
        }
        before != (sess.context_tokens, sess.compact_at, sess.compacting, sess.worktree.clone())
    }

    /// Turnos terminados desde a última chamada.
    pub fn take_finished(&mut self) -> Vec<Finished> {
        std::mem::take(&mut self.finished)
    }

    /// Fixa (ou solta, com None) a sessão que a nuvem e o mascote acompanham.
    pub fn set_focus(&mut self, id: Option<String>) -> bool {
        let id = id.filter(|id| self.sessions.contains_key(id));
        let changed = self.focus != id;
        self.focus = id;
        changed
    }

    /// Esquece sessões sem atividade há mais de 3 horas.
    pub fn prune(&mut self) {
        let limit = now_ms().saturating_sub(3 * 60 * 60 * 1000);
        self.sessions.retain(|_, s| s.updated_at > limit);
        if self.focus.as_ref().is_some_and(|id| !self.sessions.contains_key(id)) {
            self.focus = None;
        }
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
        let info = git_info(sub.to_str().unwrap());
        assert_eq!(info.branch.as_deref(), Some("feature/card-123"));
        assert_eq!(info.worktree, None, "repositório principal não é worktree");

        // worktree: .git é um arquivo apontando para o gitdir
        let wt = root.join("wt");
        let gd = root.join("repo/.git/worktrees/wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::write(gd.join("HEAD"), "ref: refs/heads/hotfix\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        // Subpasta da worktree (ex.: TranspoFreteLibs) resolve para a worktree.
        std::fs::create_dir_all(wt.join("modulo")).unwrap();
        let info = git_info(wt.join("modulo").to_str().unwrap());
        assert_eq!(info.worktree.as_deref(), Some("wt"));
        assert_eq!(info.branch.as_deref(), Some("hotfix"));
        // Submódulo também tem `.git` arquivo, mas não é worktree.
        let md = root.join("repo/.git/modules/lib");
        let sm = root.join("repo/lib");
        std::fs::create_dir_all(&md).unwrap();
        std::fs::create_dir_all(&sm).unwrap();
        std::fs::write(md.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(sm.join(".git"), format!("gitdir: {}\n", md.display())).unwrap();
        let info = git_info(sm.to_str().unwrap());
        assert_eq!(info.worktree, None);
        assert_eq!(info.branch.as_deref(), Some("main"));
        let info = git_info(wt.to_str().unwrap());
        assert_eq!(info.branch.as_deref(), Some("hotfix"));
        assert_eq!(info.worktree.as_deref(), Some("wt"));

        // HEAD destacado: sem branch
        std::fs::write(root.join("repo/.git/HEAD"), "4f2a9c0d\n").unwrap();
        let info = git_info(sub.to_str().unwrap());
        assert_eq!(info.branch, None);
        assert_eq!(info.worktree, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compactacao_liga_e_desliga() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"})));
        st.apply(&ev(json!({"hook_event_name": "PreCompact", "trigger": "auto"})));
        assert!(st.snapshot().sessions[0].compacting);
        // O transcript registra a compactação: acabou.
        let u = crate::context::Usage { tokens: Some(20_000), compact_at: Some(204_000), compactions: 1, ..Default::default() };
        assert!(st.set_context("s1", u));
        let snap = st.snapshot();
        assert!(!snap.sessions[0].compacting);
        assert_eq!(snap.sessions[0].context_tokens, Some(20_000));
        assert_eq!(snap.sessions[0].compact_at, Some(204_000));
        // Próximo evento também encerra (ex.: compactação manual sem transcript).
        st.apply(&ev(json!({"hook_event_name": "PreCompact", "trigger": "manual"})));
        st.apply(&ev(json!({"hook_event_name": "SessionStart", "source": "compact"})));
        assert!(!st.snapshot().sessions[0].compacting);
    }

    #[test]
    fn segue_a_worktree_usada_pelas_ferramentas() {
        // Sessão aberta no repositório principal, mexendo numa worktree por caminho absoluto.
        let root = std::env::temp_dir().join(format!("claudinho-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let main = root.join("transpofrete");
        let gd = main.join(".git/worktrees/48494");
        let wt = root.join("cards/48494");
        std::fs::create_dir_all(&gd).unwrap();
        std::fs::create_dir_all(wt.join("TranspoFreteLibs")).unwrap();
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/feature/16005\n").unwrap();
        std::fs::write(gd.join("HEAD"), "ref: refs/heads/feature/48494\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", gd.display())).unwrap();
        let cwd = main.to_str().unwrap();
        let at = |mut v: Value| { v["session_id"] = json!("s1"); v };
        let mut st = Store::default();
        st.apply(&at(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x", "cwd": cwd})));
        let s0 = &st.snapshot().sessions[0];
        assert_eq!((s0.worktree.as_deref(), s0.branch.as_deref()), (None, Some("feature/16005")));
        // Bash com cd na worktree.
        let cmd = format!("cd {} && mvn -q test", wt.join("TranspoFreteLibs").display());
        st.apply(&at(json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": cwd, "tool_input": {"command": cmd}})));
        let s1 = &st.snapshot().sessions[0];
        assert_eq!(s1.worktree.as_deref(), Some("48494"));
        assert_eq!(s1.branch.as_deref(), Some("feature/48494"));
        // Um caminho fora de worktree não tira o título; os próximos eventos o mantêm.
        st.apply(&at(json!({"hook_event_name": "PreToolUse", "tool_name": "Read", "cwd": cwd, "tool_input": {"file_path": "/etc/hosts"}})));
        st.apply(&at(json!({"hook_event_name": "Stop", "cwd": cwd})));
        assert_eq!(st.snapshot().sessions[0].worktree.as_deref(), Some("48494"));
        // Edit com file_path dentro da worktree também conta.
        let mut st = Store::default();
        let file = wt.join("TranspoFreteLibs/Pom.java");
        st.apply(&at(json!({"hook_event_name": "PreToolUse", "tool_name": "Edit", "cwd": cwd, "tool_input": {"file_path": file}})));
        assert_eq!(st.snapshot().sessions[0].worktree.as_deref(), Some("48494"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn foco_fixado_some_com_a_sessao() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"})));
        assert!(!st.set_focus(Some("nao-existe".into())));
        assert!(st.set_focus(Some("s1".into())));
        assert_eq!(st.snapshot().focus.as_deref(), Some("s1"));
        st.apply(&ev(json!({"hook_event_name": "SessionEnd"})));
        assert_eq!(st.snapshot().focus, None);
        assert!(st.set_focus(None) || st.focus.is_none());
    }

    #[test]
    fn turno_terminado_entra_na_fila_de_notificacao() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"})));
        st.sessions.get_mut("s1").unwrap().turn_at = Some(now_ms() - 4 * 60_000);
        st.apply(&ev(json!({"hook_event_name": "Stop", "last_assistant_message": "Pronto: testes passando."})));
        let f = st.take_finished();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].title, "proj");
        assert!(f[0].duration_ms >= 4 * 60_000);
        assert_eq!(f[0].message.as_deref(), Some("Pronto: testes passando."));
        assert!(st.take_finished().is_empty());
    }

    #[test]
    fn pergunta_do_claude_nao_vira_permissao() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "UserPromptSubmit", "prompt": "x"})));
        st.apply(&ev(json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": {}})));
        let pedido = ev(json!({
            "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion",
            "tool_input": { "questions": [
                { "header": "Distribuição", "question": "Como distribuir?", "multiSelect": false,
                  "options": [ { "label": "Repo público", "description": "Mais simples" },
                               { "label": "Privado", "description": "Sem atualização" } ] },
                { "header": "Outra", "question": "?", "options": [] }
            ] }
        }));
        assert!(st.ask(&pedido));
        let snap = st.snapshot();
        assert!(snap.pending.is_empty(), "não pode virar Aprovar/Negar");
        let s = &snap.sessions[0];
        assert_eq!(s.status, "waiting");
        let q = s.question.as_ref().unwrap();
        assert_eq!(q.header, "Distribuição");
        assert_eq!(q.options.len(), 2);
        assert_eq!(q.options[0].label, "Repo público");
        assert_eq!(q.total, 2);
        // Respondida no terminal: a ferramenta termina e a pergunta some.
        st.apply(&ev(json!({"hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion", "tool_input": {}})));
        let s = &st.snapshot().sessions[0];
        assert!(s.question.is_none());
        assert_eq!(s.status, "working");
    }

    #[test]
    fn sempre_permitir_grava_no_projeto() {
        // Sugestão do Claude Code "só nesta sessão" vira regra do projeto.
        let ev = json!({"tool_name": "Bash", "tool_input": {"command": "npm test"},
            "permission_suggestions": [{"type": "addRules", "behavior": "allow", "destination": "session",
                "rules": [{"toolName": "Bash", "ruleContent": "npm test:*"}]}]});
        let (u, label) = always_rule(&ev).unwrap();
        assert_eq!(label, "Bash(npm test:*)");
        assert_eq!(u[0]["destination"], "localSettings");

        // Sem sugestão: o comando exato.
        let ev = json!({"tool_name": "Bash", "tool_input": {"command": "cargo build --release"}});
        let (u, label) = always_rule(&ev).unwrap();
        assert_eq!(label, "Bash(cargo build --release)");
        assert_eq!(u[0]["rules"][0]["ruleContent"], "cargo build --release");

        // WebFetch: só o domínio.
        let ev = json!({"tool_name": "WebFetch", "tool_input": {"url": "https://docs.rs/tauri/latest?x=1"}});
        assert_eq!(always_rule(&ev).unwrap().1, "WebFetch(domain:docs.rs)");

        // MCP: a ferramenta inteira.
        let ev = json!({"tool_name": "mcp__github__create_issue", "tool_input": {}});
        assert_eq!(always_rule(&ev).unwrap().1, "mcp__github__create_issue");

        // Edição sem sugestão e comando de várias linhas: sem "Sempre".
        assert!(always_rule(&json!({"tool_name": "Edit", "tool_input": {"file_path": "/x"}})).is_none());
        assert!(always_rule(&json!({"tool_name": "Bash", "tool_input": {"command": "a\nb"}})).is_none());

        // Modo de edição sugerido pelo Claude Code.
        let ev = json!({"tool_name": "Edit", "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits", "destination": "session"}]});
        let (u, label) = always_rule(&ev).unwrap();
        assert_eq!(label, "aceitar edições nesta sessão");
        assert_eq!(u[0]["destination"], "session");
    }

    #[test]
    fn esperando_antigo_expira() {
        let mut st = Store::default();
        st.apply(&ev(json!({"hook_event_name": "Notification", "notification_type": "elicitation_dialog"})));
        st.sessions.get_mut("s1").unwrap().updated_at -= WAITING_MAX_MS + 1;
        assert_eq!(status(&st), "idle");
    }
}
