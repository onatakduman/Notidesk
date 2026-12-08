//! JSON state in `$XDG_DATA_HOME/notidesk` (inside Flatpak that is
//! `~/.var/app/<app-id>/data/notidesk`): `subscriptions.json`, `messages.json`
//! and `settings.json`, the same files the Windows and Mac apps keep.
//! Files are written atomically and readable only by the user, since
//! subscriptions and accounts can hold tokens and passwords.

use crate::models::{Message, Settings, Subscription};
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

#[derive(Clone)]
pub struct Persistence {
    dir: PathBuf,
}

impl Persistence {
    pub fn new() -> Self {
        let dir = std::env::var_os("NOTIDESK_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| glib::user_data_dir().join("notidesk"));
        if let Err(e) = fs::create_dir_all(&dir) {
            log::warn!("can't create data dir {}: {e}", dir.display());
        }
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        Persistence { dir }
    }

    /// Folder for sounds the user imported.
    pub fn sounds_dir(&self) -> PathBuf {
        self.dir.join("sounds")
    }

    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let path = self.dir.join(name);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("ignoring unreadable {}: {e}", path.display());
                T::default()
            }),
            Err(_) => T::default(),
        }
    }

    fn save<T: Serialize + ?Sized>(&self, name: &str, value: &T) {
        let path = self.dir.join(name);
        let tmp = self.dir.join(format!(".{name}.tmp"));
        let result = (|| -> std::io::Result<()> {
            let json = serde_json::to_vec_pretty(value)?;
            let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
            fs::rename(&tmp, &path)
        })();
        if let Err(e) = result {
            log::warn!("can't save {}: {e}", path.display());
        }
    }

    pub fn load_subscriptions(&self) -> Vec<Subscription> {
        self.load("subscriptions.json")
    }

    pub fn save_subscriptions(&self, subs: &[Subscription]) {
        self.save("subscriptions.json", subs)
    }

    /// Newest first.
    pub fn load_messages(&self) -> Vec<Message> {
        self.load("messages.json")
    }

    pub fn save_messages(&self, messages: &[Message]) {
        self.save("messages.json", messages)
    }

    pub fn load_settings(&self) -> Settings {
        self.load("settings.json")
    }

    pub fn save_settings(&self, settings: &Settings) {
        self.save("settings.json", settings)
    }
}
