//! Windows: o Spotify publica a faixa nos controles de mídia do sistema
//! (SMTC, o painel de mídia do volume), com título, artista, álbum e capa.
//!
//! Uma thread consulta a sessão do Spotify a cada 2 s (são chamadas locais do
//! WinRT, sem abrir processos). A capa só é lida quando a faixa muda.

use super::{announce, base64, is_new, NowPlaying};
use std::time::Duration;
use windows::core::{Result, HSTRING};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

const POLL: Duration = Duration::from_secs(2);
/// Capas maiores que isso não são enviadas para a nuvem.
const MAX_COVER: u64 = 2 * 1024 * 1024;

pub fn start() {
    std::thread::Builder::new()
        .name("claudinho-spotify".into())
        .spawn(|| {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let mut manager: Option<Manager> = None;
            loop {
                if manager.is_none() {
                    manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
                }
                if let Some(m) = &manager {
                    if check(m).is_err() {
                        // O serviço de mídia pode reiniciar: pede outro gerenciador.
                        manager = None;
                    }
                }
                std::thread::sleep(POLL);
            }
        })
        .ok();
}

fn spotify_session(m: &Manager) -> Result<Option<Session>> {
    for s in m.GetSessions()? {
        // "Spotify.exe" (instalador) ou "SpotifyAB.SpotifyMusic_…!Spotify" (Microsoft Store).
        if s.SourceAppUserModelId()?.to_string().to_lowercase().contains("spotify") {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

fn check(m: &Manager) -> Result<()> {
    let Some(session) = spotify_session(m)? else { return Ok(()) };
    if session.GetPlaybackInfo()?.PlaybackStatus()? != Status::Playing {
        return Ok(());
    }
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let name = props.Title()?.to_string();
    let artist = props.Artist()?.to_string();
    let album = props.AlbumTitle()?.to_string();
    // Anúncios aparecem como faixa sem artista; e sem título não há o que mostrar.
    if name.is_empty() || artist.is_empty() {
        return Ok(());
    }
    // O SMTC não expõe o ID do Spotify: artista + título + álbum identificam a faixa.
    let id = format!("smtc:{artist}\u{1f}{name}\u{1f}{album}");
    if !is_new(&id) {
        return Ok(());
    }
    let cover = props.Thumbnail().ok().and_then(|t| read_cover(&t).ok().flatten());
    announce(NowPlaying { id, name, artist, album, url: None, cover });
    Ok(())
}

/// Lê a miniatura da faixa e devolve como data URL (`data:image/jpeg;base64,…`).
fn read_cover(thumb: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Option<String>> {
    let stream = thumb.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_COVER {
        return Ok(None);
    }
    let mime: HSTRING = stream.ContentType()?;
    let mime = if mime.is_empty() { "image/jpeg".to_string() } else { mime.to_string() };
    let reader = DataReader::CreateDataReader(&stream)?;
    let loaded = reader.LoadAsync(size as u32)?.join()? as usize;
    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes)?;
    Ok(Some(format!("data:{mime};base64,{}", base64(&bytes))))
}
