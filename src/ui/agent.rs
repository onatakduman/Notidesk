//! "Connect an Agent": gives coding agents (Claude Code, Codex) or any script a
//! topic to publish to, with a ready-to-paste setup snippet. Same snippets as
//! the Mac app.

use crate::application::App;
use crate::i18n::tr;
use crate::models::{same_server, PublishOptions, Subscription};
use crate::ui::dialogs::{random_topic, valid_topic};
use crate::ui::window::{Selection, Window};
use adw::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Agent {
    ClaudeCode,
    Codex,
    Other,
}

fn new_agent_topic() -> String {
    format!("agent-{}", &random_topic()[..10])
}

fn host(url: &str) -> String {
    glib::Uri::parse(url, glib::UriFlags::NONE).ok().and_then(|u| u.host()).map(|h| h.to_string()).unwrap_or(url.into())
}

/// The servers offered: default, every topic's server, every account, ntfy.sh.
fn servers(app: &App) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    let mut add = |url: &str| {
        let u = url.trim().trim_end_matches('/').to_string();
        if !u.is_empty() && !list.iter().any(|s| same_server(s, &u)) {
            list.push(u);
        }
    };
    let s = app.settings.borrow().clone();
    add(&s.default_server_url);
    for sub in app.manager.subscriptions() {
        add(&sub.server_url);
    }
    for c in &s.credentials {
        add(&c.server_url);
    }
    add("https://ntfy.sh");
    list
}

fn curl(
    url: &str,
    auth: Option<&str>,
    title: Option<&str>,
    priority: Option<&str>,
    tags: &str,
    message: &str,
) -> String {
    let mut parts = vec!["curl -s".to_string()];
    if let Some(t) = title {
        parts.push(format!("-H \"Title: {t}\""));
    }
    if let Some(p) = priority {
        parts.push(format!("-H \"Priority: {p}\""));
    }
    parts.push(format!("-H \"Tags: {tags}\""));
    if let Some(a) = auth {
        parts.push(format!("-H \"Authorization: {a}\""));
    }
    parts.push(format!("-d \"{message}\""));
    parts.push(url.to_string());
    parts.join(" ")
}

/// The setup snippet for an agent publishing to `url`.
fn snippet(agent: Agent, url: &str, auth: Option<&str>) -> String {
    let folder = "$(basename \"$PWD\")";
    match agent {
        Agent::ClaudeCode => {
            let stop = curl(url, auth, Some("Claude Code"), None, "white_check_mark", &format!("Finished in {folder}"));
            let needs =
                curl(url, auth, Some("Claude Code"), Some("high"), "bell", &format!("Needs your input in {folder}"));
            let config = serde_json::json!({
                "hooks": {
                    "Stop": [{ "hooks": [{ "type": "command", "command": stop }] }],
                    "Notification": [{ "hooks": [{ "type": "command", "command": needs }] }],
                }
            });
            serde_json::to_string_pretty(&config).unwrap_or_default()
        }
        Agent::Codex => {
            // Codex appends a JSON argument; running curl through sh -c ignores it.
            let cmd = curl(url, auth, Some("Codex"), None, "robot", &format!("Codex finished a turn in {folder}"));
            format!("notify = [\"sh\", \"-c\", '{cmd}', \"codex-notify\"]")
        }
        Agent::Other => curl(url, auth, None, None, "white_check_mark", "Done"),
    }
}

fn instructions(agent: Agent) -> &'static str {
    match agent {
        Agent::ClaudeCode => tr("Add this to ~/.claude/settings.json. If the file already has a \"hooks\" section, add the Stop and Notification entries to it. You get a notification when Claude finishes or needs your input."),
        Agent::Codex => tr("Add this line to ~/.codex/config.toml, above any [section]. You get a notification each time Codex finishes a turn."),
        Agent::Other => tr("Run this at the end of a script or long command, for example: make build; curl …"),
    }
}

/// Opens the dialog. `fixed` is a topic picked from the topic menu; None lets
/// the user choose the server and topic.
pub fn show(app: &Rc<App>, window: &Rc<Window>, fixed: Option<Subscription>) {
    let dialog = adw::Dialog::builder().title(tr("Connect an Agent")).content_width(600).content_height(700).build();
    let header = adw::HeaderBar::builder().show_end_title_buttons(false).show_start_title_buttons(false).build();
    let cancel = gtk::Button::with_label(tr("Cancel"));
    let done = gtk::Button::with_label(tr("Done"));
    done.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&done);
    let page = adw::PreferencesPage::new();

    let intro = adw::PreferencesGroup::builder()
        .description(tr("Coding agents and scripts can notify you here when they finish or need you."))
        .build();
    page.add(&intro);

    // Topic.
    let topic_group = adw::PreferencesGroup::builder().title(tr("Topic")).build();
    let server_list = servers(app);
    let server_names: Vec<String> = server_list.iter().map(|s| host(s)).collect();
    let server_refs: Vec<&str> = server_names.iter().map(String::as_str).collect();
    let server_row = adw::ComboRow::builder().title(tr("Server")).model(&gtk::StringList::new(&server_refs)).build();
    let topic_row = adw::EntryRow::builder().title(tr("Topic")).text(new_agent_topic()).build();
    let generate =
        gtk::Button::builder().label(tr("Generate")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    topic_row.add_suffix(&generate);
    let fixed_row = adw::ActionRow::builder().title(tr("Topic")).build();
    if let Some(f) = &fixed {
        fixed_row.set_subtitle(&format!("{} · {}", f.display_label(), f.host_label()));
        topic_group.add(&fixed_row);
    } else {
        topic_group.add(&server_row);
        topic_group.add(&topic_row);
    }
    page.add(&topic_group);

    // Agent and snippet.
    let agent_group = adw::PreferencesGroup::builder().title(tr("Agent")).build();
    let switcher = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    switcher.add_css_class("linked");
    switcher.set_halign(gtk::Align::Start);
    switcher.set_margin_bottom(10);
    let claude = gtk::ToggleButton::with_label("Claude Code");
    let codex = gtk::ToggleButton::with_label("Codex");
    let other = gtk::ToggleButton::with_label(tr("Other"));
    codex.set_group(Some(&claude));
    other.set_group(Some(&claude));
    claude.set_active(true);
    for b in [&claude, &codex, &other] {
        switcher.append(b);
    }
    let how = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dim-label"]).margin_bottom(8).build();
    let buffer = gtk::TextBuffer::new(None);
    let text = gtk::TextView::builder()
        .buffer(&buffer)
        .editable(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(10)
        .right_margin(10)
        // `monospace(true)` only adds this class; listing it here keeps it.
        .css_classes(["code-block", "monospace"])
        .build();
    let text_scroll = gtk::ScrolledWindow::builder()
        .child(&text)
        .min_content_height(120)
        .max_content_height(300)
        .propagate_natural_height(true)
        .build();
    let copy = gtk::Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text(tr("Copy"))
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(6)
        .margin_end(6)
        .css_classes(["osd", "circular"])
        .build();
    let overlay = gtk::Overlay::builder().child(&text_scroll).build();
    overlay.add_overlay(&copy);
    let auth_note = gtk::Label::builder()
        .label(tr("The setup includes your sign-in for this server. Keep it private."))
        .wrap(true)
        .xalign(0.0)
        .css_classes(["caption", "warning"])
        .margin_top(8)
        .build();
    let agent_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    agent_box.append(&switcher);
    agent_box.append(&how);
    agent_box.append(&overlay);
    agent_box.append(&auth_note);
    agent_group.add(&agent_box);
    page.add(&agent_group);

    let bottom = adw::PreferencesGroup::new();
    let status = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
    let send_test = gtk::Button::builder().label(tr("Send Test")).halign(gtk::Align::Start).build();
    let bottom_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    bottom_box.append(&send_test);
    bottom_box.append(&status);
    bottom.add(&bottom_box);
    page.add(&bottom);

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));

    struct Ctx {
        app: Rc<App>,
        window: Rc<Window>,
        fixed: Option<Subscription>,
        servers: Vec<String>,
        server_row: adw::ComboRow,
        topic_row: adw::EntryRow,
        agent: Cell<Agent>,
        buffer: gtk::TextBuffer,
        how: gtk::Label,
        auth_note: gtk::Label,
        copy: gtk::Button,
        status: gtk::Label,
        done: gtk::Button,
        send_test: gtk::Button,
        snippet: RefCell<String>,
    }
    impl Ctx {
        fn server(&self) -> String {
            match &self.fixed {
                Some(f) => f.server_url.clone(),
                None => self.servers.get(self.server_row.selected() as usize).cloned().unwrap_or_default(),
            }
        }
        fn topic(&self) -> String {
            match &self.fixed {
                Some(f) => f.topic.clone(),
                None => self.topic_row.text().trim().to_string(),
            }
        }
        fn refresh(&self) {
            let server = self.server();
            let url = format!("{}/{}", server.trim_end_matches('/'), self.topic());
            let auth = self.app.manager.auth_for_server(&server);
            let text = snippet(self.agent.get(), &url, auth.as_deref());
            self.buffer.set_text(&text);
            *self.snippet.borrow_mut() = text;
            self.how.set_label(instructions(self.agent.get()));
            self.auth_note.set_visible(auth.is_some());
            self.copy.set_icon_name("edit-copy-symbolic");
            let valid = valid_topic(&self.topic());
            self.done.set_sensitive(valid);
            self.send_test.set_sensitive(valid);
        }
        fn set_status(&self, text: &str, error: bool) {
            self.status.set_label(text);
            self.status.set_visible(true);
            if error {
                self.status.add_css_class("error");
            } else {
                self.status.remove_css_class("error");
            }
        }
        /// The topic's subscription, created (and selected) if needed.
        fn ensure_subscribed(&self) -> Option<Subscription> {
            if let Some(f) = &self.fixed {
                return Some(f.clone());
            }
            let topic = self.topic();
            if !valid_topic(&topic) {
                self.set_status(tr("Topic names can use letters, numbers, - and _ (up to 64 characters)."), true);
                return None;
            }
            let server = self.server();
            if let Some(existing) = self.app.manager.find_subscription(&server, &topic) {
                return Some(existing);
            }
            let sub = Subscription {
                server_url: server,
                topic,
                label: Some(tr("Agents").to_string()),
                icon: Some("utilities-terminal-symbolic".into()),
                ..Default::default()
            };
            self.app.manager.add_subscription(sub.clone());
            self.window.select(Selection::Topic(sub.id.clone()));
            Some(sub)
        }
    }

    let ctx = Rc::new(Ctx {
        app: app.clone(),
        window: window.clone(),
        fixed,
        servers: server_list,
        server_row: server_row.clone(),
        topic_row: topic_row.clone(),
        agent: Cell::new(Agent::ClaudeCode),
        buffer,
        how,
        auth_note,
        copy: copy.clone(),
        status,
        done: done.clone(),
        send_test: send_test.clone(),
        snippet: RefCell::new(String::new()),
    });
    ctx.refresh();

    for (button, agent) in [(&claude, Agent::ClaudeCode), (&codex, Agent::Codex), (&other, Agent::Other)] {
        let c = ctx.clone();
        button.connect_toggled(move |b| {
            if b.is_active() {
                c.agent.set(agent);
                c.refresh();
            }
        });
    }
    let c = ctx.clone();
    server_row.connect_selected_notify(move |_| c.refresh());
    let c = ctx.clone();
    topic_row.connect_changed(move |_| c.refresh());
    let t = topic_row.clone();
    generate.connect_clicked(move |_| t.set_text(&new_agent_topic()));
    let c = ctx.clone();
    copy.connect_clicked(move |b| {
        crate::actions::copy_text(&c.snippet.borrow());
        b.set_icon_name("object-select-symbolic");
        b.set_tooltip_text(Some(tr("Copied")));
    });
    let d = dialog.clone();
    cancel.connect_clicked(move |_| {
        d.close();
    });
    let c = ctx.clone();
    let d = dialog.clone();
    done.connect_clicked(move |_| {
        if c.ensure_subscribed().is_some() {
            d.close();
        }
    });
    let c = ctx.clone();
    send_test.connect_clicked(move |_| {
        let Some(sub) = c.ensure_subscribed() else { return };
        c.set_status(tr("Test sent. It should arrive in a moment."), false);
        let c = c.clone();
        glib::spawn_future_local(async move {
            let o = PublishOptions {
                server_url: sub.server_url.clone(),
                topic: sub.topic.clone(),
                message: tr("This is how your agent's notifications will look.").to_string(),
                title: Some(tr("Agent test").to_string()),
                priority: 3,
                tags: Some("robot".into()),
                auth: c.app.manager.auth_for_server(&sub.server_url),
                ..Default::default()
            };
            if let Err(e) = c.app.manager.publish(o, false).await {
                c.set_status(&crate::i18n::trf("Couldn't send: {}", &[&e]), true);
            }
        });
    });

    dialog.present(Some(&window.win));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_snippet_is_valid_json() {
        let s = snippet(Agent::ClaudeCode, "https://ntfy.sh/agent-x", Some("Bearer tk"));
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        let cmd = v["hooks"]["Notification"][0]["hooks"][0]["command"].as_str().unwrap();
        assert!(cmd.contains("Priority: high") && cmd.contains("Authorization: Bearer tk"));
        assert!(cmd.ends_with("https://ntfy.sh/agent-x"));
    }

    #[test]
    fn codex_snippet() {
        let s = snippet(Agent::Codex, "https://ntfy.sh/a", None);
        assert!(s.starts_with("notify = [\"sh\", \"-c\", 'curl -s"));
        assert!(s.ends_with("\"codex-notify\"]"));
    }
}
