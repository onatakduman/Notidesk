//! Opening links and running ntfy action buttons (`view`, `http`, `copy`).
//! `broadcast` is Android-only and not shown. Only http, https and mailto
//! links are opened from message content.

use crate::i18n::{tr, trf};
use crate::models::Action;
use glib::translate::IntoGlib;
use gtk::prelude::*;
use soup::prelude::*;

/// True for links Notidesk is willing to open from message content.
pub fn is_safe_url(url: &str) -> bool {
    let Ok(uri) = glib::Uri::parse(url.trim(), glib::UriFlags::NONE) else { return false };
    matches!(uri.scheme().to_lowercase().as_str(), "http" | "https" | "mailto")
}

/// Opens a link in the default app (through the OpenURI portal in Flatpak).
pub fn open_url(url: &str, parent: Option<&gtk::Window>) {
    let url = url.trim();
    if !is_safe_url(url) {
        log::warn!("refusing to open {url}: only http, https and mailto links are opened");
        return;
    }
    gtk::UriLauncher::new(url).launch(parent, gio::Cancellable::NONE, |r| {
        if let Err(e) = r {
            log::warn!("couldn't open link: {e}");
        }
    });
}

pub fn copy_text(text: &str) {
    if let Some(display) = gtk::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

/// True if the action does something on Linux (so a button is shown).
pub fn is_actionable(a: &Action) -> bool {
    match a.kind().as_str() {
        "view" => a.url.as_deref().map(is_safe_url).unwrap_or(false),
        "http" => a.url.as_deref().map(|u| u.starts_with("http://") || u.starts_with("https://")).unwrap_or(false),
        "copy" => !a.copy_value().is_empty(),
        _ => false,
    }
}

/// Tooltip text for an action button.
pub fn describe(a: &Action) -> String {
    match a.kind().as_str() {
        "view" => trf("Open {}", &[a.url.as_deref().unwrap_or("")]),
        "http" => format!(
            "{} {}",
            a.method.as_deref().filter(|m| !m.trim().is_empty()).unwrap_or("POST").to_uppercase(),
            a.url.as_deref().unwrap_or("")
        ),
        "copy" => tr("Copy to clipboard").into(),
        _ => String::new(),
    }
}

/// Runs an action. `http` requests go out on `session`; the result is reported
/// to `done` (Ok with a short status, or Err with the error).
pub fn run(
    a: &Action,
    session: &soup::Session,
    parent: Option<&gtk::Window>,
    done: impl FnOnce(Result<String, String>) + 'static,
) {
    match a.kind().as_str() {
        "view" => {
            if let Some(url) = a.url.as_deref() {
                open_url(url, parent);
            }
            done(Ok(String::new()));
        }
        "copy" => {
            copy_text(&a.copy_value());
            done(Ok(tr("Copied to clipboard").into()));
        }
        "http" => {
            let Some(url) = a.url.clone() else { return done(Err(tr("No URL").into())) };
            let method =
                a.method.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "POST".into()).to_uppercase();
            let msg = match soup::Message::new(&method, &url) {
                Ok(m) => m,
                Err(e) => return done(Err(e.to_string())),
            };
            if let Some(h) = msg.request_headers() {
                for (k, v) in a.headers.iter().flatten() {
                    h.replace(k, v);
                }
            }
            if let Some(body) = a.body.as_deref().filter(|b| !b.is_empty()) {
                msg.set_request_body_from_bytes(None, Some(&glib::Bytes::from(body.as_bytes())));
            }
            let session = session.clone();
            glib::spawn_future_local(async move {
                let r = session.send_and_read_future(&msg, glib::Priority::DEFAULT).await;
                let code = msg.status().into_glib();
                done(match r {
                    Err(e) => Err(e.message().to_string()),
                    Ok(_) if (200..300).contains(&code) => Ok(trf("{} sent", &[&method])),
                    Ok(_) => Err(format!("HTTP {code}")),
                });
            });
        }
        _ => done(Ok(String::new())),
    }
}

#[cfg(test)]
mod tests {
    use super::is_safe_url;

    #[test]
    fn only_web_and_mail_links() {
        assert!(is_safe_url("https://ntfy.sh"));
        assert!(is_safe_url("mailto:a@b.c"));
        assert!(!is_safe_url("file:///etc/passwd"));
        assert!(!is_safe_url("javascript:alert(1)"));
        assert!(!is_safe_url("not a url"));
    }
}
