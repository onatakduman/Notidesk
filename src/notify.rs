//! Desktop notifications through `GNotification`. Inside Flatpak GLib sends
//! them through the notification portal; elsewhere through
//! org.freedesktop.Notifications or GNOME Shell directly.
//!
//! Mirrors the ntfy clients: emoji tags prefix the title, min/low priority
//! messages arrive quietly (low urgency, no banner on GNOME), an image
//! attachment or the message icon is shown, and up to three view/http/copy
//! action buttons are offered.

use crate::actions;
use crate::i18n::tr;
use crate::models::{topic_key, Action, Message};
use gio::prelude::*;
use serde::{Deserialize, Serialize};
use soup::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// Largest image shown in a notification.
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

/// Target of the `app.notification-action` action.
#[derive(Serialize, Deserialize)]
pub struct ActionTarget {
    pub notification_id: String,
    pub action: Action,
}

#[derive(Default)]
pub struct Notifier {
    /// Notification ids shown per topic, so they can be withdrawn once read.
    shown: RefCell<HashMap<String, Vec<String>>>,
}

fn priority(p: i32) -> gio::NotificationPriority {
    match p {
        ..=2 => gio::NotificationPriority::Low,
        4 => gio::NotificationPriority::High,
        5.. => gio::NotificationPriority::Urgent,
        _ => gio::NotificationPriority::Normal,
    }
}

impl Notifier {
    /// Shows a notification for `m`. `auth` is used to download attachments
    /// from protected servers.
    pub fn show(
        &self,
        app: &gio::Application,
        session: &soup::Session,
        m: &Message,
        topic_label: &str,
        auth: Option<String>,
    ) {
        let title = m.title_text().map(str::to_string).unwrap_or_else(|| topic_label.to_string());
        let n = gio::Notification::new(&format!("{}{}", m.emoji_prefix(), title));

        let mut body = m.plain_body();
        if body.is_empty() && m.has_attachment() {
            body = format!("📎 {}", m.attachment_name());
        }
        if body.is_empty() {
            body = tr("New message").into();
        }
        if m.title_text().is_some() {
            body = format!("{topic_label}: {body}");
        }
        let tags = m.text_tags();
        if !tags.is_empty() {
            body.push('\n');
            body.push_str(&tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
        }
        n.set_body(Some(&body));
        n.set_priority(priority(m.priority));
        n.set_category(Some("im.received"));

        match m.click_url().filter(|u| actions::is_safe_url(u)) {
            Some(url) => n.set_default_action_and_target_value("app.open-url", Some(&url.to_variant())),
            None => n.set_default_action_and_target_value(
                "app.open-topic",
                Some(&format!("{}\n{}", m.server_url, m.topic).to_variant()),
            ),
        }

        let id = if m.id.is_empty() { glib::uuid_string_random().to_string() } else { format!("msg-{}", m.id) };
        for a in m.actions().iter().filter(|a| actions::is_actionable(a)).take(3) {
            let target = ActionTarget { notification_id: id.clone(), action: a.clone() };
            if let Ok(json) = serde_json::to_string(&target) {
                n.add_button_with_target_value(
                    a.label.as_deref().unwrap_or(tr("Open")),
                    "app.notification-action",
                    Some(&json.to_variant()),
                );
            }
        }

        self.shown.borrow_mut().entry(topic_key(&m.server_url, &m.topic)).or_default().push(id.clone());

        let image = if m.has_image_attachment() && !m.attachment_expired() {
            m.attachment_url().map(|u| (u.to_string(), auth.filter(|_| crate::models::url_on_server(u, &m.server_url))))
        } else {
            m.icon_url().map(|u| (u.to_string(), None))
        };
        let Some((url, auth)) = image else {
            app.send_notification(Some(&id), &n);
            return;
        };
        let app = app.clone();
        let session = session.clone();
        glib::spawn_future_local(async move {
            if let Some(bytes) = download(&session, &url, auth, MAX_IMAGE_BYTES).await {
                n.set_icon(&gio::BytesIcon::new(&bytes));
            }
            app.send_notification(Some(&id), &n);
        });
    }

    /// Withdraws the notifications of a topic (after the user reads it).
    pub fn withdraw_topic(&self, app: &gio::Application, server: &str, topic: &str) {
        if let Some(ids) = self.shown.borrow_mut().remove(&topic_key(server, topic)) {
            for id in ids {
                app.withdraw_notification(&id);
            }
        }
    }

    pub fn send_test(&self, app: &gio::Application, session: &soup::Session) {
        let m = Message {
            id: glib::uuid_string_random().to_string(),
            event: "message".into(),
            topic: "Notidesk".into(),
            title: Some(tr("Notifications work").into()),
            message: Some(tr("This is how messages from your topics will appear.").into()),
            tags: Some(vec!["white_check_mark".into()]),
            priority: 3,
            ..Default::default()
        };
        self.show(app, session, &m, "Notidesk", None);
    }
}

/// Downloads an image for a notification. Retries without auth, since
/// external icon hosts may reject an unexpected Authorization header.
pub async fn download(session: &soup::Session, url: &str, auth: Option<String>, max: usize) -> Option<glib::Bytes> {
    if let Some(bytes) = fetch(session, url, auth.as_deref(), max).await {
        return Some(bytes);
    }
    match auth {
        Some(_) => fetch(session, url, None, max).await,
        None => None,
    }
}

async fn fetch(session: &soup::Session, url: &str, auth: Option<&str>, max: usize) -> Option<glib::Bytes> {
    let msg = soup::Message::new("GET", url).ok()?;
    if let (Some(a), Some(h)) = (auth, msg.request_headers()) {
        h.append("Authorization", a);
    }
    let bytes = session.send_and_read_future(&msg, glib::Priority::DEFAULT).await.ok()?;
    let code = glib::translate::IntoGlib::into_glib(msg.status());
    ((200..300).contains(&code) && !bytes.is_empty() && bytes.len() <= max).then_some(bytes)
}
