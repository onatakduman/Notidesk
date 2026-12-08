//! Preferences: General, Notifications and Accounts.

use crate::application::App;
use crate::i18n::{self, tr};
use crate::models::Theme;
use crate::ui::dialogs;
use crate::{sound, system};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Opens Preferences; `page` names the page to show ("general", "notifications", "accounts").
pub fn show(app: &Rc<App>, page: Option<&str>) {
    let s = app.settings.borrow().clone();
    let dialog = adw::PreferencesDialog::new();
    dialog.set_search_enabled(false);

    // ----- General ------------------------------------------------------
    let general = adw::PreferencesPage::builder()
        .name("general")
        .title(tr("General"))
        .icon_name("emblem-system-symbolic")
        .build();

    let server_group = adw::PreferencesGroup::builder()
        .title(tr("Server"))
        .description(tr("The default server is pre-filled when you subscribe or publish."))
        .build();
    let default_server = adw::EntryRow::builder()
        .title(tr("Default server"))
        .text(s.default_server_url.as_str())
        .show_apply_button(true)
        .build();
    let a = app.clone();
    default_server.connect_apply(move |row| {
        let url = row.text().trim().trim_end_matches('/').to_string();
        if url.starts_with("https://") || url.starts_with("http://") {
            row.remove_css_class("error");
            a.update_settings(|s| s.default_server_url = url);
        } else {
            row.add_css_class("error");
        }
    });
    server_group.add(&default_server);
    general.add(&server_group);

    let behavior = adw::PreferencesGroup::builder().title(tr("Behavior")).build();
    let background = adw::SwitchRow::builder()
        .title(tr("Run in background"))
        .subtitle(tr("Keep receiving notifications after the window is closed"))
        .active(s.run_in_background)
        .build();
    let a = app.clone();
    background.connect_active_notify(move |r| {
        let v = r.is_active();
        a.update_settings(|s| s.run_in_background = v);
    });
    behavior.add(&background);
    let login = adw::SwitchRow::builder()
        .title(tr("Start at login"))
        .subtitle(if system::is_flatpak() {
            tr("Start hidden when you log in (the desktop may ask for permission)")
        } else {
            tr("Start hidden when you log in")
        })
        .active(s.launch_at_login)
        .build();
    let a = app.clone();
    login.connect_active_notify(move |r| {
        let v = r.is_active();
        a.update_settings(|s| s.launch_at_login = v);
    });
    behavior.add(&login);
    general.add(&behavior);

    let display = adw::PreferencesGroup::builder().title(tr("Display")).build();
    let language = adw::ComboRow::builder()
        .title(tr("Language"))
        .model(&gtk::StringList::new(&[tr("System"), "English", "Türkçe"]))
        .selected(match s.language.as_str() {
            i18n::ENGLISH => 1,
            i18n::TURKISH_CODE => 2,
            _ => 0,
        })
        .build();
    let a = app.clone();
    let d = dialog.clone();
    language.connect_selected_notify(move |r| {
        let code = match r.selected() {
            1 => i18n::ENGLISH,
            2 => i18n::TURKISH_CODE,
            _ => i18n::SYSTEM,
        };
        a.update_settings(|s| s.language = code.to_string());
        // Rebuild the window and this dialog in the new language.
        let (a, d) = (a.clone(), d.clone());
        glib::idle_add_local_once(move || {
            d.close();
            a.reload_ui();
            show(&a, Some("general"));
        });
    });
    display.add(&language);
    let theme = adw::ComboRow::builder()
        .title(tr("Appearance"))
        .model(&gtk::StringList::new(&[tr("Follow system"), tr("Light"), tr("Dark")]))
        .selected(match s.theme {
            Theme::Default => 0,
            Theme::Light => 1,
            Theme::Dark => 2,
        })
        .build();
    let a = app.clone();
    theme.connect_selected_notify(move |r| {
        let t = match r.selected() {
            1 => Theme::Light,
            2 => Theme::Dark,
            _ => Theme::Default,
        };
        a.update_settings(|s| s.theme = t);
    });
    display.add(&theme);
    let order = adw::ComboRow::builder()
        .title(tr("Message order"))
        .model(&gtk::StringList::new(&[tr("Newest on top"), tr("Oldest on top")]))
        .selected(if s.newest_first { 0 } else { 1 })
        .build();
    let a = app.clone();
    order.connect_selected_notify(move |r| {
        let v = r.selected() == 0;
        a.update_settings(|s| s.newest_first = v);
    });
    display.add(&order);
    let history = adw::SpinRow::builder()
        .title(tr("History size"))
        .subtitle(tr("Messages kept on this computer"))
        .adjustment(&gtk::Adjustment::new(s.max_history as f64, 50.0, 10000.0, 50.0, 500.0, 0.0))
        .build();
    let a = app.clone();
    history.connect_value_notify(move |r| {
        let v = r.value() as usize;
        a.update_settings(|s| s.max_history = v);
    });
    display.add(&history);
    general.add(&display);
    dialog.add(&general);

    // ----- Notifications ------------------------------------------------
    let notif = adw::PreferencesPage::builder()
        .name("notifications")
        .title(tr("Notifications"))
        .icon_name("preferences-system-notifications-symbolic")
        .build();
    let group = adw::PreferencesGroup::builder()
        .description(tr("Muted topics still receive messages; they just don't show notifications."))
        .build();
    let enabled = adw::SwitchRow::builder().title(tr("Show notifications")).active(s.notifications_enabled).build();
    let a = app.clone();
    enabled.connect_active_notify(move |r| {
        let v = r.is_active();
        a.update_settings(|s| s.notifications_enabled = v);
    });
    group.add(&enabled);
    let min = adw::ComboRow::builder()
        .title(tr("Only notify for"))
        .model(&gtk::StringList::new(&[
            tr("All messages"),
            tr("Low priority and above"),
            tr("Default priority and above"),
            tr("High priority and above"),
            tr("Urgent only"),
        ]))
        .selected((s.min_notification_priority.clamp(1, 5) - 1) as u32)
        .build();
    let a = app.clone();
    min.connect_selected_notify(move |r| {
        let v = r.selected() as i32 + 1;
        a.update_settings(|s| s.min_notification_priority = v);
    });
    enabled.bind_property("active", &min, "sensitive").sync_create().build();
    group.add(&min);
    notif.add(&group);

    let sound_group = adw::PreferencesGroup::builder()
        .title(tr("Sound"))
        .description(tr("Low and minimum priority messages arrive quietly, without a sound."))
        .build();
    let normal = adw::ComboRow::builder().title(tr("Sound")).build();
    let high = adw::ComboRow::builder().title(tr("High priority sound")).build();
    for (row, high_priority) in [(&normal, false), (&high, true)] {
        let play = gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text(tr("Play sound"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let a = app.clone();
        play.connect_clicked(move |_| {
            let s = a.settings.borrow().clone();
            let key = if high_priority { s.sound_key(4) } else { s.notification_sound.as_str() };
            sound::play(key, &s, &a.persistence.sounds_dir());
        });
        row.add_suffix(&play);
        sound_group.add(row);
    }
    enabled.bind_property("active", &sound_group, "sensitive").sync_create().build();
    notif.add(&sound_group);

    let custom = adw::PreferencesGroup::builder()
        .title(tr("Custom sounds"))
        .description(tr("Any audio file up to 30 seconds. Added sounds appear in the sound menus above."))
        .build();
    notif.add(&custom);
    let add_sound_group = adw::PreferencesGroup::new();
    let add_sound = adw::ButtonRow::builder().title(tr("Add Sound…")).start_icon_name("list-add-symbolic").build();
    add_sound_group.add(&add_sound);
    notif.add(&add_sound_group);

    let sounds = Rc::new(Sounds {
        app: app.clone(),
        dialog: dialog.clone(),
        normal,
        high,
        custom,
        rows: RefCell::new(Vec::new()),
        keys: RefCell::new(Vec::new()),
        filling: Cell::new(false),
    });
    fill_sounds(&sounds);
    let sd = sounds.clone();
    sounds.normal.connect_selected_notify(move |r| {
        if sd.filling.get() {
            return;
        }
        if let Some(key) = sd.keys.borrow().get(r.selected() as usize).cloned() {
            sd.app.update_settings(|s| s.notification_sound = key);
        }
    });
    let sd = sounds.clone();
    sounds.high.connect_selected_notify(move |r| {
        if sd.filling.get() {
            return;
        }
        let key = match r.selected() {
            0 => String::new(),
            i => sd.keys.borrow().get(i as usize - 1).cloned().unwrap_or_default(),
        };
        sd.app.update_settings(|s| s.high_priority_sound = key);
    });
    let sd = sounds.clone();
    add_sound.connect_activated(move |_| import_sound(&sd));

    let test_group = adw::PreferencesGroup::new();
    let test =
        adw::ButtonRow::builder().title(tr("Send Test Notification")).start_icon_name("mail-send-symbolic").build();
    let a = app.clone();
    test.connect_activated(move |_| a.send_test_notification());
    test_group.add(&test);
    notif.add(&test_group);
    dialog.add(&notif);

    // ----- Accounts -----------------------------------------------------
    let accounts = adw::PreferencesPage::builder()
        .name("accounts")
        .title(tr("Accounts"))
        .icon_name("system-users-symbolic")
        .build();
    let list = adw::PreferencesGroup::builder()
        .title(tr("Saved Accounts"))
        .description(tr(
            "Sign in to servers that need it. Topics on that server use this account unless the topic has its own sign-in.",
        ))
        .build();
    accounts.add(&list);
    let add_group = adw::PreferencesGroup::new();
    let add = adw::ButtonRow::builder().title(tr("Add Account")).start_icon_name("list-add-symbolic").build();
    add_group.add(&add);
    accounts.add(&add_group);
    dialog.add(&accounts);

    let ctx = Rc::new(Accounts { app: app.clone(), list, rows: Default::default(), dialog: dialog.clone() });
    fill_accounts(&ctx);
    let c = ctx.clone();
    add.connect_activated(move |_| {
        let c2 = c.clone();
        dialogs::account(&c.dialog, None, move |cred| {
            c2.app.update_settings(|s| s.credentials.push(cred.clone()));
            fill_accounts(&c2);
        });
    });

    if let Some(name) = page {
        dialog.set_visible_page_name(name);
    }
    dialog.present(Some(&app.window().win));
}

struct Sounds {
    app: Rc<App>,
    dialog: adw::PreferencesDialog,
    normal: adw::ComboRow,
    high: adw::ComboRow,
    custom: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    /// Sound keys in picker order (the high priority picker has "Same as above" first).
    keys: RefCell<Vec<String>>,
    filling: Cell<bool>,
}

/// (Re)fills both sound pickers and the custom sounds list.
fn fill_sounds(ctx: &Rc<Sounds>) {
    ctx.filling.set(true);
    let s = ctx.app.settings.borrow().clone();
    let choices = sound::choices(&s);
    let labels: Vec<&str> = choices.iter().map(|(_, l)| l.as_str()).collect();
    ctx.normal.set_model(Some(&gtk::StringList::new(&labels)));
    let mut high_labels = vec![tr("Same as above")];
    high_labels.extend(labels.iter().copied());
    ctx.high.set_model(Some(&gtk::StringList::new(&high_labels)));
    let keys: Vec<String> = choices.iter().map(|(k, _)| k.clone()).collect();
    let pos = |key: &str| keys.iter().position(|k| k == key);
    ctx.normal.set_selected(pos(&s.notification_sound).unwrap_or(0) as u32);
    ctx.high.set_selected(if s.high_priority_sound.is_empty() {
        0
    } else {
        pos(&s.high_priority_sound).map(|i| i + 1).unwrap_or(0) as u32
    });
    *ctx.keys.borrow_mut() = keys;
    ctx.filling.set(false);

    for r in ctx.rows.borrow_mut().drain(..) {
        ctx.custom.remove(&r);
    }
    for c in &s.custom_sounds {
        let row = adw::ActionRow::builder().title(&c.name).build();
        row.add_prefix(&gtk::Image::from_icon_name("audio-x-generic-symbolic"));
        let play = gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text(tr("Play sound"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr("Remove sound"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        row.add_suffix(&play);
        row.add_suffix(&remove);
        let (a, key) = (ctx.app.clone(), c.key());
        play.connect_clicked(move |_| {
            let s = a.settings.borrow().clone();
            sound::play(&key, &s, &a.persistence.sounds_dir());
        });
        let (c2, sound) = (ctx.clone(), c.clone());
        remove.connect_clicked(move |_| {
            sound::delete(&sound, &c2.app.persistence.sounds_dir());
            let key = sound.key();
            c2.app.update_settings(|s| {
                s.custom_sounds.retain(|x| x.id != sound.id);
                if s.notification_sound == key {
                    s.notification_sound = "Default".into();
                }
                if s.high_priority_sound == key {
                    s.high_priority_sound.clear();
                }
            });
            fill_sounds(&c2);
        });
        ctx.custom.add(&row);
        ctx.rows.borrow_mut().push(row);
    }
    ctx.custom.set_visible(!s.custom_sounds.is_empty());
}

fn import_sound(ctx: &Rc<Sounds>) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(tr("Audio files")));
    filter.add_mime_type("audio/*");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let chooser = gtk::FileDialog::builder().title(tr("Add Sound…")).filters(&filters).modal(true).build();
    let ctx = ctx.clone();
    let parent = ctx.dialog.root().and_downcast::<gtk::Window>();
    glib::spawn_future_local(async move {
        let Ok(file) = chooser.open_future(parent.as_ref()).await else { return };
        match sound::import(file, ctx.app.persistence.sounds_dir()).await {
            Ok(added) => {
                ctx.app.update_settings(|s| s.custom_sounds.push(added));
                fill_sounds(&ctx);
            }
            Err(e) => ctx.dialog.add_toast(adw::Toast::new(&e)),
        }
    });
}

struct Accounts {
    app: Rc<App>,
    list: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    dialog: adw::PreferencesDialog,
}

/// (Re)fills the saved accounts list.
fn fill_accounts(ctx: &Rc<Accounts>) {
    for r in ctx.rows.borrow_mut().drain(..) {
        ctx.list.remove(&r);
    }
    let creds = ctx.app.settings.borrow().credentials.clone();
    for c in creds {
        let row = adw::ActionRow::builder().title(c.host_label()).subtitle(c.auth_summary()).build();
        let edit = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(tr("Edit…"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(tr("Remove account"))
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        row.add_suffix(&edit);
        row.add_suffix(&remove);
        let (ctx2, c2) = (ctx.clone(), c.clone());
        edit.connect_clicked(move |_| {
            let ctx3 = ctx2.clone();
            dialogs::account(&ctx2.dialog, Some(&c2), move |updated| {
                ctx3.app.update_settings(|s| {
                    if let Some(x) = s.credentials.iter_mut().find(|x| x.id == updated.id) {
                        *x = updated.clone();
                    }
                });
                fill_accounts(&ctx3);
            });
        });
        let (ctx2, id) = (ctx.clone(), c.id.clone());
        remove.connect_clicked(move |_| {
            ctx2.app.update_settings(|s| s.credentials.retain(|x| x.id != id));
            fill_accounts(&ctx2);
        });
        ctx.list.add(&row);
        ctx.rows.borrow_mut().push(row);
    }
    if ctx.rows.borrow().is_empty() {
        let row = adw::ActionRow::builder().title(tr("No accounts yet.")).css_classes(["dim-label"]).build();
        ctx.list.add(&row);
        ctx.rows.borrow_mut().push(row);
    }
}
