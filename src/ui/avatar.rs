//! Topic avatars: a rounded square in the topic's colour with its icon or first
//! letter, like the Mac app.

use crate::models::{avatar_letter, Subscription};
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;

/// Icons offered for a topic (Adwaita symbolic names).
pub const TOPIC_ICONS: [&str; 24] = [
    "preferences-system-notifications-symbolic",
    "dialog-warning-symbolic",
    "network-server-symbolic",
    "drive-harddisk-symbolic",
    "computer-symbolic",
    "network-wired-symbolic",
    "changes-prevent-symbolic",
    "user-home-symbolic",
    "mail-unread-symbolic",
    "x-office-calendar-symbolic",
    "emblem-system-symbolic",
    "applications-engineering-symbolic",
    "starred-symbolic",
    "camera-photo-symbolic",
    "text-x-generic-symbolic",
    "utilities-terminal-symbolic",
    "weather-overcast-symbolic",
    "avatar-default-symbolic",
    "security-high-symbolic",
    "battery-full-symbolic",
    "printer-symbolic",
    "phone-symbolic",
    "folder-symbolic",
    "web-browser-symbolic",
];

thread_local! {
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static COLORS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Accepts "#RRGGBB" only, so nothing else can reach the stylesheet.
fn valid_hex(hex: &str) -> Option<String> {
    let h = hex.strip_prefix('#')?;
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
}

/// CSS class that paints a widget's background in `hex`.
pub fn color_class(hex: &str) -> String {
    let h = valid_hex(hex).unwrap_or_else(|| "33a474".into());
    let class = format!("topic-color-{h}");
    let added = COLORS.with(|c| c.borrow_mut().insert(h.clone()));
    if added {
        let css: String = COLORS
            .with(|c| c.borrow().iter().map(|h| format!(".topic-color-{h} {{ background-color: #{h}; }}\n")).collect());
        PROVIDER.with(|p| {
            let mut p = p.borrow_mut();
            let provider = p.get_or_insert_with(|| {
                let provider = gtk::CssProvider::new();
                if let Some(display) = gtk::gdk::Display::default() {
                    gtk::style_context_add_provider_for_display(
                        &display,
                        &provider,
                        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                    );
                }
                provider
            });
            provider.load_from_string(&css);
        });
    }
    class
}

/// An avatar for a label, icon and colour.
pub fn build(label: &str, icon: Option<&str>, color: &str, size: i32) -> gtk::Widget {
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("topic-avatar");
    frame.add_css_class(&color_class(color));
    frame.set_size_request(size, size);
    frame.set_valign(gtk::Align::Center);
    frame.set_halign(gtk::Align::Center);
    // Set explicitly so the centred child's expand flag doesn't leak to parents.
    frame.set_hexpand(false);
    frame.set_vexpand(false);
    let inner: gtk::Widget = match icon.filter(|i| !i.is_empty()) {
        Some(icon) => {
            let image = gtk::Image::from_icon_name(icon);
            image.set_pixel_size((size as f32 * 0.55) as i32);
            image.upcast()
        }
        None => {
            let l = gtk::Label::new(Some(&avatar_letter(label)));
            if size < 22 {
                l.add_css_class("caption-heading");
            } else {
                l.add_css_class("heading");
            }
            l.upcast()
        }
    };
    inner.set_hexpand(true);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    frame.append(&inner);
    frame.upcast()
}

pub fn for_subscription(sub: &Subscription, size: i32) -> gtk::Widget {
    build(&sub.display_label(), sub.icon.as_deref(), &sub.avatar_color(), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_validation() {
        assert_eq!(valid_hex("#E5634D").as_deref(), Some("e5634d"));
        assert_eq!(valid_hex("red; } * {"), None);
        assert_eq!(valid_hex("#12345"), None);
    }
}
