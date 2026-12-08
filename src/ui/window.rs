//! Main window: topics in the sidebar, the message feed on the right.

use crate::application::App;
use crate::i18n::{count, tr, trf};
use crate::manager::{Event, Status};
use crate::models::{search_words, Message, Subscription};
use crate::ui::{agent, avatar, dialogs, message_row};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Messages rendered per page of the feed.
const PAGE: usize = 200;

type WindowAction = Box<dyn Fn(&Rc<Window>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    All,
    Topic(String),
}

pub struct Window {
    app: Rc<App>,
    pub win: adw::ApplicationWindow,
    split: adw::NavigationSplitView,
    sidebar: gtk::ListBox,
    title: adw::WindowTitle,
    stack: gtk::Stack,
    feed: gtk::Box,
    scroller: gtk::ScrolledWindow,
    empty: adw::StatusPage,
    toasts: adw::ToastOverlay,
    more: gtk::Button,
    search_bar: gtk::SearchBar,
    search: gtk::SearchEntry,
    selection: RefCell<Selection>,
    rebuilding: Cell<bool>,
    limit: Cell<usize>,
    /// Cards currently in the feed (excluding the "more" button).
    shown: Cell<usize>,
}

fn status_class(s: Status) -> (&'static str, &'static str) {
    match s {
        Status::Connected => ("success", tr("Connected")),
        Status::Connecting => ("warning", tr("Connecting…")),
        Status::Error => ("error", tr("Reconnecting…")),
        Status::Disconnected => ("dim-label", tr("Disconnected")),
    }
}

impl Window {
    pub fn new(app: &Rc<App>) -> Rc<Self> {
        let win = adw::ApplicationWindow::builder()
            .application(&app.gapp)
            .title("Notidesk")
            .default_width(980)
            .default_height(700)
            .width_request(360)
            .height_request(400)
            .build();

        // Sidebar.
        let sidebar = gtk::ListBox::new();
        sidebar.add_css_class("navigation-sidebar");
        let sidebar_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&sidebar)
            .build();
        let sidebar_header = adw::HeaderBar::new();
        let add_button = gtk::Button::from_icon_name("list-add-symbolic");
        add_button.set_tooltip_text(Some(tr("Subscribe to Topic")));
        add_button.set_action_name(Some("win.subscribe"));
        sidebar_header.pack_start(&add_button);
        let main_menu = gio::Menu::new();
        let section = gio::Menu::new();
        section.append(Some(tr("Publish Message…")), Some("win.publish"));
        section.append(Some(tr("Connect an Agent…")), Some("win.connect-agent"));
        main_menu.append_section(None, &section);
        let section = gio::Menu::new();
        section.append(Some(tr("Preferences")), Some("app.preferences"));
        section.append(Some(tr("About Notidesk")), Some("app.about"));
        main_menu.append_section(None, &section);
        let section = gio::Menu::new();
        section.append(Some(tr("Quit")), Some("app.quit"));
        main_menu.append_section(None, &section);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .menu_model(&main_menu)
            .primary(true)
            .tooltip_text(tr("Main Menu"))
            .build();
        sidebar_header.pack_end(&menu_button);
        let sidebar_view = adw::ToolbarView::new();
        sidebar_view.add_top_bar(&sidebar_header);
        sidebar_view.set_content(Some(&sidebar_scroll));
        let sidebar_page = adw::NavigationPage::builder().title("Notidesk").child(&sidebar_view).build();

        // Content.
        let title = adw::WindowTitle::new(tr("All Notifications"), "");
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        let publish_button = gtk::Button::from_icon_name("mail-send-symbolic");
        publish_button.set_tooltip_text(Some(tr("Publish Message")));
        publish_button.set_action_name(Some("win.publish"));
        let topic_menu =
            gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(tr("Topic Menu")).build();
        let search_button = gtk::ToggleButton::builder()
            .icon_name("system-search-symbolic")
            .tooltip_text(tr("Search messages"))
            .build();
        header.pack_end(&topic_menu);
        header.pack_end(&publish_button);
        header.pack_start(&search_button);
        let search = gtk::SearchEntry::builder().placeholder_text(tr("Search messages")).hexpand(true).build();
        let search_clamp = adw::Clamp::builder().maximum_size(500).child(&search).build();
        let search_bar = gtk::SearchBar::builder().child(&search_clamp).build();
        search_bar.connect_entry(&search);
        search_bar.set_key_capture_widget(Some(&win));
        search_button.bind_property("active", &search_bar, "search-mode-enabled").bidirectional().sync_create().build();

        let feed = gtk::Box::new(gtk::Orientation::Vertical, 10);
        feed.set_margin_top(12);
        feed.set_margin_bottom(18);
        feed.set_margin_start(12);
        feed.set_margin_end(12);
        let clamp = adw::Clamp::builder().maximum_size(820).tightening_threshold(600).child(&feed).build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        let empty = adw::StatusPage::builder()
            .icon_name("preferences-system-notifications-symbolic")
            .title(tr("No Notifications"))
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&scroller, Some("feed"));
        stack.add_named(&empty, Some("empty"));
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&stack));
        let content_view = adw::ToolbarView::new();
        content_view.add_top_bar(&header);
        content_view.add_top_bar(&search_bar);
        content_view.set_content(Some(&toasts));
        let content_page =
            adw::NavigationPage::builder().title(tr("Notifications")).tag("content").child(&content_view).build();

        let split = adw::NavigationSplitView::new();
        split.set_sidebar(Some(&sidebar_page));
        split.set_content(Some(&content_page));
        split.set_min_sidebar_width(220.0);
        split.set_max_sidebar_width(300.0);
        win.set_content(Some(&split));

        let bp = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 600sp").expect("breakpoint"));
        bp.add_setter(&split, "collapsed", Some(&true.to_value()));
        win.add_breakpoint(bp);

        let more = gtk::Button::with_label(tr("Show More"));
        more.add_css_class("pill");
        more.set_halign(gtk::Align::Center);

        let this = Rc::new(Window {
            app: app.clone(),
            win,
            split,
            sidebar,
            title,
            stack,
            feed,
            scroller,
            empty,
            toasts,
            more,
            search_bar,
            search,
            selection: RefCell::new(Selection::All),
            rebuilding: Cell::new(false),
            limit: Cell::new(PAGE),
            shown: Cell::new(0),
        });
        this.install_actions(&topic_menu);
        this.connect_signals();
        this.rebuild_sidebar();
        this.rebuild_messages();
        this.update_header();
        this
    }

    fn connect_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.sidebar.connect_row_activated(move |_, row| {
            let Some(w) = weak.upgrade() else { return };
            if w.rebuilding.get() {
                return;
            }
            let name = row.widget_name();
            let sel = if name == "all" { Selection::All } else { Selection::Topic(name.to_string()) };
            w.select(sel);
            w.split.set_show_content(true);
        });

        let weak = Rc::downgrade(self);
        self.more.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                w.limit.set(w.limit.get() + PAGE);
                w.rebuild_messages();
            }
        });

        let weak = Rc::downgrade(self);
        self.search.connect_search_changed(move |_| {
            if let Some(w) = weak.upgrade() {
                w.limit.set(PAGE);
                w.rebuild_messages();
            }
        });

        let weak = Rc::downgrade(self);
        self.search_bar.connect_search_mode_enabled_notify(move |bar| {
            if let Some(w) = weak.upgrade() {
                if !bar.is_search_mode() && !w.search.text().is_empty() {
                    w.search.set_text("");
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.win.connect_close_request(move |win| {
            let Some(w) = weak.upgrade() else { return glib::Propagation::Proceed };
            if w.app.on_window_closed() {
                win.set_visible(false);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });

        let weak = Rc::downgrade(self);
        self.win.connect_is_active_notify(move |win| {
            if let Some(w) = weak.upgrade() {
                if win.is_active() {
                    w.mark_selection_read();
                }
            }
        });
    }

    pub fn selection(&self) -> Selection {
        self.selection.borrow().clone()
    }

    fn selected_subscription(&self) -> Option<Subscription> {
        match &*self.selection.borrow() {
            Selection::Topic(id) => self.app.manager.subscription(id),
            Selection::All => None,
        }
    }

    pub fn select(self: &Rc<Self>, sel: Selection) {
        let changed = *self.selection.borrow() != sel;
        *self.selection.borrow_mut() = sel;
        if changed {
            self.limit.set(PAGE);
            self.rebuild_messages();
        }
        self.mark_selection_read();
        self.update_header();
        self.rebuild_sidebar();
    }

    pub fn mark_selection_read(&self) {
        if let Some(sub) = self.selected_subscription() {
            let had_unread = self.app.unread(&sub.id) > 0;
            self.app.mark_read(&sub);
            if had_unread {
                self.rebuild_sidebar();
            }
        }
    }

    pub fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::new(text));
    }

    pub fn on_manager_event(self: &Rc<Self>, event: &Event) {
        match event {
            Event::MessageAdded { message, .. } => {
                if self.belongs_to_view(message) {
                    self.insert_card(message);
                }
                self.rebuild_sidebar();
            }
            Event::MessagesChanged => self.rebuild_messages(),
            Event::SubscriptionsChanged => {
                if let Selection::Topic(id) = self.selection() {
                    if self.app.manager.subscription(&id).is_none() {
                        *self.selection.borrow_mut() = Selection::All;
                        self.rebuild_messages();
                    }
                }
                self.rebuild_sidebar();
                self.update_header();
            }
            Event::StatusChanged(id) => {
                self.rebuild_sidebar();
                if self.selection() == Selection::Topic(id.clone()) {
                    self.update_header();
                }
            }
        }
    }

    fn belongs_to_view(&self, m: &Message) -> bool {
        let in_view = match self.selected_subscription() {
            Some(sub) => sub.matches(&m.server_url, &m.topic),
            None => true,
        };
        in_view && m.matches_search(&self.search_words(), &self.topic_label(m))
    }

    fn search_words(&self) -> Vec<String> {
        search_words(&self.search.text())
    }

    fn is_searching(&self) -> bool {
        !self.search.text().trim().is_empty()
    }

    fn topic_label(&self, m: &Message) -> String {
        self.app.manager.find_subscription(&m.server_url, &m.topic).map(|s| s.display_label()).unwrap_or_default()
    }

    // ----- Sidebar ------------------------------------------------------

    pub fn rebuild_sidebar(&self) {
        self.rebuilding.set(true);
        while let Some(child) = self.sidebar.first_child() {
            self.sidebar.remove(&child);
        }
        let selection = self.selection();
        let total = self.app.total_unread();
        let all_icon = gtk::Image::from_icon_name("preferences-system-notifications-symbolic");
        all_icon.set_size_request(28, 28);
        let all = sidebar_row("all", tr("All Notifications"), None, all_icon.upcast(), None, total, false);
        self.sidebar.append(&all);
        if selection == Selection::All {
            self.sidebar.select_row(Some(&all));
        }

        let subs = self.app.manager.subscriptions();
        if !subs.is_empty() {
            let header = gtk::Label::builder()
                .label(tr("Topics"))
                .xalign(0.0)
                .margin_top(12)
                .margin_start(12)
                .margin_bottom(4)
                .css_classes(["heading", "dim-label"])
                .build();
            let header_row = gtk::ListBoxRow::builder().child(&header).selectable(false).activatable(false).build();
            self.sidebar.append(&header_row);
        }
        for sub in subs {
            let (status, error) = self.app.manager.status(&sub.id);
            let row = sidebar_row(
                &sub.id,
                &sub.display_label(),
                Some(&sub.host_label()),
                avatar::for_subscription(&sub, 28),
                Some((status, error)),
                self.app.unread(&sub.id),
                sub.is_muted,
            );
            self.sidebar.append(&row);
            if selection == Selection::Topic(sub.id.clone()) {
                self.sidebar.select_row(Some(&row));
            }
        }
        self.rebuilding.set(false);
    }

    fn update_header(&self) {
        match self.selected_subscription() {
            Some(sub) => {
                let (status, error) = self.app.manager.status(&sub.id);
                let mut subtitle = format!("{} · {}", sub.host_label(), status_class(status).1);
                if sub.is_muted {
                    subtitle.push_str(" · ");
                    subtitle.push_str(tr("Muted"));
                }
                self.title.set_title(&sub.display_label());
                self.title.set_subtitle(&subtitle);
                self.title.set_tooltip_text(error.as_deref());
                self.empty.set_title(tr("No Notifications Yet"));
                self.empty.set_description(Some(&trf(
                    "Messages published to “{}” show up here.\nUse the topic menu to send a test notification.",
                    &[&sub.topic],
                )));
            }
            None => {
                let n = self.app.manager.subscriptions().len();
                self.title.set_title(tr("All Notifications"));
                self.title.set_subtitle(&if n == 0 { String::new() } else { count(n, "{} topic", "{} topics") });
                self.title.set_tooltip_text(None);
                if n == 0 {
                    self.empty.set_title(tr("Welcome to Notidesk"));
                    self.empty.set_description(Some(tr(
                        "Subscribe to an ntfy topic to get its messages as desktop notifications.",
                    )));
                } else {
                    self.empty.set_title(tr("No Notifications"));
                    self.empty.set_description(Some(tr("Messages from all your topics show up here.")));
                }
            }
        }
        self.empty.set_icon_name(Some("preferences-system-notifications-symbolic"));
        self.empty.set_child(None::<&gtk::Widget>);
        if self.app.manager.subscriptions().is_empty() {
            let b = gtk::Button::with_label(tr("Subscribe to Topic"));
            b.add_css_class("pill");
            b.add_css_class("suggested-action");
            b.set_halign(gtk::Align::Center);
            b.set_action_name(Some("win.subscribe"));
            self.empty.set_child(Some(&b));
        }
        self.update_action_state();
    }

    // ----- Feed ---------------------------------------------------------

    pub fn rebuild_messages(self: &Rc<Self>) {
        while let Some(child) = self.feed.first_child() {
            self.feed.remove(&child);
        }
        let sub = self.selected_subscription();
        let mut messages = self.app.manager.messages(sub.as_ref());
        let words = self.search_words();
        if !words.is_empty() {
            messages.retain(|m| m.matches_search(&words, &self.topic_label(m)));
        }
        let newest_first = self.app.settings.borrow().newest_first;
        let limit = self.limit.get();
        let page: Vec<&Message> = messages.iter().take(limit).collect();
        let show_topic = sub.is_none();

        if newest_first {
            for m in &page {
                self.feed.append(&message_row::build(&self.app, self, m, show_topic));
            }
            if messages.len() > limit {
                self.feed.append(&self.more);
            }
        } else {
            if messages.len() > limit {
                self.more.set_label(tr("Show Earlier"));
                self.feed.append(&self.more);
            }
            for m in page.iter().rev() {
                self.feed.append(&message_row::build(&self.app, self, m, show_topic));
            }
        }
        if newest_first {
            self.more.set_label(tr("Show More"));
        }
        self.shown.set(page.len());
        if page.is_empty() && self.is_searching() {
            self.empty.set_icon_name(Some("system-search-symbolic"));
            self.empty.set_title(tr("No Results"));
            self.empty.set_description(Some(&trf("No messages match “{}”.", &[self.search.text().trim()])));
            self.empty.set_child(None::<&gtk::Widget>);
        } else if page.is_empty() {
            self.update_header();
        }
        self.stack.set_visible_child_name(if page.is_empty() { "empty" } else { "feed" });
        self.scroll_to_newest();
    }

    fn insert_card(self: &Rc<Self>, m: &Message) {
        let card = message_row::build(&self.app, self, m, self.selected_subscription().is_none());
        if self.app.settings.borrow().newest_first {
            self.feed.prepend(&card);
        } else {
            self.feed.append(&card);
        }
        self.shown.set(self.shown.get() + 1);
        self.stack.set_visible_child_name("feed");
        self.scroll_to_newest();
    }

    /// Keeps the newest message in view: the top, or the bottom for oldest-first.
    fn scroll_to_newest(&self) {
        let newest_first = self.app.settings.borrow().newest_first;
        let adj = self.scroller.vadjustment();
        let at_edge =
            if newest_first { adj.value() < 40.0 } else { adj.upper() - adj.page_size() - adj.value() < 80.0 };
        if !at_edge && self.shown.get() > 1 {
            return;
        }
        glib::idle_add_local_once(move || {
            if newest_first {
                adj.set_value(0.0);
            } else {
                adj.set_value(adj.upper() - adj.page_size());
            }
        });
    }

    // ----- Actions ------------------------------------------------------

    fn install_actions(self: &Rc<Self>, topic_menu: &gtk::MenuButton) {
        let menu = gio::Menu::new();
        let section = gio::Menu::new();
        section.append(Some(tr("Send Test Notification")), Some("win.send-test"));
        section.append(Some(tr("Mute Notifications")), Some("win.mute"));
        section.append(Some(tr("Edit Topic…")), Some("win.edit-topic"));
        section.append(Some(tr("Connect an Agent…")), Some("win.connect-topic-agent"));
        menu.append_section(None, &section);
        let section = gio::Menu::new();
        section.append(Some(tr("Copy Topic Link")), Some("win.copy-topic-url"));
        section.append(Some(tr("Open in Browser")), Some("win.open-topic-web"));
        menu.append_section(None, &section);
        let section = gio::Menu::new();
        section.append(Some(tr("Clear Notifications")), Some("win.clear"));
        section.append(Some(tr("Unsubscribe…")), Some("win.unsubscribe"));
        menu.append_section(None, &section);
        topic_menu.set_menu_model(Some(&menu));

        let add = |name: &str, f: WindowAction| {
            let a = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            a.connect_activate(move |_, _| {
                if let Some(w) = weak.upgrade() {
                    f(&w);
                }
            });
            self.win.add_action(&a);
        };

        add("subscribe", Box::new(|w| dialogs::subscribe(&w.app, w, None)));
        add("connect-agent", Box::new(|w| agent::show(&w.app, w, None)));
        add(
            "connect-topic-agent",
            Box::new(|w| {
                if let Some(sub) = w.selected_subscription() {
                    agent::show(&w.app, w, Some(sub));
                }
            }),
        );
        add(
            "search",
            Box::new(|w| {
                w.search_bar.set_search_mode(true);
                w.search.grab_focus();
            }),
        );
        add(
            "publish",
            Box::new(|w| {
                let sub = w.selected_subscription();
                dialogs::publish(&w.app, w, sub.as_ref());
            }),
        );
        add(
            "edit-topic",
            Box::new(|w| {
                if let Some(sub) = w.selected_subscription() {
                    dialogs::subscribe(&w.app, w, Some(&sub));
                }
            }),
        );
        add(
            "send-test",
            Box::new(|w| {
                let Some(sub) = w.selected_subscription() else { return };
                let app = w.app.clone();
                let w = w.clone();
                glib::spawn_future_local(async move {
                    let o = crate::models::PublishOptions {
                        server_url: sub.server_url.clone(),
                        topic: sub.topic.clone(),
                        message: tr("This is a test notification sent from Notidesk.").into(),
                        title: Some(tr("Test").into()),
                        priority: 3,
                        tags: Some("white_check_mark".into()),
                        auth: sub.authorization_header(),
                        ..Default::default()
                    };
                    if let Err(e) = app.manager.publish(o, false).await {
                        w.toast(&trf("Couldn't send: {}", &[&e]));
                    }
                });
            }),
        );
        add(
            "copy-topic-url",
            Box::new(|w| {
                if let Some(sub) = w.selected_subscription() {
                    crate::actions::copy_text(&sub.web_url());
                    w.toast(tr("Link copied"));
                }
            }),
        );
        add(
            "open-topic-web",
            Box::new(|w| {
                if let Some(sub) = w.selected_subscription() {
                    crate::actions::open_url(&sub.web_url(), Some(w.win.upcast_ref()));
                }
            }),
        );
        add("clear", Box::new(|w| w.confirm_clear()));
        add(
            "unsubscribe",
            Box::new(|w| {
                if let Some(sub) = w.selected_subscription() {
                    w.confirm_unsubscribe(sub);
                }
            }),
        );

        let mute = gio::SimpleAction::new_stateful("mute", None, &false.to_variant());
        let weak = Rc::downgrade(self);
        mute.connect_activate(move |a, _| {
            let Some(w) = weak.upgrade() else { return };
            let Some(sub) = w.selected_subscription() else { return };
            let muted = !sub.is_muted;
            a.set_state(&muted.to_variant());
            w.app.manager.set_muted(&sub.id, muted);
        });
        self.win.add_action(&mute);
    }

    fn update_action_state(&self) {
        let sub = self.selected_subscription();
        for name in [
            "edit-topic",
            "send-test",
            "copy-topic-url",
            "open-topic-web",
            "unsubscribe",
            "mute",
            "connect-topic-agent",
        ] {
            if let Some(a) = self.win.lookup_action(name).and_then(|a| a.downcast::<gio::SimpleAction>().ok()) {
                a.set_enabled(sub.is_some());
                if name == "mute" {
                    a.set_state(&sub.as_ref().map(|s| s.is_muted).unwrap_or(false).to_variant());
                }
            }
        }
    }

    fn confirm_clear(self: &Rc<Self>) {
        let sub = self.selected_subscription();
        let (heading, body) = match &sub {
            Some(s) => (
                tr("Clear Notifications?").to_string(),
                trf("All notifications of “{}” are removed from this computer.", &[&s.display_label()]),
            ),
            None => (
                tr("Clear All Notifications?").to_string(),
                tr("Notifications of every topic are removed from this computer.").to_string(),
            ),
        };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
        dialog.add_responses(&[("cancel", tr("Cancel")), ("clear", tr("Clear"))]);
        dialog.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        let app = self.app.clone();
        dialog.connect_response(None, move |_, response| {
            if response != "clear" {
                return;
            }
            match &sub {
                Some(s) => app.manager.clear_messages(&s.server_url, &s.topic),
                None => app.manager.clear_history(),
            }
        });
        dialog.present(Some(&self.win));
    }

    fn confirm_unsubscribe(self: &Rc<Self>, sub: Subscription) {
        let dialog = adw::AlertDialog::new(
            Some(tr("Unsubscribe?")),
            Some(&trf(
                "You won't get notifications from “{}” anymore, and its history is removed.",
                &[&sub.display_label()],
            )),
        );
        dialog.add_responses(&[("cancel", tr("Cancel")), ("unsubscribe", tr("Unsubscribe"))]);
        dialog.set_response_appearance("unsubscribe", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        let app = self.app.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "unsubscribe" {
                app.mark_read(&sub);
                app.manager.clear_messages(&sub.server_url, &sub.topic);
                app.manager.remove_subscription(&sub.id);
            }
        });
        dialog.present(Some(&self.win));
    }
}

fn sidebar_row(
    name: &str,
    title: &str,
    subtitle: Option<&str>,
    leading: gtk::Widget,
    status: Option<(Status, Option<String>)>,
    unread: usize,
    muted: bool,
) -> gtk::ListBoxRow {
    let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    hbox.set_margin_top(4);
    hbox.set_margin_bottom(4);
    // The topic's avatar, with its connection status as a dot in the corner.
    let overlay = gtk::Overlay::builder().child(&leading).valign(gtk::Align::Center).build();
    if let Some((status, error)) = status {
        let (class, text) = status_class(status);
        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class(class);
        dot.add_css_class("status-dot");
        dot.set_halign(gtk::Align::End);
        dot.set_valign(gtk::Align::End);
        dot.set_tooltip_text(Some(&match error {
            Some(e) if status != Status::Connected => format!("{text}: {e}"),
            _ => text.to_string(),
        }));
        overlay.add_overlay(&dot);
    }
    hbox.append(&overlay);
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 0);
    labels.set_hexpand(true);
    labels.set_valign(gtk::Align::Center);
    let t = gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    labels.append(&t);
    if let Some(s) = subtitle {
        let l = gtk::Label::builder()
            .label(s)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["caption", "dim-label"])
            .build();
        labels.append(&l);
    }
    hbox.append(&labels);
    if muted {
        let m = gtk::Image::from_icon_name("notifications-disabled-symbolic");
        m.add_css_class("dim-label");
        m.set_tooltip_text(Some(tr("Muted")));
        hbox.append(&m);
    }
    if unread > 0 {
        let badge = gtk::Label::new(Some(&if unread > 99 { "99+".to_string() } else { unread.to_string() }));
        badge.add_css_class("unread-badge");
        badge.set_valign(gtk::Align::Center);
        hbox.append(&badge);
    }
    let row = gtk::ListBoxRow::builder().child(&hbox).build();
    row.set_widget_name(name);
    row
}
