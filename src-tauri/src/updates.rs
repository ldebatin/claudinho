//! Atualização automática pelos Releases do GitHub.
//!
//! O app procura uma versão nova 30 s depois de abrir e depois a cada 6 horas.
//! Quando acha, avisa na nuvem e põe "Instalar atualização" no menu da barra;
//! a instalação só acontece quando o usuário clica (o app reinicia no fim).
//! Só aceita versões assinadas com a chave do projeto (ver `plugins.updater`
//! no tauri.conf.json).

use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub struct Updates {
    /// Versão nova encontrada e ainda não instalada.
    pub available: Option<Update>,
    /// Download/instalação em andamento.
    pub installing: bool,
}

/// Versão nova pronta para instalar (para o menu da barra).
pub fn available_version(app: &AppHandle) -> Option<String> {
    let u = app.state::<Mutex<Updates>>();
    let u = u.lock().unwrap();
    if u.installing {
        return None;
    }
    u.available.as_ref().map(|up| up.version.clone())
}

pub fn is_installing(app: &AppHandle) -> bool {
    app.state::<Mutex<Updates>>().lock().unwrap().installing
}

/// Mostra um aviso curto na nuvem do mascote.
fn notice(app: &AppHandle, text: impl Into<String>) {
    let _ = app.emit("app-notice", text.into());
}

/// Procura atualizações periodicamente (não roda em `tauri dev`).
pub fn start(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            check(&app, false).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// `manual`: o usuário pediu pelo menu, então responde mesmo quando não há nada.
pub async fn check(app: &AppHandle, manual: bool) {
    if is_installing(app) {
        return;
    }
    let result = match app.updater() {
        Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    match result {
        Ok(Some(update)) => {
            let version = update.version.clone();
            let is_new = available_version(app).as_deref() != Some(version.as_str());
            app.state::<Mutex<Updates>>().lock().unwrap().available = Some(update);
            crate::refresh_tray(app);
            if is_new || manual {
                notice(app, format!("Nova versão {version} disponível. Instale pelo menu da barra."));
            }
        }
        Ok(None) => {
            if manual {
                let current = app.package_info().version.to_string();
                notice(app, format!("Você já está na versão mais recente ({current})."));
            }
        }
        Err(e) => {
            eprintln!("[claudinho] não consegui procurar atualizações: {e}");
            if manual {
                notice(app, "Não consegui procurar atualizações agora. Tente mais tarde.");
            }
        }
    }
}

/// Baixa e instala a versão encontrada e reinicia o app.
pub fn install(app: &AppHandle) {
    let update = {
        let state = app.state::<Mutex<Updates>>();
        let mut u = state.lock().unwrap();
        if u.installing {
            return;
        }
        let Some(update) = u.available.clone() else { return };
        u.installing = true;
        update
    };
    crate::refresh_tray(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        notice(&app, format!("Baixando a versão {}…", update.version));
        match update.download_and_install(|_, _| {}, || {}).await {
            Ok(()) => app.restart(),
            Err(e) => {
                eprintln!("[claudinho] falha ao instalar a atualização: {e}");
                app.state::<Mutex<Updates>>().lock().unwrap().installing = false;
                crate::refresh_tray(&app);
                notice(&app, "Não consegui instalar a atualização. Tente de novo pelo menu da barra.");
            }
        }
    });
}
