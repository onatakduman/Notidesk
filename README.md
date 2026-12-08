# Notidesk for Linux

A native desktop client for [ntfy](https://ntfy.sh) push notifications, built with
GTK 4 and libadwaita. Also available for
[Windows](https://github.com/onatakduman/ntfy-desktop-windows) and Mac.

Notidesk is not affiliated with the ntfy project.

![Notidesk showing messages from several topics](data/screenshots/feed.png)

## Features

- Subscribe to topics on ntfy.sh or your own server, with access tokens, username and
  password, or saved accounts
- Messages that arrived while the app was closed are fetched when it starts again
- Markdown, tag emoji, priorities, click links, attachments with image previews
- Action buttons (open a link, send an HTTP request, copy text), in the app and in
  desktop notifications
- Publish messages with every ntfy option: title, tags, priority, Markdown, click
  link, icon, file or URL attachment, delay, email and action buttons
- Search the feed (title, message, tags and topic; case- and accent-insensitive)
- Per-topic icon and colour, shown in the sidebar and on messages
- Notification settings: minimum priority, per-topic mute, notification sound and a
  separate sound for high-priority messages, your own short audio files as sounds;
  low-priority messages notify quietly
- An unread badge on the dock or taskbar icon while anything is unread
- Connect an Agent: copy-ready snippets so Claude Code, Codex or any script can
  notify you when it finishes
- Keeps running in the background and can start hidden when you log in
- Newest-first or oldest-first message order, light/dark appearance
- English and Turkish

## Install

The app is not on Flathub yet. Download the Flatpak bundle for your computer from the
[latest release](https://github.com/onatakduman/Notidesk/releases/latest) and install it:

```bash
flatpak install --user notidesk-x86_64.flatpak   # or notidesk-aarch64.flatpak on ARM
```

Bundles don't update by themselves; install the one from a newer release to update.

To build and install it for your user without Flatpak:

```bash
# Fedora
sudo dnf install gcc gtk4-devel libadwaita-devel libsoup3-devel gstreamer1-devel gstreamer1-plugins-base-devel
# Debian/Ubuntu (needs libadwaita 1.6 or newer)
sudo apt install build-essential libgtk-4-dev libadwaita-1-dev libsoup-3.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev

tools/install-local.sh          # installs to ~/.local
```

Requires a Rust toolchain ([rustup](https://rustup.rs)).

## Development

```bash
cargo run                                   # debug build
NOTIDESK_DATA_DIR=/tmp/nd cargo run         # with a throwaway data folder
cargo clippy --all-targets -- -D warnings
cargo test
```

See [AGENTS.md](AGENTS.md) for the project layout, testing without a monitor, and
packaging notes.

## License

MIT. See [LICENSE](LICENSE).

## Data

Subscriptions, message history and settings are stored as JSON in
`~/.local/share/notidesk` (inside Flatpak: `~/.var/app/io.github.onatakduman.Notidesk/data/notidesk`),
readable only by your user. Access tokens and passwords are stored there too.
