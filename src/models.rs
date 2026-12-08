//! Data types shared by the services and the UI. The JSON field names match the
//! Windows and Mac apps so the three clients keep the same on-disk shape.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How a subscription or publish request authenticates against the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "i32", into = "i32")]
pub enum AuthMode {
    #[default]
    None,
    /// `Authorization: Bearer tk_…`
    Token,
    /// `Authorization: Basic base64(user:pass)`
    UsernamePassword,
}

impl From<i32> for AuthMode {
    fn from(v: i32) -> Self {
        match v {
            1 => AuthMode::Token,
            2 => AuthMode::UsernamePassword,
            _ => AuthMode::None,
        }
    }
}

impl From<AuthMode> for i32 {
    fn from(m: AuthMode) -> i32 {
        match m {
            AuthMode::None => 0,
            AuthMode::Token => 1,
            AuthMode::UsernamePassword => 2,
        }
    }
}

/// Builds an `Authorization` header value from raw auth fields, or None if unusable.
pub fn authorization_header(mode: AuthMode, token: &str, username: &str, password: &str) -> Option<String> {
    match mode {
        AuthMode::Token => {
            let t = token.trim();
            (!t.is_empty()).then(|| format!("Bearer {t}"))
        }
        AuthMode::UsernamePassword => {
            if username.trim().is_empty() {
                return None;
            }
            let raw = format!("{username}:{password}");
            Some(format!("Basic {}", glib::base64_encode(raw.as_bytes())))
        }
        AuthMode::None => None,
    }
}

/// Lower-cased server URL without trailing slashes, for comparisons.
pub fn normalize_server(url: &str) -> String {
    url.trim().trim_end_matches('/').to_lowercase()
}

/// True if two server URLs refer to the same server (ignoring trailing slash and case).
pub fn same_server(a: &str, b: &str) -> bool {
    normalize_server(a) == normalize_server(b)
}

/// True if `url` points into `server` (so the server's credentials may be sent).
pub fn url_on_server(url: &str, server: &str) -> bool {
    let base = server.trim().trim_end_matches('/');
    match url.get(..base.len()) {
        Some(prefix) => same_server(prefix, base) && url[base.len()..].starts_with('/'),
        None => false,
    }
}

/// The host part of a server URL, e.g. "ntfy.sh".
pub fn host_of(url: &str) -> String {
    glib::Uri::parse(url, glib::UriFlags::NONE)
        .ok()
        .and_then(|u| u.host().map(|h| h.to_string()))
        .unwrap_or_else(|| url.to_string())
}

/// `<server>|<topic>` key used to group notifications and in-flight publishes.
pub fn topic_key(server: &str, topic: &str) -> String {
    format!("{}|{}", normalize_server(server), topic)
}

/// A file attached to a message (uploaded to ntfy or linked by URL).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// MIME type, e.g. "image/png". Only set for files uploaded to the server.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
    /// Unix seconds after which the server deletes the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
}

/// An action button attached to a message. See https://docs.ntfy.sh/publish/#action-buttons
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Value placed on the clipboard by a "copy" action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Dismiss the notification after the action runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear: Option<bool>,
}

impl Action {
    pub fn kind(&self) -> String {
        self.action.as_deref().unwrap_or("").trim().to_lowercase()
    }

    pub fn copy_value(&self) -> String {
        self.value.clone().or_else(|| self.body.clone()).unwrap_or_default()
    }
}

fn default_priority() -> i32 {
    3
}

/// A message object as delivered by the ntfy JSON stream (`<server>/<topic>/json`).
/// See https://docs.ntfy.sh/subscribe/api/#json-message-format
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Message {
    pub id: String,
    /// Unix seconds.
    pub time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
    /// "message" | "keepalive" | "open" | "poll_request"
    pub event: String,
    pub topic: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 1=min, 2=low, 3=default, 4=high, 5=max.
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub click: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// "text/markdown" when the body should be rendered as Markdown.
    #[serde(rename = "content_type", skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Action>>,
    /// Server this message arrived from; set locally.
    #[serde(rename = "serverUrl")]
    pub server_url: String,
}

/// General kind of an attachment, for the file card icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Video,
    Audio,
    Pdf,
    Archive,
    Text,
    File,
}

impl AttachmentKind {
    pub fn icon_name(self) -> &'static str {
        match self {
            AttachmentKind::Image => "image-x-generic-symbolic",
            AttachmentKind::Video => "video-x-generic-symbolic",
            AttachmentKind::Audio => "audio-x-generic-symbolic",
            AttachmentKind::Pdf => "x-office-document-symbolic",
            AttachmentKind::Archive => "package-x-generic-symbolic",
            AttachmentKind::Text => "text-x-generic-symbolic",
            AttachmentKind::File => "text-x-generic-symbolic",
        }
    }
}

fn non_blank(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn looks_like_image(s: Option<&str>) -> bool {
    let Some(s) = s else { return false };
    let s = s.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".heic", ".tiff", ".svg"].iter().any(|e| s.ends_with(e))
}

impl Message {
    pub fn title_text(&self) -> Option<&str> {
        non_blank(&self.title)
    }

    pub fn body(&self) -> &str {
        self.message.as_deref().unwrap_or("")
    }

    pub fn is_markdown(&self) -> bool {
        self.content_type.as_deref().map(|c| c.to_lowercase().contains("markdown")).unwrap_or(false)
    }

    pub fn priority_label(&self) -> &'static str {
        priority_label(self.priority)
    }

    /// Emoji glyphs for tags that are shortcodes (shown before the title).
    pub fn emoji_tags(&self) -> Vec<&'static str> {
        self.tags.iter().flatten().filter_map(|t| crate::emoji::lookup(t)).collect()
    }

    /// Tags that aren't emoji shortcodes (shown as chips under the body).
    pub fn text_tags(&self) -> Vec<&str> {
        self.tags.iter().flatten().filter(|t| crate::emoji::lookup(t).is_none()).map(String::as_str).collect()
    }

    /// "🔥 🚨 " style prefix for titles, or "".
    pub fn emoji_prefix(&self) -> String {
        let glyphs: String = self.emoji_tags().concat();
        if glyphs.is_empty() {
            String::new()
        } else {
            format!("{glyphs} ")
        }
    }

    pub fn click_url(&self) -> Option<&str> {
        non_blank(&self.click)
    }

    pub fn icon_url(&self) -> Option<&str> {
        non_blank(&self.icon).filter(|u| u.contains("://"))
    }

    pub fn attachment_url(&self) -> Option<&str> {
        self.attachment.as_ref().and_then(|a| non_blank(&a.url))
    }

    pub fn has_attachment(&self) -> bool {
        self.attachment_url().is_some()
    }

    pub fn attachment_name(&self) -> String {
        self.attachment
            .as_ref()
            .and_then(|a| non_blank(&a.name).map(str::to_string))
            .unwrap_or_else(|| "attachment".to_string())
    }

    pub fn attachment_expired(&self) -> bool {
        match self.attachment.as_ref().and_then(|a| a.expires) {
            Some(e) if e > 0 => e < glib::real_time() / 1_000_000,
            _ => false,
        }
    }

    pub fn attachment_kind(&self) -> Option<AttachmentKind> {
        let a = self.attachment.as_ref()?;
        self.attachment_url()?;
        let mime = a.mime.clone().unwrap_or_default().to_lowercase();
        let name = a.name.clone().or_else(|| a.url.clone()).unwrap_or_default().to_lowercase();
        let ext = |list: &[&str]| list.iter().any(|e| name.ends_with(&format!(".{e}")));
        Some(
            if mime.starts_with("image/") || looks_like_image(a.name.as_deref()) || looks_like_image(a.url.as_deref()) {
                AttachmentKind::Image
            } else if mime.starts_with("video/") || ext(&["mp4", "mov", "m4v", "webm", "mkv"]) {
                AttachmentKind::Video
            } else if mime.starts_with("audio/") || ext(&["mp3", "m4a", "wav", "aac", "ogg", "flac", "opus"]) {
                AttachmentKind::Audio
            } else if mime == "application/pdf" || ext(&["pdf"]) {
                AttachmentKind::Pdf
            } else if mime.contains("zip")
                || mime.contains("compressed")
                || ext(&["zip", "gz", "tar", "7z", "rar", "xz"])
            {
                AttachmentKind::Archive
            } else if mime.starts_with("text/") || ext(&["txt", "log", "csv", "json", "md", "xml", "yaml", "yml"]) {
                AttachmentKind::Text
            } else {
                AttachmentKind::File
            },
        )
    }

    pub fn has_image_attachment(&self) -> bool {
        self.attachment_kind() == Some(AttachmentKind::Image)
    }

    pub fn actions(&self) -> &[Action] {
        self.actions.as_deref().unwrap_or(&[])
    }

    /// Body with Markdown syntax stripped when the message is Markdown.
    pub fn plain_body(&self) -> String {
        if self.is_markdown() {
            crate::markdown::to_plain(self.body())
        } else {
            self.body().to_string()
        }
    }
}

pub fn priority_label(p: i32) -> &'static str {
    match p {
        1 => "Min",
        2 => "Low",
        4 => "High",
        5 => "Max",
        _ => "Default",
    }
}

fn default_server() -> String {
    "https://ntfy.sh".into()
}

pub fn new_id() -> String {
    glib::uuid_string_random().to_string()
}

/// A topic subscription. Runtime connection status lives in the manager.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Subscription {
    pub id: String,
    pub server_url: String,
    pub topic: String,
    pub auth_mode: AuthMode,
    pub token: String,
    pub username: String,
    pub password: String,
    /// Muted topics still stream and record history, but don't notify.
    pub is_muted: bool,
    /// Optional display name that overrides the raw topic in the UI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Id of the newest message received; the stream resumes after it (`since=`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message_id: Option<String>,
    /// Symbolic icon name shown in the topic's avatar; None shows the first letter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Avatar colour as "#RRGGBB"; None picks one from the topic name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl Default for Subscription {
    fn default() -> Self {
        Subscription {
            id: new_id(),
            server_url: default_server(),
            topic: String::new(),
            auth_mode: AuthMode::None,
            token: String::new(),
            username: String::new(),
            password: String::new(),
            is_muted: false,
            label: None,
            last_message_id: None,
            icon: None,
            color: None,
        }
    }
}

/// Lower-cases and strips accents, for case- and accent-insensitive search
/// (Turkish ı and İ fold to i).
pub fn fold(s: &str) -> String {
    let lower = s.to_lowercase().replace('ı', "i");
    glib::normalize(&lower, glib::NormalizeMode::Default)
        .chars()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect()
}

/// Search words, already folded.
pub fn search_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(fold).collect()
}

impl Message {
    /// True when the title, body, tags, topic or topic label contain every word.
    pub fn matches_search(&self, words: &[String], topic_label: &str) -> bool {
        if words.is_empty() {
            return true;
        }
        let haystack = fold(
            &[
                self.title.as_deref().unwrap_or(""),
                self.message.as_deref().unwrap_or(""),
                &self.tags.as_ref().map(|t| t.join(" ")).unwrap_or_default(),
                &self.topic,
                topic_label,
            ]
            .join("\n"),
        );
        words.iter().all(|w| haystack.contains(w.as_str()))
    }
}

/// Avatar colours, the same palette as the Mac app.
pub const AVATAR_PALETTE: [&str; 10] =
    ["#E5634D", "#E59A3F", "#4F9D69", "#3F7FE5", "#8A5CD1", "#D14F9D", "#3FB6C2", "#C2A33F", "#6C7BD1", "#4FB07A"];

/// A stable colour derived from a topic name (same hash as the Mac app).
pub fn avatar_color(topic: &str) -> &'static str {
    if topic.is_empty() {
        return "#33A474";
    }
    let mut hash: i64 = 0;
    for c in topic.chars() {
        hash = (c as i64).wrapping_add(hash.wrapping_shl(5).wrapping_sub(hash));
    }
    let n = AVATAR_PALETTE.len() as i64;
    AVATAR_PALETTE[(((hash % n) + n) % n) as usize]
}

/// The first letter of a label, upper-cased, for letter avatars.
pub fn avatar_letter(label: &str) -> String {
    label.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "#".into())
}

impl Subscription {
    /// The avatar colour: the chosen one, or one derived from the topic name.
    pub fn avatar_color(&self) -> String {
        match non_blank(&self.color) {
            Some(c) => c.to_string(),
            None => avatar_color(&self.topic).to_string(),
        }
    }

    /// True when two configs stream the same thing (only name, look or mute differ).
    pub fn same_connection(&self, other: &Subscription) -> bool {
        same_server(&self.server_url, &other.server_url)
            && self.topic == other.topic
            && self.auth_mode == other.auth_mode
            && self.token == other.token
            && self.username == other.username
            && self.password == other.password
    }

    pub fn display_label(&self) -> String {
        non_blank(&self.label).map(str::to_string).unwrap_or_else(|| self.topic.clone())
    }

    pub fn host_label(&self) -> String {
        host_of(&self.server_url)
    }

    pub fn authorization_header(&self) -> Option<String> {
        authorization_header(self.auth_mode, &self.token, &self.username, &self.password)
    }

    pub fn matches(&self, server: &str, topic: &str) -> bool {
        self.topic == topic && same_server(&self.server_url, server)
    }

    /// The topic's web URL, e.g. https://ntfy.sh/alerts.
    pub fn web_url(&self) -> String {
        format!("{}/{}", self.server_url.trim_end_matches('/'), self.topic)
    }
}

/// A saved account for a server; fallback auth for subscriptions and publishes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Credential {
    pub id: String,
    pub server_url: String,
    pub auth_mode: AuthMode,
    pub token: String,
    pub username: String,
    pub password: String,
}

impl Default for Credential {
    fn default() -> Self {
        Credential {
            id: new_id(),
            server_url: default_server(),
            auth_mode: AuthMode::UsernamePassword,
            token: String::new(),
            username: String::new(),
            password: String::new(),
        }
    }
}

impl Credential {
    pub fn host_label(&self) -> String {
        host_of(&self.server_url)
    }

    pub fn auth_summary(&self) -> String {
        match self.auth_mode {
            AuthMode::Token => crate::i18n::tr("Access token").into(),
            AuthMode::UsernamePassword if self.username.is_empty() => crate::i18n::tr("Username and password").into(),
            AuthMode::UsernamePassword => self.username.clone(),
            AuthMode::None => crate::i18n::tr("No sign-in").into(),
        }
    }

    pub fn picker_label(&self) -> String {
        format!("{} — {}", self.host_label(), self.auth_summary())
    }

    pub fn authorization_header(&self) -> Option<String> {
        authorization_header(self.auth_mode, &self.token, &self.username, &self.password)
    }
}

/// App theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Default,
    Light,
    Dark,
}

/// Application settings persisted to `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub credentials: Vec<Credential>,
    pub default_server_url: String,
    pub notifications_enabled: bool,
    /// Keep running in the background when the window is closed.
    pub run_in_background: bool,
    pub max_history: usize,
    pub theme: Theme,
    /// Only notify for messages with priority >= this (1-5).
    pub min_notification_priority: i32,
    pub launch_at_login: bool,
    /// Newest message on top (false: oldest on top, like a chat).
    pub newest_first: bool,
    /// Notification sound key (see `sound::BUILT_IN`), or `custom:<file>`.
    pub notification_sound: String,
    /// Sound for high and urgent messages; empty uses `notification_sound`.
    pub high_priority_sound: String,
    /// Sounds the user imported.
    pub custom_sounds: Vec<CustomSound>,
    /// UI language: "" follows the system, or "en" / "tr".
    pub language: String,
}

/// A sound the user added (Preferences › Notifications › Add Sound…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomSound {
    pub id: String,
    /// Shown in the sound pickers, e.g. the original file name.
    pub name: String,
    /// File in the app's `sounds` folder.
    pub file_name: String,
}

impl CustomSound {
    pub fn key(&self) -> String {
        format!("custom:{}", self.file_name)
    }
}

impl Settings {
    /// The sound key for a message of the given priority.
    pub fn sound_key(&self, priority: i32) -> &str {
        if priority >= 4 && !self.high_priority_sound.is_empty() {
            &self.high_priority_sound
        } else {
            &self.notification_sound
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            credentials: Vec::new(),
            default_server_url: default_server(),
            notifications_enabled: true,
            run_in_background: true,
            max_history: 1000,
            theme: Theme::Default,
            min_notification_priority: 1,
            launch_at_login: false,
            newest_first: true,
            notification_sound: "Default".into(),
            high_priority_sound: String::new(),
            custom_sounds: Vec::new(),
            language: String::new(),
        }
    }
}

/// Everything a publish request can carry. Maps to the ntfy publish headers.
#[derive(Debug, Clone, Default)]
pub struct PublishOptions {
    pub server_url: String,
    pub topic: String,
    pub message: String,
    pub title: Option<String>,
    pub priority: i32,
    pub tags: Option<String>,
    pub markdown: bool,
    pub click: Option<String>,
    pub attach_url: Option<String>,
    pub filename: Option<String>,
    /// A local file uploaded with PUT (the file becomes the body).
    pub file: Option<(String, glib::Bytes)>,
    pub email: Option<String>,
    pub delay: Option<String>,
    pub icon: Option<String>,
    pub actions: Option<String>,
    /// Explicit auth header; otherwise resolved from subscriptions/accounts.
    pub auth: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_folds_case_and_accents() {
        let m: Message = serde_json::from_str(
            r#"{"id":"a","time":1,"event":"message","topic":"yedek","title":"Disk Doldu","message":"Şirket sunucusu İSTANBUL","tags":["backup"]}"#,
        )
        .unwrap();
        assert!(m.matches_search(&search_words("sirket istanbul"), ""));
        assert!(m.matches_search(&search_words("DISK backup"), ""));
        assert!(m.matches_search(&search_words("yedek"), ""));
        assert!(m.matches_search(&search_words("Sunucular"), "Sunucular"));
        assert!(!m.matches_search(&search_words("disk missing"), ""));
        assert_eq!(avatar_color("alerts"), avatar_color("alerts"));
    }

    #[test]
    fn parses_stream_message() {
        let line = r#"{"id":"abc","time":1700000000,"event":"message","topic":"t","message":"hi","priority":5,"tags":["warning","backup"],"attachment":{"name":"a.png","url":"https://x/a.png","type":"image/png","size":10},"actions":[{"action":"view","label":"Open","url":"https://x"}]}"#;
        let m: Message = serde_json::from_str(line).unwrap();
        assert_eq!(m.priority, 5);
        assert_eq!(m.emoji_tags(), vec!["⚠️"]);
        assert_eq!(m.text_tags(), vec!["backup"]);
        assert!(m.has_image_attachment());
        assert_eq!(m.actions().len(), 1);
    }

    #[test]
    fn default_priority_is_three() {
        let m: Message = serde_json::from_str(r#"{"id":"x","event":"message","topic":"t"}"#).unwrap();
        assert_eq!(m.priority, 3);
    }

    #[test]
    fn basic_auth_header() {
        assert_eq!(
            authorization_header(AuthMode::UsernamePassword, "", "phil", "mypass").as_deref(),
            Some("Basic cGhpbDpteXBhc3M=")
        );
        assert_eq!(authorization_header(AuthMode::Token, " tk_1 ", "", "").as_deref(), Some("Bearer tk_1"));
        assert!(authorization_header(AuthMode::Token, " ", "", "").is_none());
    }

    #[test]
    fn same_server_ignores_slash_and_case() {
        assert!(same_server("https://NTFY.sh/", "https://ntfy.sh"));
    }
}
