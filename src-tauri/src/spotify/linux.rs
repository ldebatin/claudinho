//! Linux: o Spotify publica a faixa no D-Bus pelo padrão MPRIS
//! (`org.mpris.MediaPlayer2.spotify`), com título, artistas, álbum, ID e o link
//! da capa.
//!
//! Uma thread consulta o Spotify a cada 2 s pela sessão do D-Bus (chamada local,
//! sem abrir processos). Se o Spotify estiver fechado, a consulta só falha.

use super::{announce, is_new, web_url, NowPlaying};
use dbus::arg::{prop_cast, PropMap, RefArg};
use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
use dbus::blocking::Connection;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(2);
const BUS_NAME: &str = "org.mpris.MediaPlayer2.spotify";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

pub fn start() {
    std::thread::Builder::new()
        .name("claudinho-spotify".into())
        .spawn(|| {
            let mut conn: Option<Connection> = None;
            loop {
                if conn.is_none() {
                    conn = Connection::new_session().ok();
                }
                if let Some(c) = &conn {
                    check(c);
                }
                std::thread::sleep(POLL);
            }
        })
        .ok();
}

fn check(conn: &Connection) {
    let proxy = conn.with_proxy(BUS_NAME, PATH, Duration::from_millis(800));
    let Ok(status) = proxy.get::<String>(PLAYER, "PlaybackStatus") else { return };
    if status != "Playing" {
        return;
    }
    let Ok(meta) = proxy.get::<PropMap>(PLAYER, "Metadata") else { return };
    if let Some(track) = parse(&meta) {
        if is_new(&track.id) {
            announce(track);
        }
    }
}

/// Converte o Metadata do MPRIS. Devolve None para anúncios e faixas vazias.
fn parse(meta: &PropMap) -> Option<NowPlaying> {
    let text = |k: &str| prop_cast::<String>(meta, k).cloned().unwrap_or_default();
    // O trackid vem como caminho ("/com/spotify/track/ID") ou, em versões
    // antigas, como "spotify:track:ID".
    let raw_id = meta.get("mpris:trackid").and_then(|v| v.0.as_str()).unwrap_or("").to_string();
    let id = match raw_id.strip_prefix("/com/spotify/") {
        Some(rest) => format!("spotify:{}", rest.replace('/', ":")),
        None => raw_id,
    };
    if id.is_empty() || id.starts_with("spotify:ad:") {
        return None;
    }
    let name = text("xesam:title");
    if name.is_empty() {
        return None;
    }
    let artist = prop_cast::<Vec<String>>(meta, "xesam:artist")
        .map(|a| a.join(", "))
        .unwrap_or_default();
    // Versões antigas mandam open.spotify.com/image/…, que não abre mais.
    let cover = Some(text("mpris:artUrl"))
        .filter(|u| u.starts_with("https://"))
        .map(|u| u.replace("https://open.spotify.com/image/", "https://i.scdn.co/image/"));
    Some(NowPlaying {
        url: web_url(&id),
        id,
        name,
        artist,
        album: text("xesam:album"),
        cover,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::Variant;
    use dbus::Path;

    fn meta(trackid: Box<dyn RefArg>, artists: Vec<&str>) -> PropMap {
        let mut m = PropMap::new();
        m.insert("mpris:trackid".into(), Variant(trackid));
        m.insert("xesam:title".into(), Variant(Box::new("Never Gonna Give You Up".to_string())));
        m.insert("xesam:album".into(), Variant(Box::new("Whenever You Need Somebody".to_string())));
        m.insert(
            "xesam:artist".into(),
            Variant(Box::new(artists.into_iter().map(String::from).collect::<Vec<_>>())),
        );
        m.insert(
            "mpris:artUrl".into(),
            Variant(Box::new("https://open.spotify.com/image/ab67616d0000b273".to_string())),
        );
        m
    }

    #[test]
    fn le_o_metadata_do_spotify() {
        let t = parse(&meta(Box::new(Path::from("/com/spotify/track/4cOdK2wGLETKBW3PvgPWqT")), vec!["Rick Astley"]))
            .unwrap();
        assert_eq!(t.id, "spotify:track:4cOdK2wGLETKBW3PvgPWqT");
        assert_eq!(t.url.as_deref(), Some("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"));
        assert_eq!(t.artist, "Rick Astley");
        assert_eq!(t.cover.as_deref(), Some("https://i.scdn.co/image/ab67616d0000b273"));

        let antigo = parse(&meta(Box::new("spotify:track:abc".to_string()), vec!["A", "B"])).unwrap();
        assert_eq!(antigo.id, "spotify:track:abc");
        assert_eq!(antigo.artist, "A, B");

        assert!(parse(&meta(Box::new(Path::from("/com/spotify/ad/123")), vec![])).is_none());
    }
}
