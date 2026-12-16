mod config;
mod context;
mod daily;
mod hooks;
mod notify;
mod server;
mod spotify;
mod state;
mod tms;
mod updates;

use serde::Serialize;
use state::{Decision, Store};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WindowEvent,
};

/// Tamanho da janela do mascote (px lógicos). Precisa bater com o tauri.conf.json.
const PET_W: f64 = 132.0;
const PET_H: f64 = 96.0;
/// Quanto a nuvem invade a área transparente acima da cabeça do mascote.
const BUBBLE_OVERLAP: f64 = 14.0;
const MARGIN: f64 = 6.0;

struct Token(String);

/// Posição do mascote e estado da nuvem de diálogo.
#[derive(Default)]
struct Pet {
    x: f64,
    y: f64,
    bubble_w: f64,
    bubble_h: f64,
    /// A nuvem tem algo para dizer.
    bubble_wanted: bool,
    /// O mascote está sendo arrastado/arremessado: a nuvem se esconde.
    moving: bool,
    hidden: bool,
}

#[derive(Clone, Copy, Serialize)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Clone, Serialize)]
struct BubbleLayout {
    /// "above" (nuvem acima do mascote, rabinho embaixo) ou "below".
    side: &'static str,
    /// Posição horizontal do rabinho dentro da nuvem.
    tail: f64,
}

pub fn broadcast(app: &AppHandle) {
    let snap = app.state::<Arc<Mutex<Store>>>().lock().unwrap().snapshot();
    let _ = app.emit("state", snap);
}

/// Um pedido de permissão chegou: garante que o mascote está visível.
pub fn attention(app: &AppHandle) {
    let was_hidden = {
        let pet = app.state::<Mutex<Pet>>();
        let mut p = pet.lock().unwrap();
        std::mem::replace(&mut p.hidden, false)
    };
    if was_hidden {
        if let Some(w) = app.get_webview_window("pet") {
            let _ = w.show();
        }
        refresh_tray(app);
    }
    let _ = app.emit("attention", ());
    update_bubble(app);
}

/// Área útil (sem barra de menus/tarefas) do monitor que contém o ponto, em px lógicos.
fn bounds_at(app: &AppHandle, px: f64, py: f64) -> Rect {
    let rects: Vec<Rect> = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let s = m.scale_factor();
            let a = m.work_area();
            Rect {
                x: a.position.x as f64 / s,
                y: a.position.y as f64 / s,
                w: a.size.width as f64 / s,
                h: a.size.height as f64 / s,
            }
        })
        .collect();
    let primary = app.primary_monitor().ok().flatten().map(|m| {
        let s = m.scale_factor();
        let a = m.work_area();
        Rect {
            x: a.position.x as f64 / s,
            y: a.position.y as f64 / s,
            w: a.size.width as f64 / s,
            h: a.size.height as f64 / s,
        }
    });
    rects
        .iter()
        .copied()
        .find(|r| px >= r.x && px < r.x + r.w && py >= r.y && py < r.y + r.h)
        .or(primary)
        .or_else(|| rects.first().copied())
        .unwrap_or(Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 })
}

/// Mostra/esconde a nuvem e a encaixa acima (ou abaixo) do mascote.
fn update_bubble(app: &AppHandle) {
    let Some(bubble) = app.get_webview_window("bubble") else { return };
    let (x, y, bw, bh, show) = {
        let pet = app.state::<Mutex<Pet>>();
        let p = pet.lock().unwrap();
        (p.x, p.y, p.bubble_w, p.bubble_h, p.bubble_wanted && !p.moving && !p.hidden && p.bubble_w > 0.0)
    };
    if !show {
        let _ = bubble.hide();
        return;
    }
    let cx = x + PET_W / 2.0;
    let b = bounds_at(app, cx, y + PET_H / 2.0);

    let above_y = y + BUBBLE_OVERLAP - bh;
    let (side, by) = if above_y >= b.y + MARGIN {
        ("above", above_y)
    } else {
        ("below", y + PET_H - 6.0)
    };
    let max_x = (b.x + b.w - bw - MARGIN).max(b.x + MARGIN);
    let bx = (cx - bw / 2.0).clamp(b.x + MARGIN, max_x);
    let tail = (cx - bx).clamp(22.0, (bw - 22.0).max(22.0));

    let _ = bubble.set_size(LogicalSize::new(bw, bh));
    let _ = bubble.set_position(LogicalPosition::new(bx, by));
    let _ = bubble.emit("bubble-layout", BubbleLayout { side, tail });
    let _ = bubble.show();
}

fn default_pet_position(app: &AppHandle) -> (f64, f64) {
    let b = bounds_at(app, f64::NAN, f64::NAN);
    // Canto inferior direito da tela principal.
    (b.x + b.w - PET_W - 40.0, b.y + b.h - PET_H - 40.0)
}

// ---------------- comandos chamados pelas janelas ----------------

#[tauri::command]
fn get_state(store: tauri::State<'_, Arc<Mutex<Store>>>) -> state::Snapshot {
    store.lock().unwrap().snapshot()
}

#[tauri::command]
fn decide(app: AppHandle, id: String, decision: String) -> Result<(), String> {
    let d = match decision.as_str() {
        "allow" => Decision::Allow,
        "always" => Decision::AllowAlways,
        "deny" => Decision::Deny,
        _ => Decision::Terminal,
    };
    let taken = app.state::<Arc<Mutex<Store>>>().lock().unwrap().take_pending(&id);
    broadcast(&app);
    match taken {
        Some((_, Some(tx))) => tx.send(d).map_err(|_| "o Claude Code já desistiu desse pedido".into()),
        _ => Err("pedido não encontrado".into()),
    }
}

/// Posição inicial sugerida para o mascote.
#[tauri::command]
fn pet_default_position(app: AppHandle) -> (f64, f64) {
    default_pet_position(&app)
}

/// Move o mascote (chamado a cada quadro durante arrasto/arremesso).
#[tauri::command]
fn move_pet(app: AppHandle, x: f64, y: f64) {
    if let Some(w) = app.get_webview_window("pet") {
        let _ = w.set_position(LogicalPosition::new(x, y));
    }
    let moving = {
        let pet = app.state::<Mutex<Pet>>();
        let mut p = pet.lock().unwrap();
        p.x = x;
        p.y = y;
        p.moving
    };
    if !moving {
        update_bubble(&app);
    }
}

#[tauri::command]
fn show_pet(app: AppHandle) {
    let hidden = app.state::<Mutex<Pet>>().lock().unwrap().hidden;
    if !hidden {
        if let Some(w) = app.get_webview_window("pet") {
            let _ = w.show();
        }
    }
}

#[tauri::command]
fn set_moving(app: AppHandle, moving: bool) {
    app.state::<Mutex<Pet>>().lock().unwrap().moving = moving;
    update_bubble(&app);
}

/// Limites da tela onde está o ponto, para o mascote quicar nas bordas.
#[tauri::command]
fn screen_bounds(app: AppHandle, x: f64, y: f64) -> Rect {
    bounds_at(&app, x, y)
}

/// A nuvem informa seu tamanho e se tem algo a dizer.
#[tauri::command]
fn set_bubble(app: AppHandle, width: f64, height: f64, visible: bool) {
    {
        let pet = app.state::<Mutex<Pet>>();
        let mut p = pet.lock().unwrap();
        p.bubble_w = width;
        p.bubble_h = height;
        p.bubble_wanted = visible;
    }
    update_bubble(&app);
}

/// Fixa a sessão escolhida na lista do mascote (None volta ao foco automático).
#[tauri::command]
fn set_focus(app: AppHandle, id: Option<String>) {
    let changed = app.state::<Arc<Mutex<Store>>>().lock().unwrap().set_focus(id);
    if changed {
        broadcast(&app);
    }
}

#[tauri::command]
fn open_details(app: AppHandle) {
    if let Some(w) = app.get_webview_window("details") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Abre a faixa transparente por onde o caminhão da cena de teste passa.
/// Ela não recebe cliques, para não atrapalhar o que estiver embaixo.
#[tauri::command]
fn truck_show(app: AppHandle, x: f64, y: f64, w: f64, h: f64) {
    if let Some(t) = app.get_webview_window("truck") {
        let _ = t.set_size(LogicalSize::new(w, h));
        let _ = t.set_position(LogicalPosition::new(x, y));
        let _ = t.set_ignore_cursor_events(true);
        let _ = t.show();
    }
}

#[tauri::command]
fn truck_hide(app: AppHandle) {
    if let Some(t) = app.get_webview_window("truck") {
        let _ = t.hide();
    }
}

/// Dispara uma animação de teste no mascote (ex.: "truck").
pub fn demo(app: &AppHandle, name: &str) {
    if name == "truck" {
        let _ = app.emit_to("pet", "demo-truck", ());
    }
    if name == "turno-longo" {
        let f = state::Finished {
            title: "48494".into(),
            duration_ms: 7 * 60_000,
            message: Some("Pronto: os testes do módulo de frete passam e o PR está aberto.".into()),
        };
        notify::turn_finished(app, &f);
    }
}

// ---------------- bandeja ----------------

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let installed = hooks::is_installed();
    let hidden = app.state::<Mutex<Pet>>().lock().unwrap().hidden;
    let status = MenuItem::with_id(
        app,
        "status",
        if installed { "Hooks instalados ✓" } else { "Hooks não instalados" },
        false,
        None::<&str>,
    )?;
    let details = MenuItem::with_id(app, "details", "Abrir detalhes", true, None::<&str>)?;
    let visibility = MenuItem::with_id(
        app,
        "toggle-pet",
        if hidden { "Mostrar o mascote" } else { "Esconder o mascote" },
        true,
        None::<&str>,
    )?;
    let recall = MenuItem::with_id(app, "recall", "Chamar o mascote de volta", true, None::<&str>)?;
    let toggle = MenuItem::with_id(
        app,
        "toggle-hooks",
        if installed { "Remover hooks do Claude Code" } else { "Instalar hooks no Claude Code" },
        true,
        None::<&str>,
    )?;
    let demo_truck = MenuItem::with_id(app, "demo-truck", "Testar: atropelamento 🚚", true, None::<&str>)?;
    let spotify = CheckMenuItem::with_id(
        app,
        "spotify",
        "Avisar músicas do Spotify",
        true,
        spotify::is_enabled(),
        None::<&str>,
    )?;
    let long_turns = CheckMenuItem::with_id(
        app,
        "notify-long-turns",
        "Notificar turnos longos (10 min ou mais)",
        true,
        notify::is_enabled(),
        None::<&str>,
    )?;
    let version = MenuItem::with_id(
        app,
        "version",
        format!("Claudinho {}", app.package_info().version),
        false,
        None::<&str>,
    )?;
    let update = match updates::available_version(app) {
        Some(v) => MenuItem::with_id(app, "update-install", format!("⬆ Instalar atualização {v} (reinicia)"), true, None::<&str>)?,
        None if updates::is_installing(app) => {
            MenuItem::with_id(app, "update-busy", "Instalando atualização…", false, None::<&str>)?
        }
        None => MenuItem::with_id(app, "update-check", "Procurar atualizações", true, None::<&str>)?,
    };
    let day = daily::current();
    let summary = Submenu::with_id(app, "summary", day.headline(), true)?;
    for (i, line) in day.lines().into_iter().enumerate() {
        if line.is_empty() {
            summary.append(&PredefinedMenuItem::separator(app)?)?;
        } else {
            summary.append(&MenuItem::with_id(app, format!("summary-{i}"), line, false, None::<&str>)?)?;
        }
    }
    let s4 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Sair do Claudinho", true, None::<&str>)?;
    let s1 = PredefinedMenuItem::separator(app)?;
    let s2 = PredefinedMenuItem::separator(app)?;
    let s3 = PredefinedMenuItem::separator(app)?;
    Menu::with_items(
        app,
        &[
            &status, &s1, &summary, &details, &visibility, &recall, &demo_truck, &spotify, &long_turns, &s2, &toggle, &s3, &version,
            &update, &s4, &quit,
        ],
    )
}

pub(crate) fn refresh_tray(app: &AppHandle) {
    if let (Ok(menu), Some(tray)) = (tray_menu(app), app.tray_by_id("main")) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn on_tray_menu(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "details" => open_details(app.clone()),
        "demo-truck" => demo(app, "truck"),
        "update-check" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { updates::check(&app, true).await });
        }
        "update-install" => updates::install(app),
        "spotify" => {
            spotify::set_enabled(!spotify::is_enabled());
            refresh_tray(app);
        }
        "notify-long-turns" => {
            notify::set_enabled(!notify::is_enabled());
            refresh_tray(app);
        }
        "toggle-pet" => {
            let hidden = {
                let pet = app.state::<Mutex<Pet>>();
                let mut p = pet.lock().unwrap();
                p.hidden = !p.hidden;
                p.hidden
            };
            if let Some(w) = app.get_webview_window("pet") {
                let _ = if hidden { w.hide() } else { w.show() };
            }
            update_bubble(app);
            refresh_tray(app);
        }
        "recall" => {
            let _ = app.emit("pet-recall", default_pet_position(app));
        }
        "toggle-hooks" => {
            let token = app.state::<Token>().0.clone();
            let result = if hooks::is_installed() { hooks::uninstall() } else { hooks::install(&token) };
            if let Err(e) = result {
                eprintln!("[claudinho] erro nos hooks: {e}");
            }
            refresh_tray(app);
        }
        _ => {}
    }
}

fn load_token() -> String {
    let dir = dirs::home_dir().unwrap_or_default().join(".claudinho");
    let path = dir.join("token");
    if let Ok(t) = std::fs::read_to_string(&path) {
        if !t.trim().is_empty() {
            return t.trim().to_string();
        }
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&path, &token);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    token
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let store = Arc::new(Mutex::new(Store::default()));
    let token = load_token();

    tauri::Builder::default()
        .manage(store)
        .manage(Token(token.clone()))
        .manage(Mutex::new(Pet::default()))
        .manage(Mutex::new(updates::Updates::default()))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            decide,
            pet_default_position,
            move_pet,
            show_pet,
            set_moving,
            screen_bounds,
            set_bubble,
            open_details,
            set_focus,
            truck_show,
            truck_hide
        ])
        .on_window_event(|window, event| {
            // Fechar a janela de detalhes só a esconde.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "details" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            // Sem ícone no Dock: o app vive no mascote e na barra de menus.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // Atualiza hooks instalados por uma versão anterior que ouvia menos eventos.
            if hooks::is_installed() && !hooks::is_current() {
                if let Err(e) = hooks::install(&token) {
                    eprintln!("[claudinho] erro ao atualizar os hooks: {e}");
                }
            }

            let handle = app.handle().clone();
            spotify::start(handle.clone());
            tauri::async_runtime::spawn(server::serve(handle.clone(), token.clone()));

            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut shown = daily::current().date;
                loop {
                    tokio::time::sleep(Duration::from_secs(300)).await;
                    h.state::<Arc<Mutex<Store>>>().lock().unwrap().prune();
                    broadcast(&h);
                    // Virou o dia: o resumo do menu volta a zero.
                    let today = daily::current().date;
                    if today != shown {
                        shown = today;
                        refresh_tray(&h);
                    }
                }
            });

            updates::start(&handle);

            let menu = tray_menu(&handle)?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Claudinho")
                .menu(&menu)
                .on_menu_event(|app, event| on_tray_menu(app, event.id.as_ref()))
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o Claudinho");
}
