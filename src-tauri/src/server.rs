//! Servidor HTTP local que recebe os hooks do Claude Code.
//!
//! Todos os eventos chegam em `POST /hook`. Os informativos são respondidos
//! na hora. O `PermissionRequest` fica pendurado até o usuário decidir na ilha
//! (ou até o tempo acabar, quando a decisão volta para o terminal).

use crate::state::{Decision, Store};
use crate::{attention, broadcast, demo, tms};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

pub const PORT: u16 = 47823;
pub const TOKEN_HEADER: &str = "x-claudinho-token";
/// Depois disso sem resposta na ilha, o pedido volta para o terminal.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone)]
struct Ctx {
    app: AppHandle,
    token: String,
}

pub async fn serve(app: AppHandle, token: String) {
    let ctx = Ctx { app, token };
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/hook", post(hook))
        .route("/demo/{name}", post(demo_route))
        .with_state(ctx);
    match tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(listener) => {
            if let Err(e) = axum::serve(listener, router).await {
                eprintln!("[claudinho] servidor parou: {e}");
            }
        }
        Err(e) => eprintln!("[claudinho] não consegui abrir a porta {PORT}: {e}"),
    }
}

fn store(app: &AppHandle) -> Arc<Mutex<Store>> {
    app.state::<Arc<Mutex<Store>>>().inner().clone()
}

async fn hook(State(ctx): State<Ctx>, headers: HeaderMap, body: Bytes) -> Response {
    let authorized = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t == ctx.token);
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(ev) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    if ev.get("hook_event_name").and_then(Value::as_str) == Some("PermissionRequest") {
        return permission(ctx, ev).await;
    }

    // Lido fora do lock: o transcript pode ser grande na primeira leitura.
    let usage = ev.get("transcript_path").and_then(Value::as_str).and_then(crate::context::read);
    let changed = {
        let st = store(&ctx.app);
        let mut st = st.lock().unwrap();
        let mut changed = st.apply(&ev);
        if let (Some(u), Some(id)) = (usage, ev.get("session_id").and_then(Value::as_str)) {
            changed |= st.set_context(id, u);
        }
        (changed, st.take_finished())
    };
    let (changed, finished) = changed;
    for f in &finished {
        crate::daily::record_turn(&f.title, f.duration_ms);
        crate::notify::turn_finished(&ctx.app, f);
    }
    if !finished.is_empty() {
        crate::refresh_tray(&ctx.app);
    }
    if changed {
        broadcast(&ctx.app);
    }
    if tms_failure(&ev) {
        demo(&ctx.app, "truck");
    }
    StatusCode::OK.into_response()
}

/// Intervalo mínimo entre dois atropelamentos (várias falhas seguidas = um só).
const TRUCK_COOLDOWN: Duration = Duration::from_secs(20);
static LAST_TRUCK: Mutex<Option<Instant>> = Mutex::new(None);

/// Falhou um teste ou a execução da aplicação num projeto do TranspoFrete (TMS)?
/// A verificação do projeto (que pode chamar o `git`) só roda depois do filtro
/// barato pelo comando, e o resultado fica guardado por pasta.
fn tms_failure(ev: &Value) -> bool {
    if !tms::is_run_failure(ev) {
        return false;
    }
    let cwd = ev.get("cwd").and_then(Value::as_str).unwrap_or("");
    if !tms::is_tms(cwd) {
        return false;
    }
    let mut last = LAST_TRUCK.lock().unwrap();
    if last.is_some_and(|t| t.elapsed() < TRUCK_COOLDOWN) {
        return false;
    }
    *last = Some(Instant::now());
    eprintln!("[claudinho] TMS: falha de teste/execução em {cwd} → caminhão");
    true
}

/// Animações de teste (ex.: `POST /demo/truck`), com o mesmo token dos hooks.
async fn demo_route(State(ctx): State<Ctx>, headers: HeaderMap, Path(name): Path<String>) -> StatusCode {
    let authorized = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t == ctx.token);
    if !authorized {
        return StatusCode::UNAUTHORIZED;
    }
    demo(&ctx.app, &name);
    StatusCode::OK
}

/// Se o Claude Code desistir da requisição (Esc, timeout), o handler é
/// descartado e este guard tira o pedido da ilha.
struct PendingGuard {
    app: AppHandle,
    id: String,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        let removed = store(&self.app).lock().unwrap().take_pending(&self.id).is_some();
        if removed {
            broadcast(&self.app);
        }
    }
}

async fn permission(ctx: Ctx, ev: Value) -> Response {
    // Pergunta do Claude (AskUserQuestion) não é "posso?": não tem Aprovar/Negar.
    // A nuvem mostra a pergunta e o terminal recebe a resposta vazia na hora,
    // abrindo o diálogo normal de escolha.
    if ev.get("tool_name").and_then(Value::as_str) == Some("AskUserQuestion") {
        if store(&ctx.app).lock().unwrap().ask(&ev) {
            broadcast(&ctx.app);
        }
        attention(&ctx.app);
        return StatusCode::OK.into_response();
    }
    let (tx, rx) = oneshot::channel();
    let id = store(&ctx.app).lock().unwrap().add_pending(&ev, tx);
    crate::daily::record_permission();
    crate::refresh_tray(&ctx.app);
    let guard = PendingGuard { app: ctx.app.clone(), id: id.clone() };
    broadcast(&ctx.app);
    attention(&ctx.app);

    let decision = tokio::time::timeout(PERMISSION_TIMEOUT, rx).await;
    let suggestions = ev.get("permission_suggestions").cloned().unwrap_or(Value::Null);
    drop(guard);

    let decision = match decision {
        Ok(Ok(d)) => d,
        _ => Decision::Terminal,
    };
    let body = match decision {
        Decision::Allow => json!({ "behavior": "allow" }),
        Decision::AllowAlways => json!({ "behavior": "allow", "updatedPermissions": suggestions }),
        Decision::Deny => json!({
            "behavior": "deny",
            "message": "O usuário negou este pedido pelo Claudinho."
        }),
        // Sem corpo: o Claude Code mostra o diálogo normal no terminal.
        Decision::Terminal => return StatusCode::OK.into_response(),
    };
    Json(json!({
        "hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": body
        }
    }))
    .into_response()
}
