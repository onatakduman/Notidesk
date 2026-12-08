//! One message card: icon, emoji + title, priority, time, Markdown or plain
//! body, tag chips, attachment (image preview or file card), click link and
//! action buttons. Mirrors what the ntfy web app shows.

use crate::actions;
use crate::application::App;
use crate::i18n::{tr, trf};
use crate::markdown::{self, Block};
use crate::models::avatar_color;
use crate::models::{url_on_server, Message};
use crate::ui::avatar;
use crate::ui::window::Window;
use adw::prelude::*;
use std::rc::Rc;

pub fn build(app: &Rc<App>, window: &Rc<Window>, m: &Message, show_topic: bool) -> gtk::Widget {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    card.add_css_class("card");
    card.add_css_class("message-card");
    match m.priority {
        5 => card.add_css_class("priority-max"),
        4 => card.add_css_class("priority-high"),
        _ => {}
    }

    card.append(&header(app, window, m, show_topic));

    if !m.body().trim().is_empty() {
        card.append(&body(m));
    }

    let tags = m.text_tags();
    if !tags.is_empty() {
        let flow = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(30)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(false)
            .build();
        for t in tags {
            let chip = gtk::Label::new(Some(t));
            chip.add_css_class("tag-chip");
            flow.insert(&chip, -1);
        }
        card.append(&flow);
    }

    if m.has_attachment() {
        card.append(&attachment(app, window, m));
    }

    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(url) = m.click_url().filter(|u| actions::is_safe_url(u)) {
        let host = crate::models::host_of(url);
        let link = gtk::Button::builder()
            .child(
                &adw::ButtonContent::builder()
                    .icon_name("adw-external-link-symbolic")
                    .label(if host.is_empty() { url } else { host.as_str() })
                    .build(),
            )
            .tooltip_text(url)
            .css_classes(["flat", "link-button"])
            .build();
        let url = url.to_string();
        let w = window.clone();
        link.connect_clicked(move |_| actions::open_url(&url, Some(w.win.upcast_ref())));
        bottom.append(&link);
    }
    for a in m.actions().iter().filter(|a| actions::is_actionable(a)) {
        let b = gtk::Button::with_label(a.label.as_deref().unwrap_or(tr("Open")));
        b.set_tooltip_text(Some(&actions::describe(a)));
        b.add_css_class("pill");
        b.add_css_class("small-pill");
        let a = a.clone();
        let app = app.clone();
        let w = window.clone();
        b.connect_clicked(move |_| {
            let w2 = w.clone();
            actions::run(&a, app.manager.http_session(), Some(w.win.upcast_ref()), move |r| match r {
                Ok(s) if !s.is_empty() => w2.toast(&s),
                Ok(_) => {}
                Err(e) => w2.toast(&trf("Action failed: {}", &[&e])),
            });
        });
        bottom.append(&b);
    }
    if bottom.first_child().is_some() {
        card.append(&bottom);
    }

    card.upcast()
}

fn header(app: &Rc<App>, window: &Rc<Window>, m: &Message, show_topic: bool) -> gtk::Widget {
    let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);

    if let Some(icon) = m.icon_url() {
        let pic = gtk::Picture::builder()
            .width_request(28)
            .height_request(28)
            .content_fit(gtk::ContentFit::Cover)
            .valign(gtk::Align::Center)
            .css_classes(["message-icon"])
            .build();
        pic.set_overflow(gtk::Overflow::Hidden);
        pic.set_visible(false);
        let p = pic.clone();
        app.load_texture(icon, None, move |t| {
            p.set_paintable(Some(&t));
            p.set_visible(true);
        });
        hbox.append(&pic);
    }

    let titles = gtk::Box::new(gtk::Orientation::Vertical, 1);
    titles.set_hexpand(true);
    titles.set_valign(gtk::Align::Center);
    if show_topic {
        let sub = app.manager.find_subscription(&m.server_url, &m.topic);
        let label = sub.as_ref().map(|s| s.display_label()).unwrap_or_else(|| m.topic.clone());
        let topic_line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let look = match &sub {
            Some(s) => avatar::for_subscription(s, 16),
            None => avatar::build(&label, None, avatar_color(&m.topic), 16),
        };
        topic_line.append(&look);
        topic_line
            .append(&gtk::Label::builder().label(label).xalign(0.0).css_classes(["caption-heading", "accent"]).build());
        titles.append(&topic_line);
    }
    let emoji = m.emoji_prefix();
    if m.title_text().is_some() || !emoji.is_empty() {
        let title = gtk::Label::builder()
            .label(format!("{emoji}{}", m.title_text().unwrap_or("")))
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .css_classes(["heading"])
            .build();
        titles.append(&title);
    }
    hbox.append(&titles);

    if m.priority != 3 {
        let badge = gtk::Label::new(Some(tr(m.priority_label())));
        badge.add_css_class("priority-badge");
        badge.add_css_class(match m.priority {
            5 => "max",
            4 => "high",
            _ => "low",
        });
        badge.set_valign(gtk::Align::Center);
        badge.set_tooltip_text(Some(&trf("Priority {}", &[&m.priority.to_string()])));
        hbox.append(&badge);
    }

    let time = gtk::Label::new(Some(&time_display(m.time)));
    time.add_css_class("caption");
    time.add_css_class("dim-label");
    time.set_valign(gtk::Align::Center);
    if let Ok(dt) = glib::DateTime::from_unix_local(m.time) {
        if let Ok(full) = dt.format("%A, %-d %B %Y, %H:%M:%S") {
            time.set_tooltip_text(Some(&full));
        }
    }
    hbox.append(&time);

    hbox.append(&card_menu(app, window, m));
    hbox.upcast()
}

fn time_display(unix: i64) -> String {
    let Ok(dt) = glib::DateTime::from_unix_local(unix) else { return String::new() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let fmt = if dt.ymd() == now.ymd() {
        "%H:%M"
    } else if dt.year() == now.year() {
        short_date_format()
    } else if crate::i18n::is_turkish() {
        "%-d %b %Y"
    } else {
        "%b %-d %Y"
    };
    dt.format(fmt).map(|s| s.to_string()).unwrap_or_default()
}

/// Day and month with time, in the order the UI language expects.
fn short_date_format() -> &'static str {
    if crate::i18n::is_turkish() {
        "%-d %b, %H:%M"
    } else {
        "%b %-d, %H:%M"
    }
}

fn card_menu(app: &Rc<App>, window: &Rc<Window>, m: &Message) -> gtk::MenuButton {
    let group = gio::SimpleActionGroup::new();
    let menu = gio::Menu::new();
    let add = |name: &str, label: &str, f: Box<dyn Fn()>| {
        let a = gio::SimpleAction::new(name, None);
        a.connect_activate(move |_, _| f());
        group.add_action(&a);
        menu.append(Some(label), Some(&format!("card.{name}")));
    };

    let text = if m.is_markdown() { m.plain_body() } else { m.body().to_string() };
    let w = window.clone();
    add(
        "copy",
        tr("Copy Message"),
        Box::new(move || {
            actions::copy_text(&text);
            w.toast(tr("Message copied"));
        }),
    );
    if let Some(title) = m.title_text() {
        let title = title.to_string();
        add("copy-title", tr("Copy Title"), Box::new(move || actions::copy_text(&title)));
    }
    if let Some(url) = m.click_url().filter(|u| actions::is_safe_url(u)) {
        let (u1, u2) = (url.to_string(), url.to_string());
        let w = window.clone();
        add("open-link", tr("Open Link"), Box::new(move || actions::open_url(&u1, Some(w.win.upcast_ref()))));
        add("copy-link", tr("Copy Link"), Box::new(move || actions::copy_text(&u2)));
    }
    if let Some(url) = m.attachment_url().filter(|u| actions::is_safe_url(u)) {
        let url = url.to_string();
        let w = window.clone();
        add(
            "open-attachment",
            tr("Open Attachment"),
            Box::new(move || actions::open_url(&url, Some(w.win.upcast_ref()))),
        );
    }
    let app2 = app.clone();
    let id = m.id.clone();
    let section = gio::Menu::new();
    let a = gio::SimpleAction::new("delete", None);
    a.connect_activate(move |_, _| app2.manager.delete_message(&id));
    group.add_action(&a);
    section.append(Some(tr("Delete")), Some("card.delete"));
    menu.append_section(None, &section);

    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&menu)
        .valign(gtk::Align::Center)
        .tooltip_text(tr("Message Menu"))
        .css_classes(["flat", "circular"])
        .build();
    button.insert_action_group("card", Some(&group));
    button
}

fn text_label(markup: &str) -> gtk::Label {
    let l = gtk::Label::builder()
        .use_markup(true)
        .label(markup)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .build();
    l.connect_activate_link(|label, uri| {
        let parent = label.root().and_downcast::<gtk::Window>();
        actions::open_url(uri, parent.as_ref());
        glib::Propagation::Stop
    });
    // Selectable labels grab focus on click; don't select the text when tabbing in.
    l.set_focus_on_click(false);
    l
}

fn body(m: &Message) -> gtk::Widget {
    if !m.is_markdown() {
        return text_label(&markdown::linkify(m.body())).upcast();
    }
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for block in markdown::parse(m.body()) {
        let w: gtk::Widget = match block {
            Block::Paragraph(s) => text_label(&s).upcast(),
            Block::Heading(level, s) => {
                let l = text_label(&s);
                l.add_css_class(match level {
                    1 => "title-2",
                    2 => "title-3",
                    _ => "heading",
                });
                l.upcast()
            }
            Block::Item(marker, indent, s) => {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                row.set_margin_start(indent as i32 * 16);
                let mark = gtk::Label::new(Some(&marker));
                mark.add_css_class("dim-label");
                mark.set_valign(gtk::Align::Start);
                row.append(&mark);
                let l = text_label(&s);
                l.set_hexpand(true);
                row.append(&l);
                row.upcast()
            }
            Block::Quote(s) => {
                let l = text_label(&s);
                l.add_css_class("quote-block");
                l.add_css_class("dim-label");
                l.upcast()
            }
            Block::Code(s) => {
                let l = gtk::Label::builder()
                    .label(s)
                    .xalign(0.0)
                    .selectable(true)
                    .css_classes(["code-block", "monospace"])
                    .build();
                let scroll = gtk::ScrolledWindow::builder()
                    .vscrollbar_policy(gtk::PolicyType::Never)
                    .propagate_natural_height(true)
                    .child(&l)
                    .build();
                scroll.upcast()
            }
            Block::Rule => gtk::Separator::new(gtk::Orientation::Horizontal).upcast(),
        };
        vbox.append(&w);
    }
    vbox.upcast()
}

fn attachment(app: &Rc<App>, window: &Rc<Window>, m: &Message) -> gtk::Widget {
    let url = m.attachment_url().unwrap_or_default().to_string();
    let expired = m.attachment_expired();
    let kind = m.attachment_kind().unwrap_or(crate::models::AttachmentKind::File);

    let card = file_card(window, m, &url, kind, expired);
    if kind != crate::models::AttachmentKind::Image || expired {
        return card;
    }

    // Images: the file card stays until the preview has loaded.
    let pic = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::ScaleDown)
        .halign(gtk::Align::Start)
        .visible(false)
        .css_classes(["attachment-image"])
        .build();
    pic.set_overflow(gtk::Overflow::Hidden);
    pic.set_tooltip_text(Some(&m.attachment_name()));
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.append(&pic);
    frame.append(&card);
    let (p, c) = (pic.clone(), card.clone());
    // Send credentials only to the message's own server.
    let auth = url_on_server(&url, &m.server_url).then(|| app.manager.auth_for_server(&m.server_url)).flatten();
    app.load_texture(&url, auth, move |t| {
        let h = (t.height() as f64).min(360.0);
        let w = (t.width() as f64) * (h / t.height().max(1) as f64);
        p.set_size_request((w as i32).max(1), (h as i32).max(1));
        p.set_paintable(Some(&t));
        p.set_visible(true);
        c.set_visible(false);
    });
    let click = gtk::GestureClick::new();
    let w = window.clone();
    click.connect_released(move |_, _, _, _| actions::open_url(&url, Some(w.win.upcast_ref())));
    pic.add_controller(click);
    pic.set_cursor_from_name(Some("pointer"));
    frame.upcast()
}

fn file_card(
    window: &Rc<Window>,
    m: &Message,
    url: &str,
    kind: crate::models::AttachmentKind,
    expired: bool,
) -> gtk::Widget {
    let url = url.to_string();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.add_css_class("attachment-card");
    let icon = gtk::Image::from_icon_name(kind.icon_name());
    icon.set_pixel_size(24);
    row.append(&icon);
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_hexpand(true);
    labels.append(
        &gtk::Label::builder()
            .label(m.attachment_name())
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build(),
    );
    let mut details = Vec::new();
    if let Some(size) = m.attachment.as_ref().and_then(|a| a.size).filter(|s| *s > 0) {
        details.push(glib::format_size(size as u64).to_string());
    }
    if expired {
        details.push(tr("Expired").into());
    } else if let Some(e) = m.attachment.as_ref().and_then(|a| a.expires).filter(|e| *e > 0) {
        if let Ok(dt) = glib::DateTime::from_unix_local(e) {
            if let Ok(s) = dt.format(short_date_format()) {
                details.push(trf("Expires {}", &[&s]));
            }
        }
    }
    if !details.is_empty() {
        labels.append(
            &gtk::Label::builder().label(details.join(" · ")).xalign(0.0).css_classes(["caption", "dim-label"]).build(),
        );
    }
    row.append(&labels);
    if !expired && actions::is_safe_url(&url) {
        let open = gtk::Button::from_icon_name("folder-download-symbolic");
        open.set_tooltip_text(Some(tr("Open or Download")));
        open.add_css_class("flat");
        open.set_valign(gtk::Align::Center);
        let w = window.clone();
        open.connect_clicked(move |_| actions::open_url(&url, Some(w.win.upcast_ref())));
        row.append(&open);
    }
    row.upcast()
}
