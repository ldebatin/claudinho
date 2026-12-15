//! Avisa quando o Spotify troca de música, em cada sistema:
//!
//! - macOS: notificação distribuída `com.spotify.client.PlaybackStateChanged`;
//! - Windows: controles de mídia do sistema (SMTC), que já trazem a capa;
//! - Linux: MPRIS no D-Bus (`org.mpris.MediaPlayer2.spotify`), com o link da capa.
//!
//! Nenhum precisa de login ou API. A parte comum (ligar/desligar, não repetir a
//! mesma faixa, avisar as janelas) fica aqui.

use crate::config;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

static APP: OnceLock<AppHandle> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(true);
/// Última faixa anunciada: pausar e voltar a tocar a mesma não repete o aviso.
static LAST_TRACK: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct NowPlaying {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    /// Link da faixa no open.spotify.com (a nuvem busca a capa por ele).
    pub url: Option<String>,
    /// Capa pronta (data URL no Windows, link no Linux), quando o sistema fornece.
    pub cover: Option<String>,
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Liga/desliga os avisos (menu da barra) e guarda a escolha.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    if !on {
        // Ao religar, a música que estiver tocando é anunciada de novo.
        LAST_TRACK.lock().unwrap().clear();
    }
    config::set_bool("spotify", on);
}

/// A faixa é nova (e os avisos estão ligados)? Marca como anunciada.
/// Separado de `announce` para o Windows só ler a capa quando valer a pena.
pub(crate) fn is_new(id: &str) -> bool {
    if !is_enabled() || id.is_empty() {
        return false;
    }
    let mut last = LAST_TRACK.lock().unwrap();
    if *last == id {
        return false;
    }
    *last = id.to_string();
    true
}

/// Avisa as janelas (mascote dança, nuvem mostra o cartão).
pub(crate) fn announce(track: NowPlaying) {
    eprintln!("[claudinho] Spotify: {} — {}", track.artist, track.name);
    if let Some(app) = APP.get() {
        let _ = app.emit("spotify-track", track);
    }
}

/// "spotify:track:ID" → "https://open.spotify.com/track/ID" (faixas e episódios).
pub(crate) fn web_url(id: &str) -> Option<String> {
    let mut parts = id.split(':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("spotify"), Some(kind @ ("track" | "episode")), Some(code)) if !code.is_empty() => {
            Some(format!("https://open.spotify.com/{kind}/{code}"))
        }
        _ => None,
    }
}

/// Base64 padrão (RFC 4648), para a capa do Windows virar data URL.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Começa a ouvir o Spotify. Chamar uma vez, na thread principal (setup).
pub fn start(app: AppHandle) {
    ENABLED.store(config::get_bool("spotify", true), Ordering::Relaxed);
    if APP.set(app).is_err() {
        return;
    }
    #[cfg(target_os = "macos")]
    macos::start();
    #[cfg(target_os = "windows")]
    windows::start();
    #[cfg(target_os = "linux")]
    linux::start();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_da_faixa() {
        assert_eq!(
            web_url("spotify:track:4cOdK2wGLETKBW3PvgPWqT").as_deref(),
            Some("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT")
        );
        assert_eq!(web_url("spotify:local:Artista:Album:Faixa:200"), None);
        assert_eq!(web_url(""), None);
    }

    #[test]
    fn base64_padrao() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[0xff, 0xd8, 0xff, 0xe0]), "/9j/4A==");
    }

    #[test]
    fn mesma_faixa_nao_repete_e_desligado_nao_avisa() {
        ENABLED.store(true, Ordering::Relaxed);
        LAST_TRACK.lock().unwrap().clear();
        assert!(is_new("spotify:track:a"));
        assert!(!is_new("spotify:track:a"));
        assert!(is_new("spotify:track:b"));
        ENABLED.store(false, Ordering::Relaxed);
        assert!(!is_new("spotify:track:c"));
        ENABLED.store(true, Ordering::Relaxed);
    }
}
