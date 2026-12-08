//! The app coordinator: owns the services, routes incoming messages to the
//! unread counts and the notification pipeline, applies settings, and keeps
//! the process alive in the background when the window is closed.

use crate::config::{APP_ID, REPO_URL, VERSION};
use crate::i18n::{self, count, tr};
use crate::manager::{Event, Manager};
use crate::models::{Settings, Subscription, Theme};
use crate::notify::{self, Notifier};
use crate::persistence::Persistence;
use crate::ui::window::{Selection, Window};
use crate::{actions, sound, system};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

pub struct App {
    pub gapp: adw::Application,
    pub manager: Rc<Manager>,
    pub persistence: Persistence,
    pub settings: RefCell<Settings>,
    pub notifier: Notifier,
    unread: RefCell<HashMap<String, usize>>,
    window: RefCell<Option<Rc<Window>>>,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    textures: RefCell<HashMap<String, gtk::gdk::Texture>>,
    quitting: Cell<bool>,
}

impl App {
    pub fn new(gapp: &adw::Application) -> Rc<Self> {
        let persistence = Persistence::new();
        let settings = persistence.load_settings();
        i18n::set_language(&settings.language);
        let manager = Manager::new(persistence.clone());
        let app = Rc::new(App {
            gapp: gapp.clone(),
            manager: manager.clone(),
            persistence,
            settings: RefCell::new(settings),
            notifier: Notifier::default(),
            unread: RefCell::new(HashMap::new()),
            window: RefCell::new(None),
            hold: RefCell::new(None),
            textures: RefCell::new(HashMap::new()),
            quitting: Cell::new(false),
        });

        let weak = Rc::downgrade(&app);
        manager.set_credentials_provider(move || {
            weak.upgrade().map(|a| a.settings.borrow().credentials.clone()).unwrap_or_default()
        });
        let weak = Rc::downgrade(&app);
        manager.connect(move |event| {
            if let Some(app) = weak.upgrade() {
                app.on_manager_event(event);
            }
        });

        app.install_actions();
        app.apply_theme();
        let max_history = app.settings.borrow().max_history;
        manager.initialize(max_history);
        app.update_background();

        let weak = Rc::downgrade(&app);
        system::watch_connectivity(move |reason| {
            if let Some(app) = weak.upgrade() {
                app.manager.reconnect_all(reason);
            }
        });
        app
    }

    fn on_manager_event(self: &Rc<Self>, event: &Event) {
        match event {
            Event::MessageAdded { message, notify } => {
                let sub = self.manager.find_subscription(&message.server_url, &message.topic);
                if let Some(sub) = &sub {
                    if !self.is_on_screen(&sub.id) {
                        *self.unread.borrow_mut().entry(sub.id.clone()).or_insert(0) += 1;
                    }
                }
                let s = self.settings.borrow().clone();
                if *notify
                    && s.notifications_enabled
                    && message.priority >= s.min_notification_priority
                    && !sub.as_ref().map(|s| s.is_muted).unwrap_or(false)
                {
                    let label = sub.as_ref().map(Subscription::display_label).unwrap_or_else(|| message.topic.clone());
                    let auth = self.manager.auth_for_server(&message.server_url);
                    self.notifier.show(self.gapp.upcast_ref(), self.manager.http_session(), message, &label, auth);
                    // ntfy: min and low priority arrive quietly, without sound.
                    if message.priority >= 3 {
                        sound::play(s.sound_key(message.priority), &s, &self.persistence.sounds_dir());
                    }
                }
                self.update_unread_indicator();
            }
            Event::SubscriptionsChanged => {
                let ids: Vec<String> = self.manager.subscriptions().into_iter().map(|s| s.id).collect();
                self.unread.borrow_mut().retain(|k, _| ids.contains(k));
                self.update_unread_indicator();
            }
            _ => {}
        }
        if let Some(w) = self.window.borrow().clone() {
            w.on_manager_event(event);
        }
    }

    /// True when the topic is on screen right now (window visible and focused).
    fn is_on_screen(&self, sub_id: &str) -> bool {
        let Some(w) = self.window.borrow().clone() else { return false };
        w.win.is_visible() && w.win.is_active() && w.selection() == Selection::Topic(sub_id.to_string())
    }

    pub fn unread(&self, sub_id: &str) -> usize {
        self.unread.borrow().get(sub_id).copied().unwrap_or(0)
    }

    pub fn total_unread(&self) -> usize {
        self.unread.borrow().values().sum()
    }

    /// Clears a topic's unread count and its notifications.
    pub fn mark_read(&self, sub: &Subscription) {
        let had = self.unread.borrow_mut().remove(&sub.id).is_some();
        if had {
            self.update_unread_indicator();
        }
        self.notifier.withdraw_topic(self.gapp.upcast_ref(), &sub.server_url, &sub.topic);
    }

    pub fn window(self: &Rc<Self>) -> Rc<Window> {
        if let Some(w) = self.window.borrow().clone() {
            return w;
        }
        let w = Window::new(self);
        *self.window.borrow_mut() = Some(w.clone());
        w
    }

    /// Rebuilds the window, e.g. after the language changed.
    pub fn reload_ui(self: &Rc<Self>) {
        i18n::set_language(&self.settings.borrow().language);
        let old = self.window.borrow_mut().take();
        let selection = old.as_ref().map(|w| w.selection());
        let w = self.window();
        if let Some(sel) = selection {
            w.select(sel);
        }
        w.win.present();
        if let Some(old) = old {
            old.win.destroy();
        }
        self.update_background_status();
    }

    /// A local sample notification with the chosen sound.
    pub fn send_test_notification(self: &Rc<Self>) {
        self.notifier.send_test(self.gapp.upcast_ref(), self.manager.http_session());
        let s = self.settings.borrow().clone();
        sound::play(&s.notification_sound, &s, &self.persistence.sounds_dir());
    }

    /// Unread state outside the window: the dock/taskbar badge (Unity launcher
    /// API, shown by KDE Plasma, Dash to Dock and others) and the background
    /// status line.
    fn update_unread_indicator(&self) {
        system::set_launcher_count(self.total_unread());
        self.update_background_status();
    }

    pub fn present(self: &Rc<Self>) {
        let w = self.window();
        w.win.present();
        w.mark_selection_read();
    }

    /// Opens the window on a topic (notification click).
    pub fn open_topic(self: &Rc<Self>, server: &str, topic: &str) {
        let w = self.window();
        if let Some(sub) = self.manager.find_subscription(server, topic) {
            w.select(Selection::Topic(sub.id));
        }
        self.present();
    }

    /// Called when the window is closed. Returns true if the app keeps running.
    pub fn on_window_closed(self: &Rc<Self>) -> bool {
        if self.settings.borrow().run_in_background && !self.quitting.get() {
            self.persistence.save_settings(&self.settings.borrow());
            self.manager.flush();
            true
        } else {
            self.quit();
            false
        }
    }

    pub fn quit(self: &Rc<Self>) {
        self.quitting.set(true);
        self.manager.stop_all();
        self.manager.flush();
        self.persistence.save_settings(&self.settings.borrow());
        self.hold.borrow_mut().take();
        if let Some(w) = self.window.borrow().clone() {
            w.win.destroy();
        }
        self.gapp.quit();
    }

    /// Mutates settings, applies side effects and saves.
    pub fn update_settings(self: &Rc<Self>, f: impl FnOnce(&mut Settings)) {
        let previous = self.settings.borrow().clone();
        f(&mut self.settings.borrow_mut());
        let now = self.settings.borrow().clone();
        if now == previous {
            return;
        }
        if now.max_history != previous.max_history {
            self.manager.set_max_history(now.max_history);
        }
        if now.theme != previous.theme {
            self.apply_theme();
        }
        if now.run_in_background != previous.run_in_background || now.launch_at_login != previous.launch_at_login {
            self.update_background();
        }
        if now.newest_first != previous.newest_first {
            if let Some(w) = self.window.borrow().clone() {
                w.rebuild_messages();
            }
        }
        self.persistence.save_settings(&now);
    }

    fn apply_theme(&self) {
        let scheme = match self.settings.borrow().theme {
            Theme::Default => adw::ColorScheme::Default,
            Theme::Light => adw::ColorScheme::ForceLight,
            Theme::Dark => adw::ColorScheme::ForceDark,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    }

    /// Holds the app open (no window needed) while "Run in background" is on,
    /// and asks the desktop for background and autostart permission.
    fn update_background(&self) {
        let s = self.settings.borrow().clone();
        if s.run_in_background {
            if self.hold.borrow().is_none() {
                *self.hold.borrow_mut() = Some(self.gapp.hold());
            }
        } else {
            self.hold.borrow_mut().take();
        }
        if s.run_in_background || s.launch_at_login || !system::is_flatpak() {
            system::request_background(s.launch_at_login);
        }
        self.update_background_status();
    }

    fn update_background_status(&self) {
        let n = self.manager.subscriptions().len();
        let unread = self.total_unread();
        let status = if n == 0 {
            tr("No topics yet").to_string()
        } else if unread > 0 {
            count(unread, "{} unread message", "{} unread messages")
        } else {
            count(n, "Watching {} topic", "Watching {} topics")
        };
        system::set_background_status(&status);
    }

    /// Loads an image (cached). `auth` is sent to the message's server.
    pub fn load_texture(self: &Rc<Self>, url: &str, auth: Option<String>, f: impl FnOnce(gtk::gdk::Texture) + 'static) {
        if let Some(t) = self.textures.borrow().get(url).cloned() {
            f(t);
            return;
        }
        let app = self.clone();
        let url = url.to_string();
        glib::spawn_future_local(async move {
            let Some(bytes) = notify::download(app.manager.http_session(), &url, auth, 16 * 1024 * 1024).await else {
                return;
            };
            match gtk::gdk::Texture::from_bytes(&bytes) {
                Ok(t) => {
                    let mut cache = app.textures.borrow_mut();
                    if cache.len() > 300 {
                        cache.clear();
                    }
                    cache.insert(url, t.clone());
                    drop(cache);
                    f(t);
                }
                Err(e) => log::info!("can't decode image {url}: {e}"),
            }
        });
    }

    fn install_actions(self: &Rc<Self>) {
        let gapp = &self.gapp;

        let a = gio::SimpleAction::new("open-topic", Some(glib::VariantTy::STRING));
        let app = Rc::downgrade(self);
        a.connect_activate(move |_, p| {
            let (Some(app), Some(s)) = (app.upgrade(), p.and_then(|p| p.get::<String>())) else { return };
            let (server, topic) = s.split_once('\n').unwrap_or(("", &s));
            app.open_topic(server, topic);
        });
        gapp.add_action(&a);

        let a = gio::SimpleAction::new("open-url", Some(glib::VariantTy::STRING));
        a.connect_activate(move |_, p| {
            if let Some(url) = p.and_then(|p| p.get::<String>()) {
                actions::open_url(&url, None);
            }
        });
        gapp.add_action(&a);

        let a = gio::SimpleAction::new("notification-action", Some(glib::VariantTy::STRING));
        let app = Rc::downgrade(self);
        a.connect_activate(move |_, p| {
            let Some(app) = app.upgrade() else { return };
            let Some(json) = p.and_then(|p| p.get::<String>()) else { return };
            let Ok(target) = serde_json::from_str::<notify::ActionTarget>(&json) else { return };
            let gapp = app.gapp.clone();
            actions::run(&target.action, app.manager.http_session(), None, move |r| {
                if let Err(e) = r {
                    log::warn!("notification action failed: {e}");
                }
                drop(gapp);
            });
            if target.action.clear == Some(true) {
                app.gapp.withdraw_notification(&target.notification_id);
            }
        });
        gapp.add_action(&a);

        let a = gio::SimpleAction::new("preferences", None);
        let app = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            if let Some(app) = app.upgrade() {
                app.present();
                crate::ui::preferences::show(&app, None);
            }
        });
        gapp.add_action(&a);

        let a = gio::SimpleAction::new("about", None);
        let app = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            if let Some(app) = app.upgrade() {
                app.show_about();
            }
        });
        gapp.add_action(&a);

        let a = gio::SimpleAction::new("quit", None);
        let app = Rc::downgrade(self);
        a.connect_activate(move |_, _| {
            if let Some(app) = app.upgrade() {
                app.quit();
            }
        });
        gapp.add_action(&a);

        gapp.set_accels_for_action("app.quit", &["<Control>q"]);
        gapp.set_accels_for_action("app.preferences", &["<Control>comma"]);
        gapp.set_accels_for_action("window.close", &["<Control>w"]);
        gapp.set_accels_for_action("win.subscribe", &["<Control>n"]);
        gapp.set_accels_for_action("win.publish", &["<Control>p"]);
        gapp.set_accels_for_action("win.search", &["<Control>f"]);
    }

    fn show_about(self: &Rc<Self>) {
        let w = self.window();
        let about = adw::AboutDialog::builder()
            .application_name("Notidesk")
            .application_icon(APP_ID)
            .developer_name("Onat Akduman")
            .version(VERSION)
            .website(REPO_URL)
            .issue_url(format!("{REPO_URL}/issues"))
            .comments(tr("A desktop client for ntfy: subscribe to topics, get notifications and publish messages."))
            .translator_credits(if i18n::is_turkish() { "Onat Akduman" } else { "" })
            .build();
        about.add_link("ntfy", "https://ntfy.sh");
        about.present(Some(&w.win));
    }
}
