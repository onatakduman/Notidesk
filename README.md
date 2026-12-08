# Notidesk for Linux

A native desktop client for [ntfy](https://ntfy.sh) push notifications, built with
GTK 4 and libadwaita. Also available for
[Windows](https://github.com/onatakduman/notidesk-windows) and Mac.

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

Download the file for your system from the
[latest release](https://github.com/onatakduman/Notidesk/releases/latest)
(`x86_64` / `amd64` for most PCs, `aarch64` / `arm64` for ARM machines).

| System | Install |
|---|---|
| Ubuntu and most distributions (Snap Store) | `sudo snap install notidesk` |
| Debian 13+, Ubuntu 25.04+ | `sudo apt install ./notidesk_*_amd64.deb` |
| Fedora 44+ | `sudo dnf install ./notidesk-*.x86_64.rpm` |
| Any distribution (Flatpak) | `flatpak install --user notidesk-x86_64.flatpak` |

The snap updates itself. The `.deb`, `.rpm` and Flatpak files don't: install the one
from a newer release to update. Notidesk isn't on Flathub yet. Ubuntu 24.04's GTK
libraries are too old for the `.deb`; use the snap or the Flatpak there.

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
