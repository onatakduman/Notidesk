//! Desktop integration: running in the background and starting at login
//! (Background portal inside Flatpak, an XDG autostart entry outside it), and
//! reconnecting after resume from suspend (logind) or a network change.

use crate::config::APP_ID;
use gio::prelude::*;
use std::path::PathBuf;

pub fn is_flatpak() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// Asks the desktop to let Notidesk run without a window and, with
/// `autostart`, to start it (hidden) at login.
pub fn request_background(autostart: bool) {
    if is_flatpak() {
        glib::spawn_future_local(async move {
            if let Err(e) = portal_request_background(autostart).await {
                log::warn!("background portal request failed: {e}");
            }
        });
    } else if let Err(e) = set_autostart_file(autostart) {
        log::warn!("can't update the autostart entry: {e}");
    }
}

async fn portal_request_background(autostart: bool) -> Result<(), glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    let options = glib::VariantDict::new(None);
    options.insert("handle_token", format!("notidesk{}", glib::random_int()));
    options.insert("reason", crate::i18n::tr("Receive ntfy notifications while the window is closed."));
    options.insert("autostart", autostart);
    options.insert("commandline", vec!["notidesk".to_string(), "--background".to_string()]);
    options.insert("dbus-activatable", false);
    let params = ("", options.end()).to_variant();
    bus.call_future(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Background",
        "RequestBackground",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await?;
    log::info!("requested background permission (autostart: {autostart})");
    Ok(())
}

/// Shows a short status line for the app in the desktop's background apps list.
pub fn set_background_status(message: &str) {
    if !is_flatpak() {
        return;
    }
    let message: String = message.chars().take(96).collect();
    glib::spawn_future_local(async move {
        let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return };
        let options = glib::VariantDict::new(None);
        options.insert("message", message);
        let params = (options.end(),).to_variant();
        let _ = bus
            .call_future(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Background",
                "SetStatus",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                -1,
            )
            .await;
    });
}

/// Shows the unread count on the app's dock/taskbar icon through the Unity
/// launcher API (KDE Plasma, Dash to Dock/Panel and others read it; plain GNOME
/// Shell has no badges).
pub fn set_launcher_count(count: usize) {
    glib::spawn_future_local(async move {
        let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else { return };
        let props = glib::VariantDict::new(None);
        props.insert("count", count as i64);
        props.insert("count-visible", count > 0);
        let params = (format!("application://{APP_ID}.desktop"), props.end()).to_variant();
        if let Err(e) = bus.emit_signal(
            None,
            "/io/github/onatakduman/Notidesk",
            "com.canonical.Unity.LauncherEntry",
            "Update",
            Some(&params),
        ) {
            log::debug!("launcher count not sent: {e}");
        }
    });
}

fn autostart_path() -> PathBuf {
    glib::user_config_dir().join("autostart").join(format!("{APP_ID}.desktop"))
}

fn set_autostart_file(enabled: bool) -> std::io::Result<()> {
    let path = autostart_path();
    if !enabled {
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    // Inside a snap the binary lives under a revision-specific path that changes on
    // every update, so point the entry at the stable /snap/bin launcher instead.
    let exe = match std::env::var_os("SNAP_NAME") {
        Some(name) => PathBuf::from("/snap/bin").join(name),
        None => std::env::current_exe()?,
    };
    std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
    std::fs::write(
        &path,
        format!(
            "[Desktop Entry]\nType=Application\nName=Notidesk\nComment=ntfy notifications\nExec=\"{}\" --background\nIcon={APP_ID}\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
            exe.display()
        ),
    )
}

/// Calls `on_change` with a reason when streams should reconnect: after resume
/// from suspend, or when the network comes back.
pub fn watch_connectivity(on_change: impl Fn(&str) + Clone + 'static) {
    let monitor = gio::NetworkMonitor::default();
    let was_down = std::cell::Cell::new(false);
    let cb = on_change.clone();
    monitor.connect_network_changed(move |_, available| {
        if !available {
            was_down.set(true);
        } else if was_down.replace(false) {
            cb("network");
        }
    });

    glib::spawn_future_local(async move {
        let bus = match gio::bus_get_future(gio::BusType::System).await {
            Ok(bus) => bus,
            Err(e) => {
                log::info!("no system bus, won't watch for resume: {e}");
                return;
            }
        };
        #[allow(deprecated)]
        let _id = bus.signal_subscribe(
            Some("org.freedesktop.login1"),
            Some("org.freedesktop.login1.Manager"),
            Some("PrepareForSleep"),
            Some("/org/freedesktop/login1"),
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, params| {
                // PrepareForSleep(false) is sent after resume.
                if let Some((false,)) = params.get::<(bool,)>() {
                    on_change("resume");
                }
            },
        );
        // Keep the connection (and with it the subscription) for the app's lifetime.
        std::mem::forget(bus);
    });
}
