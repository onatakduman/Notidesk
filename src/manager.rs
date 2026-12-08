//! Subscriptions, ntfy streaming and publishing.
//!
//! Each subscription runs a task on the GLib main loop that streams
//! `<server>/<topic>/json?since=<lastMessageId>`. A connection that sends
//! nothing for 100 seconds is treated as dead (ntfy sends a keepalive every
//! ~45s) and reconnected. Failures back off up to 60s; a connection that got
//! as far as `open` restarts the backoff. Everything runs on the main thread,
//! so state lives in a `RefCell` and is never borrowed across an `.await`.

use crate::i18n::{tr, trf};
use crate::models::{same_server, topic_key, Credential, Message, PublishOptions, Subscription};
use crate::persistence::Persistence;
use futures_util::FutureExt;
use glib::translate::IntoGlib;
use soup::prelude::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// No data (not even a keepalive) for this long means the connection is dead.
const IDLE_TIMEOUT: Duration = Duration::from_secs(100);
/// How long incoming messages wait for an in-flight publish to name its id.
const OWN_MESSAGE_HOLD: Duration = Duration::from_secs(10);
const MAX_REMEMBERED_OWN_IDS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

/// Change notifications for the UI and the notification pipeline.
#[derive(Debug, Clone)]
pub enum Event {
    /// A message was added to history. `notify` is false for messages this app
    /// published itself.
    MessageAdded {
        message: Box<Message>,
        notify: bool,
    },
    /// Messages were deleted or cleared.
    MessagesChanged,
    SubscriptionsChanged,
    StatusChanged(String),
}

struct StreamTask {
    token: u64,
    handle: glib::JoinHandle<()>,
}

#[derive(Default)]
struct State {
    subscriptions: Vec<Subscription>,
    /// Newest first.
    messages: Vec<Message>,
    statuses: HashMap<String, (Status, Option<String>)>,
    streams: HashMap<String, StreamTask>,
    next_token: u64,
    seen: HashSet<String>,
    max_history: usize,
    own_ids: HashSet<String>,
    pending_publishes: HashMap<String, usize>,
    held: Vec<Message>,
    save_messages_source: Option<glib::SourceId>,
    save_subscriptions_source: Option<glib::SourceId>,
}

type Listener = Rc<dyn Fn(&Event)>;

pub struct Manager {
    state: RefCell<State>,
    persistence: Persistence,
    listeners: RefCell<Vec<Listener>>,
    credentials: RefCell<Rc<dyn Fn() -> Vec<Credential>>>,
    stream_session: soup::Session,
    http_session: soup::Session,
}

fn user_agent() -> String {
    format!("Notidesk/{} (Linux)", env!("CARGO_PKG_VERSION"))
}

impl Manager {
    pub fn new(persistence: Persistence) -> Rc<Self> {
        let stream_session = soup::Session::new();
        stream_session.set_user_agent(&user_agent());
        // Socket-level guard in addition to the per-line watchdog below.
        stream_session.set_timeout(IDLE_TIMEOUT.as_secs() as u32 + 10);
        let http_session = soup::Session::new();
        http_session.set_user_agent(&user_agent());
        http_session.set_timeout(30);
        Rc::new(Manager {
            state: RefCell::new(State { max_history: 1000, ..Default::default() }),
            persistence,
            listeners: RefCell::new(Vec::new()),
            credentials: RefCell::new(Rc::new(Vec::new)),
            stream_session,
            http_session,
        })
    }

    pub fn http_session(&self) -> &soup::Session {
        &self.http_session
    }

    pub fn set_credentials_provider(&self, f: impl Fn() -> Vec<Credential> + 'static) {
        *self.credentials.borrow_mut() = Rc::new(f);
    }

    pub fn connect(&self, f: impl Fn(&Event) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(f));
    }

    fn emit(&self, event: Event) {
        let listeners: Vec<_> = self.listeners.borrow().clone();
        for l in listeners {
            l(&event);
        }
    }

    /// Loads persisted state and starts streaming every subscription.
    pub fn initialize(self: &Rc<Self>, max_history: usize) {
        {
            let mut st = self.state.borrow_mut();
            st.max_history = max_history.max(50);
            st.subscriptions = self.persistence.load_subscriptions();
            st.messages = self.persistence.load_messages();
            st.seen = st.messages.iter().filter(|m| !m.id.is_empty()).map(|m| m.id.clone()).collect();
        }
        self.trim_history();
        self.start_all();
    }

    // ----- Queries -------------------------------------------------------

    pub fn subscriptions(&self) -> Vec<Subscription> {
        self.state.borrow().subscriptions.clone()
    }

    pub fn subscription(&self, id: &str) -> Option<Subscription> {
        self.state.borrow().subscriptions.iter().find(|s| s.id == id).cloned()
    }

    pub fn find_subscription(&self, server: &str, topic: &str) -> Option<Subscription> {
        self.state.borrow().subscriptions.iter().find(|s| s.matches(server, topic)).cloned()
    }

    /// Messages of one subscription (or all), newest first.
    pub fn messages(&self, sub: Option<&Subscription>) -> Vec<Message> {
        let st = self.state.borrow();
        match sub {
            Some(s) => st.messages.iter().filter(|m| s.matches(&m.server_url, &m.topic)).cloned().collect(),
            None => st.messages.clone(),
        }
    }

    pub fn status(&self, sub_id: &str) -> (Status, Option<String>) {
        self.state.borrow().statuses.get(sub_id).cloned().unwrap_or((Status::Disconnected, None))
    }

    // ----- Subscription lifecycle ---------------------------------------

    pub fn add_subscription(self: &Rc<Self>, sub: Subscription) {
        self.state.borrow_mut().subscriptions.push(sub.clone());
        self.save_subscriptions();
        self.start(&sub);
        self.emit(Event::SubscriptionsChanged);
    }

    pub fn remove_subscription(self: &Rc<Self>, id: &str) {
        self.stop(id);
        {
            let mut st = self.state.borrow_mut();
            st.subscriptions.retain(|s| s.id != id);
            st.statuses.remove(id);
        }
        self.save_subscriptions();
        self.emit(Event::SubscriptionsChanged);
    }

    /// Replaces a subscription's settings and restarts its stream. Keeps the
    /// resume point when server and topic didn't change.
    pub fn apply_edit(self: &Rc<Self>, mut sub: Subscription) {
        let same = self.subscription(&sub.id).is_some_and(|old| old.same_connection(&sub));
        if !same {
            self.stop(&sub.id);
        }
        {
            let mut st = self.state.borrow_mut();
            if let Some(old) = st.subscriptions.iter_mut().find(|s| s.id == sub.id) {
                // Same server and topic: keep the resume point the editor didn't see.
                sub.last_message_id = if same_server(&old.server_url, &sub.server_url) && old.topic == sub.topic {
                    old.last_message_id.clone()
                } else {
                    None
                };
                *old = sub.clone();
            }
        }
        self.save_subscriptions();
        // Only the name, look or mute changed: keep the stream running.
        if !same {
            self.start(&sub);
        }
        self.emit(Event::SubscriptionsChanged);
    }

    pub fn set_muted(&self, id: &str, muted: bool) {
        if let Some(s) = self.state.borrow_mut().subscriptions.iter_mut().find(|s| s.id == id) {
            s.is_muted = muted;
        }
        self.save_subscriptions();
        self.emit(Event::SubscriptionsChanged);
    }

    pub fn save_subscriptions(&self) {
        let subs = self.state.borrow().subscriptions.clone();
        self.persistence.save_subscriptions(&subs);
    }

    pub fn start_all(self: &Rc<Self>) {
        for sub in self.subscriptions() {
            self.start(&sub);
        }
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self.state.borrow().streams.keys().cloned().collect();
        for id in ids {
            self.stop(&id);
        }
    }

    /// Restarts every stream; each resumes after its last message.
    pub fn reconnect_all(self: &Rc<Self>, reason: &str) {
        log::info!("reconnecting all streams ({reason})");
        self.stop_all();
        self.start_all();
    }

    fn start(self: &Rc<Self>, sub: &Subscription) {
        if sub.topic.is_empty() || self.state.borrow().streams.contains_key(&sub.id) {
            return;
        }
        let token = {
            let mut st = self.state.borrow_mut();
            st.next_token += 1;
            st.next_token
        };
        let handle = glib::spawn_future_local(stream_loop(Rc::downgrade(self), sub.id.clone(), token));
        self.state.borrow_mut().streams.insert(sub.id.clone(), StreamTask { token, handle });
    }

    fn stop(&self, id: &str) {
        let task = self.state.borrow_mut().streams.remove(id);
        if let Some(task) = task {
            // Dropping the future cancels the pending HTTP request.
            task.handle.abort();
        }
        self.set_status(id, Status::Disconnected, None);
    }

    fn is_current(&self, id: &str, token: u64) -> bool {
        self.state.borrow().streams.get(id).map(|t| t.token == token).unwrap_or(false)
    }

    fn set_status(&self, id: &str, status: Status, error: Option<String>) {
        let changed = {
            let mut st = self.state.borrow_mut();
            let new = (status, error);
            let changed = st.statuses.get(id) != Some(&new);
            st.statuses.insert(id.to_string(), new);
            changed
        };
        if changed {
            self.emit(Event::StatusChanged(id.to_string()));
        }
    }

    fn report(&self, id: &str, token: u64, status: Status, error: Option<String>) {
        if self.is_current(id, token) {
            self.set_status(id, status, error);
        }
    }

    /// Where a stream resumes: the saved last message id, or the newest message
    /// in history for the topic.
    fn resume_point(&self, sub: &Subscription) -> Option<String> {
        if let Some(id) = sub.last_message_id.as_ref().filter(|s| !s.is_empty()) {
            return Some(id.clone());
        }
        self.state
            .borrow()
            .messages
            .iter()
            .find(|m| sub.matches(&m.server_url, &m.topic) && !m.id.is_empty())
            .map(|m| m.id.clone())
    }

    fn record_resume_point(self: &Rc<Self>, sub_id: &str, message_id: &str) {
        if message_id.is_empty() {
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            let Some(s) = st.subscriptions.iter_mut().find(|s| s.id == sub_id) else { return };
            if s.last_message_id.as_deref() == Some(message_id) {
                return;
            }
            s.last_message_id = Some(message_id.to_string());
            if let Some(src) = st.save_subscriptions_source.take() {
                src.remove();
            }
        }
        let weak = Rc::downgrade(self);
        let src = glib::timeout_add_local_once(Duration::from_secs(2), move || {
            if let Some(this) = weak.upgrade() {
                this.state.borrow_mut().save_subscriptions_source = None;
                this.save_subscriptions();
            }
        });
        self.state.borrow_mut().save_subscriptions_source = Some(src);
    }

    pub fn auth_for_server(&self, server: &str) -> Option<String> {
        let from_sub = self
            .state
            .borrow()
            .subscriptions
            .iter()
            .filter(|s| same_server(&s.server_url, server))
            .find_map(|s| s.authorization_header());
        from_sub.or_else(|| self.credential_header(server))
    }

    fn credential_header(&self, server: &str) -> Option<String> {
        let provider = self.credentials.borrow().clone();
        provider().into_iter().filter(|c| same_server(&c.server_url, server)).find_map(|c| c.authorization_header())
    }

    async fn stream_once(self: &Rc<Self>, sub: &Subscription, token: u64, opened: &mut bool) -> Result<(), String> {
        let base = sub.server_url.trim_end_matches('/');
        let topic = glib::Uri::escape_string(&sub.topic, None, false);
        let mut url = format!("{base}/{topic}/json");
        if let Some(since) = self.resume_point(sub) {
            url.push_str(&format!("?since={}", glib::Uri::escape_string(&since, None, false)));
        }
        let msg = soup::Message::new("GET", &url).map_err(|e| e.to_string())?;
        if let Some(auth) = sub.authorization_header().or_else(|| self.credential_header(&sub.server_url)) {
            if let Some(h) = msg.request_headers() {
                h.append("Authorization", &auth);
            }
        }

        let stream = glib::future_with_timeout(
            Duration::from_secs(30),
            self.stream_session.send_future(&msg, glib::Priority::DEFAULT),
        )
        .await
        .map_err(|_| tr("Connection timed out").to_string())?
        .map_err(|e| e.message().to_string())?;
        let code = msg.status().into_glib();
        if !(200..300).contains(&code) {
            let reason = msg.reason_phrase().map(|r| r.to_string()).unwrap_or_default();
            return Err(format!("HTTP {code} {reason}").trim().to_string());
        }

        let lines = gio::DataInputStream::new(&stream);
        loop {
            let line = glib::future_with_timeout(IDLE_TIMEOUT, lines.read_line_utf8_future(glib::Priority::DEFAULT))
                .await
                .map_err(|_| tr("No data for 100 seconds").to_string())?
                .map_err(|e| e.message().to_string())?;
            let Some(line) = line else {
                return Err(tr("Connection closed by the server").into());
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(mut m) = serde_json::from_str::<Message>(line) else { continue };
            match m.event.as_str() {
                "open" => {
                    *opened = true;
                    self.report(&sub.id, token, Status::Connected, None);
                }
                "message" => {
                    self.record_resume_point(&sub.id, &m.id);
                    m.server_url = sub.server_url.clone();
                    self.handle_message(m);
                }
                _ => {} // keepalive, poll_request, message_delete, …
            }
        }
    }

    fn handle_message(self: &Rc<Self>, m: Message) {
        let key = topic_key(&m.server_url, &m.topic);
        enum Route {
            Duplicate,
            Own,
            Hold,
            Normal,
        }
        let route = {
            let mut st = self.state.borrow_mut();
            if !m.id.is_empty() && !st.seen.insert(m.id.clone()) {
                Route::Duplicate
            } else if !m.id.is_empty() && st.own_ids.remove(&m.id) {
                Route::Own
            } else if st.pending_publishes.get(&key).copied().unwrap_or(0) > 0 {
                Route::Hold
            } else {
                Route::Normal
            }
        };
        match route {
            Route::Duplicate => {}
            Route::Own => self.record(m, false),
            Route::Normal => self.record(m, true),
            Route::Hold => {
                let id = m.id.clone();
                self.state.borrow_mut().held.push(m);
                let weak = Rc::downgrade(self);
                glib::timeout_add_local_once(OWN_MESSAGE_HOLD, move || {
                    if let Some(this) = weak.upgrade() {
                        this.release_held(|h| h.id == id);
                    }
                });
            }
        }
    }

    fn record(self: &Rc<Self>, m: Message, notify: bool) {
        self.state.borrow_mut().messages.insert(0, m.clone());
        self.trim_history();
        self.schedule_save_messages();
        self.emit(Event::MessageAdded { message: Box::new(m), notify });
    }

    fn release_held(self: &Rc<Self>, pred: impl Fn(&Message) -> bool) {
        let release: Vec<Message> = {
            let mut st = self.state.borrow_mut();
            let (out, keep): (Vec<_>, Vec<_>) = st.held.drain(..).partition(|m| pred(m));
            st.held = keep;
            out
        };
        for m in release {
            self.record(m, true);
        }
    }

    fn trim_history(&self) {
        let mut st = self.state.borrow_mut();
        let max = st.max_history;
        while st.messages.len() > max {
            if let Some(m) = st.messages.pop() {
                st.seen.remove(&m.id);
            }
        }
    }

    pub fn set_max_history(self: &Rc<Self>, max: usize) {
        self.state.borrow_mut().max_history = max.max(50);
        self.trim_history();
        self.schedule_save_messages();
        self.emit(Event::MessagesChanged);
    }

    pub fn delete_message(self: &Rc<Self>, id: &str) {
        // The id stays in `seen` so a reconnect can't bring the message back.
        self.state.borrow_mut().messages.retain(|m| m.id != id);
        self.schedule_save_messages();
        self.emit(Event::MessagesChanged);
    }

    pub fn clear_messages(self: &Rc<Self>, server: &str, topic: &str) {
        self.state.borrow_mut().messages.retain(|m| !(m.topic == topic && same_server(&m.server_url, server)));
        self.schedule_save_messages();
        self.emit(Event::MessagesChanged);
    }

    pub fn clear_history(self: &Rc<Self>) {
        self.state.borrow_mut().messages.clear();
        self.schedule_save_messages();
        self.emit(Event::MessagesChanged);
    }

    /// Saves history 1.5s after the last change.
    fn schedule_save_messages(self: &Rc<Self>) {
        if let Some(src) = self.state.borrow_mut().save_messages_source.take() {
            src.remove();
        }
        let weak = Rc::downgrade(self);
        let src = glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            if let Some(this) = weak.upgrade() {
                this.state.borrow_mut().save_messages_source = None;
                this.flush();
            }
        });
        self.state.borrow_mut().save_messages_source = Some(src);
    }

    /// Writes history and subscriptions now (on quit).
    pub fn flush(&self) {
        let messages = self.state.borrow().messages.clone();
        self.persistence.save_messages(&messages);
        self.save_subscriptions();
    }

    // ----- Publishing ----------------------------------------------------

    /// Publishes a message. With a file the request is a PUT with the file as
    /// body; otherwise a POST with the text. With `own`, the message is recorded
    /// without a notification when it comes back on the stream.
    pub async fn publish(self: &Rc<Self>, o: PublishOptions, own: bool) -> Result<String, String> {
        let base = o.server_url.trim().trim_end_matches('/');
        let topic = glib::Uri::escape_string(o.topic.trim(), None, false);
        let uploading = o.file.is_some();
        let msg = soup::Message::new(if uploading { "PUT" } else { "POST" }, &format!("{base}/{topic}"))
            .map_err(|_| tr("Invalid server URL.").to_string())?;
        let headers = msg.request_headers().ok_or("No request headers")?;
        let set = |name: &str, value: Option<&str>| {
            if let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) {
                headers.replace(name, &encode_header(v));
            }
        };

        if let Some((name, bytes)) = &o.file {
            let fname = o.filename.as_deref().filter(|f| !f.trim().is_empty()).unwrap_or(name);
            set("Filename", Some(fname));
            set("Message", Some(&o.message));
            msg.set_request_body_from_bytes(Some("application/octet-stream"), Some(bytes));
        } else {
            let ct = if o.markdown { "text/markdown" } else { "text/plain; charset=utf-8" };
            msg.set_request_body_from_bytes(Some(ct), Some(&glib::Bytes::from(o.message.as_bytes())));
            set("Filename", o.filename.as_deref());
            set("Attach", o.attach_url.as_deref());
        }
        set("Title", o.title.as_deref());
        if (1..=5).contains(&o.priority) && o.priority != 3 {
            set("Priority", Some(&o.priority.to_string()));
        }
        set("Tags", o.tags.as_deref());
        if o.markdown {
            set("Markdown", Some("yes"));
        }
        set("Click", o.click.as_deref());
        set("Email", o.email.as_deref());
        set("Delay", o.delay.as_deref());
        set("Icon", o.icon.as_deref());
        set("Actions", o.actions.as_deref());
        let auth = o.auth.clone().or_else(|| self.auth_for_server(&o.server_url));
        set("Authorization", auth.as_deref());

        let key = topic_key(&o.server_url, o.topic.trim());
        if own {
            *self.state.borrow_mut().pending_publishes.entry(key.clone()).or_insert(0) += 1;
        }
        let result = self.http_session.send_and_read_future(&msg, glib::Priority::DEFAULT).await;
        let outcome = match result {
            Err(e) => Err(e.message().to_string()),
            Ok(body) => {
                let code = msg.status().into_glib();
                if (200..300).contains(&code) {
                    let id = serde_json::from_slice::<Message>(&body).map(|m| m.id).unwrap_or_default();
                    Ok(id)
                } else {
                    let text = String::from_utf8_lossy(&body).trim().to_string();
                    let text: String = text.chars().take(200).collect();
                    Err(format!("HTTP {code}: {text}"))
                }
            }
        };
        if own {
            self.end_own_publish(&key, outcome.as_ref().ok().map(String::as_str));
        }
        outcome
    }

    /// Marks the published message as own (or remembers its id when the stream
    /// copy hasn't arrived yet), then releases other held messages once no
    /// publish to the topic is in flight.
    fn end_own_publish(self: &Rc<Self>, key: &str, id: Option<&str>) {
        let mut own_held = None;
        let remaining = {
            let mut st = self.state.borrow_mut();
            let n = st.pending_publishes.get(key).copied().unwrap_or(1).saturating_sub(1);
            if n == 0 {
                st.pending_publishes.remove(key);
            } else {
                st.pending_publishes.insert(key.to_string(), n);
            }
            if let Some(id) = id.filter(|i| !i.is_empty()) {
                if let Some(pos) = st.held.iter().position(|m| m.id == id) {
                    own_held = Some(st.held.remove(pos));
                } else if !st.seen.contains(id) {
                    if st.own_ids.len() >= MAX_REMEMBERED_OWN_IDS {
                        st.own_ids.clear();
                    }
                    st.own_ids.insert(id.to_string());
                }
            }
            n
        };
        if let Some(m) = own_held {
            self.record(m, false);
        }
        if remaining == 0 {
            let key = key.to_string();
            self.release_held(move |m| topic_key(&m.server_url, &m.topic) == key);
        }
    }
}

async fn stream_loop(weak: Weak<Manager>, sub_id: String, token: u64) {
    let mut attempt: u32 = 0;
    loop {
        let Some(this) = weak.upgrade() else { return };
        let Some(sub) = this.subscription(&sub_id) else { return };
        this.report(&sub_id, token, Status::Connecting, None);
        let mut opened = false;
        let result = this.stream_once(&sub, token, &mut opened).await;
        let error = match result {
            Ok(()) => tr("Disconnected").to_string(),
            Err(e) => e,
        };
        log::info!("stream {}@{} ended: {error}", sub.topic, sub.host_label());
        attempt = if opened { 1 } else { (attempt + 1).min(6) };
        let delay = (1u64 << attempt).min(60);
        this.report(&sub_id, token, Status::Error, Some(trf("{} — retrying in {} s", &[&error, &delay.to_string()])));
        drop(this);
        glib::timeout_future(Duration::from_secs(delay)).map(|_| ()).await;
    }
}

/// Header values must be ASCII; ntfy decodes RFC 2047 encoded words.
fn encode_header(value: &str) -> String {
    let value = value.replace(['\r', '\n'], " ");
    if value.is_ascii() {
        value
    } else {
        format!("=?UTF-8?B?{}?=", glib::base64_encode(value.as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::encode_header;

    #[test]
    fn encodes_non_ascii_headers() {
        assert_eq!(encode_header("hello"), "hello");
        assert_eq!(encode_header("Güle"), "=?UTF-8?B?R8O8bGU=?=");
    }
}
