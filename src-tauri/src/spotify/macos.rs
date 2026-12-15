//! macOS: o app do Spotify publica `com.spotify.client.PlaybackStateChanged`
//! no centro de notificações distribuídas, com nome, artista, álbum e ID.
//!
//! O Claudinho nunca fica "ativo" (é um app acessório), e o macOS segura as
//! notificações distribuídas de apps inativos; por isso o observador é
//! registrado com entrega imediata.

use super::{announce, is_new, web_url, NowPlaying};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread};
use objc2_foundation::{
    NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNotificationSuspensionBehavior,
    NSString,
};

const NOTIFICATION: &str = "com.spotify.client.PlaybackStateChanged";

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ClaudinhoSpotifyObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(playbackChanged:))]
        fn playback_changed(&self, note: &NSNotification) {
            if let Some(info) = note.userInfo() {
                on_change(&info);
            }
        }
    }
);

impl Observer {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn get(info: &NSDictionary, key: &str) -> String {
    let key = NSString::from_str(key);
    let key: &AnyObject = &key;
    info.objectForKey(key)
        .and_then(|v| v.downcast::<NSString>().ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn on_change(info: &NSDictionary) {
    if get(info, "Player State") != "Playing" {
        return;
    }
    let id = get(info, "Track ID");
    // Anúncios não são música.
    if id.starts_with("spotify:ad:") || !is_new(&id) {
        return;
    }
    announce(NowPlaying {
        url: web_url(&id),
        id,
        name: get(info, "Name"),
        artist: get(info, "Artist"),
        album: get(info, "Album"),
        cover: None,
    });
}

pub fn start() {
    let observer = Observer::new();
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str(NOTIFICATION);
    unsafe {
        center.addObserver_selector_name_object_suspensionBehavior(
            &observer,
            sel!(playbackChanged:),
            Some(&name),
            None,
            NSNotificationSuspensionBehavior::DeliverImmediately,
        );
    }
    // O observador vive enquanto o app estiver aberto.
    std::mem::forget(observer);
}
