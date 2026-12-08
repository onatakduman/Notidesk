//! Subscribe/edit topic, publish message and account editor dialogs.

use crate::application::App;
use crate::i18n::{tr, trf};
use crate::models::{avatar_color, same_server, AuthMode, Credential, PublishOptions, Subscription, AVATAR_PALETTE};
use crate::ui::avatar::{self, TOPIC_ICONS};
use crate::ui::window::Window;
use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

fn trimmed(e: &impl IsA<gtk::Editable>) -> String {
    e.text().trim().to_string()
}

fn non_blank(s: String) -> Option<String> {
    (!s.trim().is_empty()).then(|| s.trim().to_string())
}

fn valid_server(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && glib::Uri::parse(url, glib::UriFlags::NONE).ok().and_then(|u| u.host()).is_some()
}

pub(crate) fn valid_topic(t: &str) -> bool {
    !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(crate) fn random_topic() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..16).map(|_| ALPHABET[glib::random_int_range(0, ALPHABET.len() as i32) as usize] as char).collect()
}

/// A dialog with Cancel and a primary button in the header bar.
fn dialog_shell(title: &str, primary: &str) -> (adw::Dialog, gtk::Button, adw::PreferencesPage, gtk::Label) {
    let dialog = adw::Dialog::builder().title(title).content_width(520).build();
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let d = dialog.clone();
    cancel.connect_clicked(move |_| {
        d.close();
    });
    header.pack_start(&cancel);
    let ok = gtk::Button::with_label(primary);
    ok.add_css_class("suggested-action");
    header.pack_end(&ok);
    let page = adw::PreferencesPage::new();
    let error = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .visible(false)
        .css_classes(["error"])
        .margin_start(12)
        .margin_end(12)
        .build();
    let error_group = adw::PreferencesGroup::builder().visible(false).build();
    error_group.add(&error);
    // The group only takes space while an error is shown.
    error.bind_property("visible", &error_group, "visible").sync_create().build();
    page.add(&error_group);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));
    dialog.set_default_widget(Some(&ok));
    (dialog, ok, page, error)
}

fn show_error(label: &gtk::Label, text: &str) {
    label.set_label(text);
    label.set_visible(true);
}

/// Auth fields: method combo plus token / username / password rows.
struct AuthRows {
    mode: adw::ComboRow,
    token: adw::PasswordEntryRow,
    username: adw::EntryRow,
    password: adw::PasswordEntryRow,
    allow_none: bool,
}

impl AuthRows {
    fn new(group: &adw::PreferencesGroup, allow_none: bool) -> Rc<Self> {
        let labels: Vec<&str> = if allow_none {
            vec![tr("None"), tr("Access token"), tr("Username and password")]
        } else {
            vec![tr("Access token"), tr("Username and password")]
        };
        let mode = adw::ComboRow::builder().title(tr("Sign-in")).model(&gtk::StringList::new(&labels)).build();
        let token = adw::PasswordEntryRow::builder().title(tr("Access token")).build();
        let username = adw::EntryRow::builder().title(tr("Username")).build();
        let password = adw::PasswordEntryRow::builder().title(tr("Password")).build();
        group.add(&mode);
        group.add(&token);
        group.add(&username);
        group.add(&password);
        let rows = Rc::new(AuthRows { mode, token, username, password, allow_none });
        let r = rows.clone();
        rows.mode.connect_selected_notify(move |_| r.sync());
        rows.sync();
        rows
    }

    fn get(&self) -> AuthMode {
        let i = self.mode.selected() + if self.allow_none { 0 } else { 1 };
        AuthMode::from(i as i32)
    }

    fn set(&self, mode: AuthMode, token: &str, username: &str, password: &str) {
        let i: i32 = mode.into();
        let i = if self.allow_none { i } else { (i - 1).max(0) };
        self.mode.set_selected(i as u32);
        self.token.set_text(token);
        self.username.set_text(username);
        self.password.set_text(password);
        self.sync();
    }

    fn sync(&self) {
        let m = self.get();
        self.token.set_visible(m == AuthMode::Token);
        self.username.set_visible(m == AuthMode::UsernamePassword);
        self.password.set_visible(m == AuthMode::UsernamePassword);
    }

    fn set_visible(&self, visible: bool) {
        self.mode.set_visible(visible);
        if visible {
            self.sync();
        } else {
            self.token.set_visible(false);
            self.username.set_visible(false);
            self.password.set_visible(false);
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        match self.get() {
            AuthMode::Token if trimmed(&self.token).is_empty() => Err(tr("Enter the access token.")),
            AuthMode::UsernamePassword if trimmed(&self.username).is_empty() => Err(tr("Enter the username.")),
            _ => Ok(()),
        }
    }
}

/// Server choices in the subscribe dialog: ntfy.sh, each saved account, other.
#[derive(Clone)]
enum ServerChoice {
    NtfySh,
    Account(Credential),
    Other,
}

/// The "Appearance" section: the topic's avatar icon and colour.
struct Appearance {
    group: adw::PreferencesGroup,
    icon: RefCell<Option<String>>,
    color: RefCell<Option<String>>,
    preview: gtk::Box,
    swatches: RefCell<Vec<(Option<String>, gtk::Button)>>,
    topic: adw::EntryRow,
    label: adw::EntryRow,
}

impl Appearance {
    fn new(icon: Option<String>, color: Option<String>, topic: &adw::EntryRow, label: &adw::EntryRow) -> Rc<Self> {
        let group = adw::PreferencesGroup::builder().title(tr("Appearance")).build();
        let icon_row = adw::ActionRow::builder().title(tr("Icon")).build();
        let preview = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        preview.set_valign(gtk::Align::Center);
        icon_row.add_prefix(&preview);
        let grid = gtk::FlowBox::builder()
            .max_children_per_line(6)
            .min_children_per_line(6)
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(4)
            .row_spacing(4)
            .build();
        let popover = gtk::Popover::builder().child(&grid).build();
        let choose =
            gtk::MenuButton::builder().label(tr("Choose…")).popover(&popover).valign(gtk::Align::Center).build();
        icon_row.add_suffix(&choose);
        group.add(&icon_row);

        let color_row = adw::ActionRow::builder().title(tr("Color")).build();
        let swatch_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        swatch_box.set_valign(gtk::Align::Center);
        color_row.add_suffix(&swatch_box);
        group.add(&color_row);

        let this = Rc::new(Appearance {
            group,
            icon: RefCell::new(icon),
            color: RefCell::new(color),
            preview,
            swatches: RefCell::new(Vec::new()),
            topic: topic.clone(),
            label: label.clone(),
        });

        let mut icons: Vec<Option<&str>> = vec![None];
        icons.extend(TOPIC_ICONS.iter().map(|i| Some(*i)));
        for icon in icons {
            let button = gtk::Button::builder().css_classes(["flat"]).build();
            match icon {
                Some(name) => button.set_icon_name(name),
                None => {
                    button.set_label("A");
                    button.set_tooltip_text(Some(tr("First letter")));
                }
            }
            let t = this.clone();
            let p = popover.clone();
            let icon = icon.map(str::to_string);
            button.connect_clicked(move |_| {
                *t.icon.borrow_mut() = icon.clone();
                p.popdown();
                t.refresh();
            });
            grid.insert(&button, -1);
        }

        let mut colors: Vec<Option<String>> = vec![None];
        colors.extend(AVATAR_PALETTE.iter().map(|c| Some(c.to_string())));
        for color in colors {
            let button = gtk::Button::builder().css_classes(["color-swatch"]).valign(gtk::Align::Center).build();
            match &color {
                Some(hex) => {
                    button.add_css_class(&avatar::color_class(hex));
                    button.set_tooltip_text(Some(&crate::i18n::trf("Color {}", &[hex])));
                }
                None => {
                    button.set_icon_name("view-refresh-symbolic");
                    button.set_tooltip_text(Some(tr("Automatic color")));
                }
            }
            let t = this.clone();
            let c = color.clone();
            button.connect_clicked(move |_| {
                *t.color.borrow_mut() = c.clone();
                t.refresh();
            });
            swatch_box.append(&button);
            this.swatches.borrow_mut().push((color, button));
        }

        let t = this.clone();
        topic.connect_changed(move |_| t.refresh());
        let t = this.clone();
        label.connect_changed(move |_| t.refresh());
        this.refresh();
        this
    }

    fn auto_color(&self) -> String {
        avatar_color(self.topic.text().trim()).to_string()
    }

    fn refresh(&self) {
        while let Some(c) = self.preview.first_child() {
            self.preview.remove(&c);
        }
        let label = non_blank(self.label.text().to_string()).unwrap_or_else(|| self.topic.text().trim().to_string());
        let color = self.color.borrow().clone().unwrap_or_else(|| self.auto_color());
        self.preview.append(&avatar::build(&label, self.icon.borrow().as_deref(), &color, 32));
        let chosen = self.color.borrow().clone();
        for (c, button) in self.swatches.borrow().iter() {
            if c.is_none() {
                for class in button.css_classes() {
                    if class.starts_with("topic-color-") {
                        button.remove_css_class(&class);
                    }
                }
                button.add_css_class(&avatar::color_class(&self.auto_color()));
            }
            if *c == chosen {
                button.add_css_class("selected");
            } else {
                button.remove_css_class("selected");
            }
        }
    }
}

/// "Subscribe to Topic", also used to edit a topic.
pub fn subscribe(app: &Rc<App>, window: &Rc<Window>, editing: Option<&Subscription>) {
    let (dialog, ok, page, error) = dialog_shell(
        if editing.is_some() { tr("Edit Topic") } else { tr("Subscribe to Topic") },
        if editing.is_some() { tr("Save") } else { tr("Subscribe") },
    );

    let topic_group = adw::PreferencesGroup::builder()
        .description(tr(
            "On public servers anyone who knows a topic name can read it, so choose one that's hard to guess.",
        ))
        .build();
    let topic = adw::EntryRow::builder().title(tr("Topic")).build();
    if editing.is_none() {
        let generate = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text(tr("Generate a name that's hard to guess"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let t = topic.clone();
        generate.connect_clicked(move |_| t.set_text(&random_topic()));
        topic.add_suffix(&generate);
    }
    let label = adw::EntryRow::builder().title(tr("Display name (optional)")).build();
    topic_group.add(&topic);
    topic_group.add(&label);
    page.add(&topic_group);

    let look =
        Appearance::new(editing.and_then(|s| s.icon.clone()), editing.and_then(|s| s.color.clone()), &topic, &label);
    page.add(&look.group);

    let creds = app.settings.borrow().credentials.clone();
    let mut choices = vec![ServerChoice::NtfySh];
    choices.extend(creds.iter().cloned().map(ServerChoice::Account));
    choices.push(ServerChoice::Other);
    let names: Vec<String> = choices
        .iter()
        .map(|c| match c {
            ServerChoice::NtfySh => "ntfy.sh".to_string(),
            ServerChoice::Account(c) => c.picker_label(),
            ServerChoice::Other => tr("Other server…").to_string(),
        })
        .collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let server_group = adw::PreferencesGroup::builder().title(tr("Server")).build();
    let server = adw::ComboRow::builder().title(tr("Server")).model(&gtk::StringList::new(&name_refs)).build();
    let server_url = adw::EntryRow::builder().title(tr("Server URL")).text("https://").build();
    server_group.add(&server);
    server_group.add(&server_url);
    let auth = AuthRows::new(&server_group, true);
    page.add(&server_group);

    let mute_group = adw::PreferencesGroup::new();
    let muted = adw::SwitchRow::builder()
        .title(tr("Mute notifications"))
        .subtitle(tr("Messages are still received and kept, without notifications."))
        .build();
    mute_group.add(&muted);
    page.add(&mute_group);

    let choices = Rc::new(choices);
    let other_index = (choices.len() - 1) as u32;
    let sync = {
        let (server, server_url, auth) = (server.clone(), server_url.clone(), auth.clone());
        move || {
            let other = server.selected() == other_index;
            server_url.set_visible(other);
            auth.set_visible(other);
        }
    };

    // Initial values.
    match editing {
        None => {
            let default_server = app.settings.borrow().default_server_url.clone();
            if let Some(i) = creds.iter().position(|c| same_server(&c.server_url, &default_server)) {
                server.set_selected(i as u32 + 1);
            } else if same_server(&default_server, "https://ntfy.sh") {
                server.set_selected(0);
            } else {
                server.set_selected(other_index);
                server_url.set_text(&default_server);
            }
        }
        Some(sub) => {
            topic.set_text(&sub.topic);
            label.set_text(sub.label.as_deref().unwrap_or(""));
            muted.set_active(sub.is_muted);
            let account = creds.iter().position(|c| {
                same_server(&c.server_url, &sub.server_url)
                    && (sub.auth_mode == AuthMode::None
                        || (c.auth_mode == sub.auth_mode && c.token == sub.token && c.username == sub.username))
            });
            if same_server(&sub.server_url, "https://ntfy.sh") && sub.auth_mode == AuthMode::None {
                server.set_selected(0);
            } else if let Some(i) = account {
                server.set_selected(i as u32 + 1);
            } else {
                server.set_selected(other_index);
                server_url.set_text(&sub.server_url);
                auth.set(sub.auth_mode, &sub.token, &sub.username, &sub.password);
            }
        }
    }
    sync();
    let s = sync.clone();
    server.connect_selected_notify(move |_| s());

    let editing = editing.cloned();
    let app = app.clone();
    let win = window.clone();
    let d = dialog.clone();
    let topic_entry = topic.clone();
    let submit = move || {
        let topic_text = trimmed(&topic);
        if !valid_topic(&topic_text) {
            return show_error(&error, tr("Topic names can use letters, numbers, - and _ (up to 64 characters)."));
        }
        let mut sub = editing.clone().unwrap_or_default();
        match &choices[server.selected() as usize] {
            ServerChoice::NtfySh => {
                sub.server_url = "https://ntfy.sh".into();
                sub.auth_mode = AuthMode::None;
                sub.token.clear();
                sub.username.clear();
                sub.password.clear();
            }
            ServerChoice::Account(c) => {
                sub.server_url = c.server_url.clone();
                sub.auth_mode = c.auth_mode;
                sub.token = c.token.clone();
                sub.username = c.username.clone();
                sub.password = c.password.clone();
            }
            ServerChoice::Other => {
                let url = trimmed(&server_url);
                if !valid_server(&url) {
                    return show_error(&error, tr("Enter a server URL that starts with https:// or http://."));
                }
                if let Err(e) = auth.validate() {
                    return show_error(&error, e);
                }
                sub.server_url = url;
                sub.auth_mode = auth.get();
                sub.token = trimmed(&auth.token);
                sub.username = trimmed(&auth.username);
                sub.password = auth.password.text().to_string();
            }
        }
        sub.server_url = sub.server_url.trim_end_matches('/').to_string();
        sub.topic = topic_text;
        sub.label = non_blank(label.text().to_string());
        sub.is_muted = muted.is_active();
        sub.icon = look.icon.borrow().clone();
        sub.color = look.color.borrow().clone();

        let duplicate =
            app.manager.subscriptions().iter().any(|s| s.id != sub.id && s.matches(&sub.server_url, &sub.topic));
        if duplicate {
            return show_error(&error, tr("You're already subscribed to this topic."));
        }
        d.close();
        if editing.is_some() {
            app.manager.apply_edit(sub);
        } else {
            let id = sub.id.clone();
            app.manager.add_subscription(sub);
            win.select(crate::ui::window::Selection::Topic(id));
        }
    };
    let submit = Rc::new(submit);
    let s = submit.clone();
    ok.connect_clicked(move |_| s());
    let s = submit.clone();
    topic_entry.connect_entry_activated(move |_| s());
    dialog.present(Some(&window.win));
    topic_entry.grab_focus();
}

/// "Publish Message" with every ntfy option and a "Publish another" mode.
pub fn publish(app: &Rc<App>, window: &Rc<Window>, preselect: Option<&Subscription>) {
    let (dialog, ok, page, error) = dialog_shell(tr("Publish Message"), tr("Publish"));
    dialog.set_content_height(720);

    let subs = app.manager.subscriptions();
    let mut names: Vec<String> = subs.iter().map(|s| format!("{} — {}", s.display_label(), s.host_label())).collect();
    names.push(tr("Other topic…").into());
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let other_index = subs.len() as u32;

    let to_group = adw::PreferencesGroup::builder().title(tr("Send To")).build();
    let dest = adw::ComboRow::builder().title(tr("Topic")).model(&gtk::StringList::new(&name_refs)).build();
    let server_url = adw::EntryRow::builder()
        .title(tr("Server URL"))
        .text(app.settings.borrow().default_server_url.as_str())
        .build();
    let topic = adw::EntryRow::builder().title(tr("Topic name")).build();
    to_group.add(&dest);
    to_group.add(&server_url);
    to_group.add(&topic);
    page.add(&to_group);
    let selected = preselect.and_then(|p| subs.iter().position(|s| s.id == p.id)).map(|i| i as u32);
    dest.set_selected(selected.unwrap_or(if subs.is_empty() { other_index } else { 0 }));
    dest.set_visible(!subs.is_empty());
    let sync = {
        let (dest, server_url, topic) = (dest.clone(), server_url.clone(), topic.clone());
        move || {
            let other = dest.selected() == other_index;
            server_url.set_visible(other);
            topic.set_visible(other);
        }
    };
    sync();
    dest.connect_selected_notify(move |_| sync());

    let msg_group = adw::PreferencesGroup::builder().title(tr("Message")).build();
    let title = adw::EntryRow::builder().title(tr("Title (optional)")).build();
    msg_group.add(&title);
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .accepts_tab(false)
        .build();
    let text_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(110)
        .max_content_height(240)
        .propagate_natural_height(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&text)
        .css_classes(["card", "message-entry"])
        .build();
    text.update_property(&[gtk::accessible::Property::Label(tr("Message"))]);
    let text_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    text_box.set_margin_top(12);
    text_box.append(
        &gtk::Label::builder().label(tr("Message")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build(),
    );
    text_box.append(&text_scroll);
    let tags = adw::EntryRow::builder().title(tr("Tags (e.g. warning,backup)")).build();
    let priority = adw::ComboRow::builder()
        .title(tr("Priority"))
        .model(&gtk::StringList::new(&[tr("Min"), tr("Low"), tr("Default"), tr("High"), tr("Max")]))
        .selected(2)
        .build();
    let markdown = adw::SwitchRow::builder().title(tr("Format as Markdown")).build();
    let msg_group2 = adw::PreferencesGroup::new();
    msg_group2.add(&tags);
    msg_group2.add(&priority);
    msg_group2.add(&markdown);
    page.add(&msg_group);
    let text_group = adw::PreferencesGroup::new();
    text_group.add(&text_box);
    page.add(&text_group);
    page.add(&msg_group2);

    let more_group = adw::PreferencesGroup::new();
    let more = adw::ExpanderRow::builder()
        .title(tr("More Options"))
        .subtitle(tr("Click link, icon, attachment, delayed delivery, email and action buttons"))
        .build();
    more_group.add(&more);
    page.add(&more_group);
    let click = adw::EntryRow::builder().title(tr("Click URL")).build();
    let icon = adw::EntryRow::builder().title(tr("Icon URL")).build();
    let file_row = adw::ActionRow::builder().title(tr("File")).subtitle(tr("No file chosen")).build();
    let choose = gtk::Button::builder().label(tr("Choose…")).valign(gtk::Align::Center).build();
    let clear_file = gtk::Button::builder()
        .icon_name("edit-clear-symbolic")
        .tooltip_text(tr("Remove File"))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .visible(false)
        .build();
    file_row.add_suffix(&clear_file);
    file_row.add_suffix(&choose);
    let attach_url = adw::EntryRow::builder().title(tr("Attachment URL")).build();
    let filename = adw::EntryRow::builder().title(tr("File name")).build();
    let delay = adw::EntryRow::builder().title(tr("Delay (e.g. 30m, 9am, tomorrow 10am)")).build();
    let email = adw::EntryRow::builder().title(tr("Also email to")).build();
    let actions = adw::EntryRow::builder().title(tr("Action buttons (view, Open, https://…)")).build();
    for row in [
        click.upcast_ref::<gtk::Widget>(),
        icon.upcast_ref(),
        file_row.upcast_ref(),
        attach_url.upcast_ref(),
        filename.upcast_ref(),
        delay.upcast_ref(),
        email.upcast_ref(),
        actions.upcast_ref(),
    ] {
        more.add_row(row);
    }

    let another_group = adw::PreferencesGroup::new();
    let another = adw::SwitchRow::builder()
        .title(tr("Publish another"))
        .subtitle(tr("Keep this dialog open after publishing"))
        .build();
    another_group.add(&another);
    page.add(&another_group);

    let file: Rc<RefCell<Option<(String, glib::Bytes)>>> = Rc::new(RefCell::new(None));
    {
        let (file, file_row, clear_file, attach_url, filename, error) =
            (file.clone(), file_row.clone(), clear_file.clone(), attach_url.clone(), filename.clone(), error.clone());
        let win = window.win.clone();
        choose.connect_clicked(move |_| {
            let fd = gtk::FileDialog::builder().title(tr("Choose a File to Attach")).modal(true).build();
            let (file, file_row, clear_file, attach_url, filename, error) = (
                file.clone(),
                file_row.clone(),
                clear_file.clone(),
                attach_url.clone(),
                filename.clone(),
                error.clone(),
            );
            let win = win.clone();
            glib::spawn_future_local(async move {
                let Ok(f) = fd.open_future(Some(&win)).await else { return };
                let name = f.basename().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
                match f.load_bytes_future().await {
                    Ok((bytes, _)) => {
                        file_row.set_subtitle(&format!("{name} ({})", glib::format_size(bytes.len() as u64)));
                        if filename.text().is_empty() {
                            filename.set_text(&name);
                        }
                        *file.borrow_mut() = Some((name, bytes));
                        clear_file.set_visible(true);
                        attach_url.set_visible(false);
                    }
                    Err(e) => show_error(&error, &trf("Couldn't read the file: {}", &[e.message()])),
                }
            });
        });
    }
    {
        let (file, file_row, attach_url) = (file.clone(), file_row.clone(), attach_url.clone());
        clear_file.connect_clicked(move |b| {
            *file.borrow_mut() = None;
            file_row.set_subtitle(tr("No file chosen"));
            b.set_visible(false);
            attach_url.set_visible(true);
        });
    }

    let app = app.clone();
    let win = window.clone();
    let d = dialog.clone();
    let ok2 = ok.clone();
    ok.connect_clicked(move |_| {
        error.set_visible(false);
        let (server, topic_name, auth, shown) = if dest.selected() == other_index {
            (trimmed(&server_url), trimmed(&topic), None, trimmed(&topic))
        } else {
            let s = &subs[dest.selected() as usize];
            (s.server_url.clone(), s.topic.clone(), s.authorization_header(), s.display_label())
        };
        if !valid_server(&server) {
            return show_error(&error, tr("Enter a server URL that starts with https:// or http://."));
        }
        if !valid_topic(&topic_name) {
            return show_error(&error, tr("Choose or enter a topic (letters, numbers, - and _)."));
        }
        let buf = text.buffer();
        let body = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
        let chosen = file.borrow().clone();
        let o = PublishOptions {
            server_url: server,
            topic: topic_name.clone(),
            message: body,
            title: non_blank(title.text().to_string()),
            priority: priority.selected() as i32 + 1,
            tags: non_blank(tags.text().to_string()),
            markdown: markdown.is_active(),
            click: non_blank(click.text().to_string()),
            attach_url: if chosen.is_some() { None } else { non_blank(attach_url.text().to_string()) },
            filename: non_blank(filename.text().to_string()),
            file: chosen,
            email: non_blank(email.text().to_string()),
            delay: non_blank(delay.text().to_string()),
            icon: non_blank(icon.text().to_string()),
            actions: non_blank(actions.text().to_string()),
            auth,
        };
        ok2.set_sensitive(false);
        let (app, win, d, ok2, error, another, title, buf, filename) = (
            app.clone(),
            win.clone(),
            d.clone(),
            ok2.clone(),
            error.clone(),
            another.clone(),
            title.clone(),
            buf.clone(),
            filename.clone(),
        );
        let (file_cell, file_row, clear_file, attach_url) =
            (file.clone(), file_row.clone(), clear_file.clone(), attach_url.clone());
        glib::spawn_future_local(async move {
            let result = app.manager.publish(o, true).await;
            ok2.set_sensitive(true);
            match result {
                Err(e) => show_error(&error, &trf("Couldn't publish: {}", &[&e])),
                Ok(_) if another.is_active() => {
                    win.toast(&trf("Published to {}", &[&shown]));
                    title.set_text("");
                    buf.set_text("");
                    filename.set_text("");
                    *file_cell.borrow_mut() = None;
                    file_row.set_subtitle(tr("No file chosen"));
                    clear_file.set_visible(false);
                    attach_url.set_visible(true);
                }
                Ok(_) => {
                    d.close();
                    win.toast(&trf("Published to {}", &[&shown]));
                }
            }
        });
    });
    dialog.present(Some(&window.win));
}

/// Adds or edits a saved account. `on_save` receives the result.
pub fn account(parent: &impl IsA<gtk::Widget>, editing: Option<&Credential>, on_save: impl Fn(Credential) + 'static) {
    let (dialog, ok, page, error) =
        dialog_shell(if editing.is_some() { tr("Edit Account") } else { tr("Add Account") }, tr("Save"));
    let group = adw::PreferencesGroup::builder()
        .description(tr("Used for every topic and message on this server that has no sign-in of its own."))
        .build();
    let server = adw::EntryRow::builder().title(tr("Server URL")).text("https://").build();
    group.add(&server);
    let auth = AuthRows::new(&group, false);
    page.add(&group);
    let cred = editing.cloned().unwrap_or_default();
    if editing.is_some() {
        server.set_text(&cred.server_url);
    }
    auth.set(cred.auth_mode, &cred.token, &cred.username, &cred.password);

    let d = dialog.clone();
    ok.connect_clicked(move |_| {
        let url = trimmed(&server).trim_end_matches('/').to_string();
        if !valid_server(&url) {
            return show_error(&error, tr("Enter a server URL that starts with https:// or http://."));
        }
        if let Err(e) = auth.validate() {
            return show_error(&error, e);
        }
        let mut c = cred.clone();
        c.server_url = url;
        c.auth_mode = auth.get();
        c.token = trimmed(&auth.token);
        c.username = trimmed(&auth.username);
        c.password = auth.password.text().to_string();
        d.close();
        on_save(c);
    });
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_validation() {
        assert!(valid_topic("my_topic-1"));
        assert!(!valid_topic("bad topic"));
        assert!(!valid_topic(""));
        assert!(!valid_topic(&"a".repeat(65)));
        assert_eq!(random_topic().len(), 16);
    }

    #[test]
    fn server_validation() {
        assert!(valid_server("https://ntfy.sh"));
        assert!(!valid_server("ntfy.sh"));
    }
}
