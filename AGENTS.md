# AGENTS.md

Guide for coding agents working on **Notidesk for Linux**, a GTK4 + libadwaita desktop
client for [ntfy](https://ntfy.sh), written in Rust. Sister apps: Notidesk for Windows
(repo `notidesk-windows`, Microsoft Store) and Notidesk for Mac (repo `notidesk-macos`,
App Store). Feature behaviour should stay in line with the Mac app.

This repository is public: never write secrets, tokens, private hostnames or personal
data into files, commits, issues or logs. Test topics on ntfy.sh are public too: only
publish harmless test content to them, never local files or logs.

## Stack

- Rust (MSRV in `Cargo.toml`), gtk4-rs 0.11 (GTK ≥ 4.14), libadwaita-rs 0.9
  (libadwaita ≥ 1.6), soup3 for HTTP, serde for JSON, pulldown-cmark for Markdown,
  gstreamer-rs 0.25 for notification sounds.
- Everything runs on the GLib main loop (`glib::spawn_future_local`); the only work
  off it is the GStreamer probe of an imported sound (`gio::spawn_blocking`). Shared state is `Rc<RefCell<…>>`: never hold a borrow across an `.await`.
- App ID `io.github.onatakduman.Notidesk` (desktop file, metainfo, icons).
  Don't change it: notifications, autostart and the Flatpak all key off it.
- Every feature is free. The Store/App Store "Supporter" purchase does not exist here.
- Target distribution: Flatpak (Flathub). A plain install works too
  (`tools/install-local.sh`).

## Layout

| Path | What lives there |
|---|---|
| `src/main.rs` | Entry point, CSS, `--background` flag, app lifecycle signals |
| `src/application.rs` | `App`: settings side effects, unread counts and the unread indicator, notification gating and sounds, rebuilding the UI after a language change, app actions and shortcuts, About dialog |
| `src/manager.rs` | ntfy streaming (`/json?since=`), 100 s idle watchdog, backoff (reset after `open`), resume point, own-message filter, history, publishing |
| `src/notify.rs` | Desktop notifications (`GNotification`: portal in Flatpak, FDO outside), priority mapping, action buttons, images |
| `src/system.rs` | Flatpak detection, Background portal / autostart file and status text, launcher unread badge, network monitor, logind resume signal |
| `src/persistence.rs` | JSON state in `$XDG_DATA_HOME/notidesk` (`subscriptions.json`, `messages.json`, `settings.json`), files mode 0600; `NOTIDESK_DATA_DIR` overrides the folder |
| `src/models.rs` | Message, Subscription, Settings, auth headers, URL helpers, avatar colours, search matching |
| `src/i18n.rs`, `src/i18n_tr.rs` | UI language (System / English / Türkçe) and the Turkish string table |
| `src/sound.rs` | Built-in sounds (synthesized WAVs), custom sound import and playback with GStreamer |
| `src/markdown.rs` | Markdown → Pango blocks, plain-text conversion for notifications, link detection |
| `src/actions.rs` | Message action buttons (view / http / copy); only http, https and mailto URLs are opened |
| `src/emoji.rs` | Tag → emoji table (generated from the Mac app's list) |
| `src/ui/` | Window (sidebar, search, feed), message card, topic avatars (`avatar.rs`), subscribe/edit/publish/account dialogs, Connect an Agent (`agent.rs`), preferences |
| `data/` | CSS, desktop file, metainfo, hicolor icons |
| `io.github.onatakduman.Notidesk.json` | Flatpak manifest (GNOME 51 runtime, rust-stable SDK extension) |
| `tools/headless-session.sh` | Xvfb + D-Bus + dunst + notification log, for testing without a monitor |
| `tools/install-local.sh` | Release build and per-user install without Flatpak |
| `.github/workflows/ci.yml` | fmt, clippy `-D warnings`, tests, release build and metadata validation in a Fedora container |
| `packaging/build-deb.sh`, `packaging/build-rpm.sh` | Build the `.deb` (Debian 13 container) and `.rpm` (Fedora 44 container); package metadata is in `Cargo.toml` |
| `snap/snapcraft.yaml` | Snap (core26, GNOME extension), built with `snapcraft pack` |
| `.github/workflows/release.yml` | Builds Flatpak, `.deb`, `.rpm` and snap for x86_64 and aarch64 and test-installs each. Tag `v*` (or run by hand with an existing tag) → GitHub Release + Snap Store; run by hand without a tag → build and test only |

## Fixing something

1. **Reproduce first.** Read the issue, find the code path, and reproduce it in a Linux
   session (VM, container with `tools/headless-session.sh`, or a desktop).
2. **Build.** Needs GTK 4, libadwaita, libsoup 3 and GStreamer development packages
   (Fedora: `gtk4-devel libadwaita-devel libsoup3-devel gstreamer1-devel
   gstreamer1-plugins-base-devel`; Debian/Ubuntu need a release with libadwaita ≥ 1.6:
   `libgtk-4-dev libadwaita-1-dev libsoup-3.0-dev libgstreamer1.0-dev
   libgstreamer-plugins-base1.0-dev`).
   ```bash
   cargo fmt
   cargo clippy --all-targets -- -D warnings
   cargo test
   cargo run
   ```
   Keep clippy at zero warnings; CI runs it with `-D warnings`.
3. **On macOS**, build and run inside a Fedora container (GTK on macOS is not the
   target):
   ```bash
   docker run -d --name notidesk-dev -v "$PWD":/src -w /src fedora:latest sleep infinity
   docker exec notidesk-dev dnf install -y gcc gtk4-devel libadwaita-devel libsoup3-devel \
     gstreamer1-devel gstreamer1-plugins-base-devel gstreamer1-plugins-good \
     xorg-x11-server-Xvfb dbus-x11 dunst ImageMagick xdotool procps-ng glib-networking
   # install rustup, then:
   docker exec notidesk-dev bash -c 'source tools/headless-session.sh; cargo run'
   ```
   `dbus-uuidgen > /etc/machine-id` once in a fresh container, or D-Bus refuses to start.
4. **Verify in the running app**, not just the build:
   - Use a fresh data folder: `NOTIDESK_DATA_DIR=/tmp/nd cargo run`.
   - Publish a test message from outside (`curl -d hi ntfy.sh/<random-test-topic>`)
     and confirm the card and the notification (`$NOTIFY_LOG` in the headless session).
   - Messages sent from the app itself (Publish dialog) must appear in the feed
     **without** a notification.
   - Quit, publish while it's closed, start again: the missed messages appear once
     (no duplicates, `since=` catch-up).
   - Closing the window keeps the app running when "Run in background" is on;
     launching it again brings the window back.
   - Editing only a topic's name, look or mute must not restart its stream (compare
     the process's socket inodes in `/proc/<pid>/fd` before and after).
   - The unread indicator: `dbus-monitor "interface=com.canonical.Unity.LauncherEntry"`
     shows `count` going up with new messages and to 0 once they're read.
   - Screenshots: `import -window root /tmp/shot.png`; input: `xdotool` (it can't type
     non-ASCII letters in the container; accent-insensitive search has a unit test).
5. **Commit** with an imperative subject and a body that explains why (see `git log`).
   Do **not** add `Co-Authored-By` or `Claude-Session` trailers. The git identity comes
   from the workspace config; don't override it.

### Pitfalls we already hit

- **GTK calls before startup panic** ("GTK has not been initialized"):
  anything that touches GTK (`set_default_icon_name`, CSS providers) belongs in
  `connect_startup`, not in `main`.
- **Icon names:** not every symbolic icon exists in the Adwaita theme. Check the name
  in a running app (a missing icon renders as a blank or "broken image" box).
- **Images that fail to load** must leave the file card visible; only swap to the
  picture after the texture loads. Message icons stay hidden until loaded.
- **`NetworkMonitor` fires `network-changed` at startup.** Only reconnect after a
  real down → up transition (`was_down` starts false).
- **Containers have no system bus**, so the logind resume signal is skipped there
  (logged at info). Test resume on a real desktop or VM.
- **Don't use `gtk::MediaFile` for sounds.** It always builds GTK's GL video sink, and
  libepoxy aborts the whole process when no GLES library is installed. `sound.rs` uses
  an audio-only GStreamer `playbin` and `Discoverer` instead.
- **A `css_classes([...])` builder call replaces classes set earlier**, including the
  `monospace` class that `.monospace(true)` adds. List every class there.
- **`hexpand` leaks up from children.** A centred child with `hexpand(true)` makes its
  parent expand unless the parent sets `hexpand(false)` explicitly (see `avatar.rs`).
- **Credentials go only to their own server:** attachments and icons are fetched with
  auth only when `url_on_server` matches the message's server.

## Matching the other platforms

Behaviour follows the Mac app (repo `notidesk-macos`). Notes on how each shared
feature maps to Linux:

- **Unread indicator.** Linux has no universal tray. While anything is unread the app
  sends the Unity `LauncherEntry` count (shown as a badge by GNOME's Dash to Dock,
  KDE's task manager and others) and, in the Background portal's status text, "N
  unread messages".
- **Sounds.** Desktop notification servers don't let an app choose a sound, so the
  app plays it itself for messages of priority 3 and up. Built-in sounds are
  synthesized (no audio files or licenses ship); imported sounds (≤ 30 s, ≤ 20 MB) are
  copied to `<data folder>/sounds`.
- **Topic avatars.** The palette and the name → colour hash match the Mac app, so a
  topic has the same colour on both. Icons are Adwaita symbolic names.
- **Connect an Agent.** The snippets match the Mac app's word for word; keep them in
  sync (tests in `ui/agent.rs`).

## Translations

UI strings are English in the code, wrapped in `tr("…")`, `trf("… {} …", &[..])` or
`count(n, "one", "many")` from `src/i18n.rs`. Turkish lives in `src/i18n_tr.rs` as
`(English, Turkish)` pairs; take wording from the Mac app's `Localizable.xcstrings`
where it exists. `cargo test` fails if a wrapped string has no Turkish entry or if the
`{}` placeholder counts differ. Changing the language rebuilds the window
(`App::reload_ui`), so no restart is needed.

## Flatpak

Build and run locally (needs `flatpak-builder` and Flathub's GNOME 51 SDK):

```bash
flatpak install --user flathub org.gnome.Sdk//51 org.gnome.Platform//51 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08
flatpak-builder --user --install --force-clean build-dir io.github.onatakduman.Notidesk.json
flatpak run io.github.onatakduman.Notidesk
```

The manifest builds offline from `cargo-sources.json`, which is generated from
`Cargo.lock` with Flathub's
[`flatpak-cargo-generator.py`](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo)
(`python3 flatpak-cargo-generator.py Cargo.lock -o cargo-sources.json`). Regenerate it
whenever `Cargo.lock` changes (it needs `python3-aiohttp` and `python3-tomlkit`).

On macOS, build in a **privileged** Fedora container (`docker run --privileged`):
Flatpak's sandbox can't create namespaces in an ordinary one. Mount the repo read-only
and keep flatpak-builder's state outside it (`--state-dir`, build dir and repo in
`/work`). A local `flatpak-builder-lint repo` reports
`appstream-external-screenshot-url` and `appstream-remote-icon-not-mirrored` even with
`--mirror-screenshots-url`: the screenshots and icons only exist on Flathub's media
server after Flathub builds the app.

Sandbox permissions and why:

| Permission | Why |
|---|---|
| `--share=network` | ntfy streams and publishing |
| `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc`, `--device=dri` | Display |
| `--socket=pulseaudio` | Notification sounds |
| `--system-talk-name=org.freedesktop.login1` | Reconnect right after the computer wakes from sleep |

Notifications, background running, autostart, file choosing and opening links all go
through portals and need no extra permission.

## Releasing

**Only publish when the user asks for it.** The code lives at
`github.com/onatakduman/Notidesk` (public, MIT). Flathub requires an `io.github.*` app ID
to match its repository, so the repo name and `io.github.onatakduman.Notidesk` must stay
in step.

### Flathub: agents must not do the submission

Flathub's [Generative AI policy](https://docs.flathub.org/docs/for-app-authors/requirements#generative-ai-policy)
forbids AI tools from writing Flathub manifests (even with disclosure), opening or
automating submission pull requests, or writing their descriptions, comments and
review replies. **Agents must not fork `flathub/flathub`, prepare the submission
manifest or open the PR.** Tell the user to do those steps by hand.

What the user does for the first submission:

1. Write the Flathub manifest themselves. The `io.github.onatakduman.Notidesk.json` in
   this repo is for local builds and was written with AI help, so it can't be
   submitted as is. `cargo-sources.json` comes from Flathub's generator and is fine.
2. Disclose AI-generated material in the PR: most of this app's code and
   documentation was written with an AI agent. Reviewers decide case by case;
   disclosure doesn't guarantee acceptance.
3. Make sure the project has some history first: Flathub generally doesn't accept
   apps that have existed only briefly, and expects a sustained commit history and
   tagged releases.
4. Fork `flathub/flathub`, branch from `new-pr`, and open the PR against `new-pr`.

Agents may still help with research and debugging, build the Flatpak locally, and
run the linter (see Flatpak above).

For a new version: bump `version` in `Cargo.toml`, add a `<release>` entry to the
metainfo (the workflow checks both match the tag), regenerate `cargo-sources.json` if
`Cargo.lock` changed, then tag `vX.Y.Z` and push the tag. `release.yml` builds every
package, test-installs them, creates the GitHub Release and uploads the snaps to the
Snap Store's stable channel (only when the user asks for a release). To rebuild an
existing tag: `gh workflow run release.yml -f tag=vX.Y.Z` (it re-uploads the files).
To only build and test packages from a branch: `gh workflow run release.yml --ref <branch>`.
Once the app is on Flathub, the user updates the tag and commit in the Flathub repo by
hand (agents don't edit Flathub manifests).

### Packages outside Flathub

- **`.deb`**: built on Debian 13 (trixie), so it needs libadwaita 1.6+ (Debian 13,
  Ubuntu 25.04 and newer). Dependencies come from `cargo deb`'s `$auto` plus the
  GStreamer plugins listed in `Cargo.toml`.
- **`.rpm`**: built on Fedora 44 so it installs on 44 and newer; library requirements
  are generated automatically.
- **Snap**: `snap/snapcraft.yaml`, base `core26` with the `gnome` extension (GNOME 51
  libraries, the same as the Flatpak runtime); needs Snapcraft 9.2 or newer. The app
  writes its autostart entry with `Exec=/snap/bin/notidesk` inside a snap, because the
  real binary path changes with every revision; the snap's `autostart:` key picks it up.
  The `notidesk-dbus` slot lets the app own `io.github.onatakduman.Notidesk` on the
  session bus; without it the app exits at start with "not allowed to own the service".
  Testing a snap in CI needs the user's systemd session bus (`loginctl enable-linger`),
  not `dbus-run-session`.
- **Flatpak in CI** is built with `flatpak-builder --user` straight on the Ubuntu runner.
  The `flatpak-github-actions` container failed with "Invalid cross-device link" while
  updating the GNOME SDK, so don't switch back without checking.
- **Snap Store account**: the name `notidesk` and the store account belong to the user.
  Uploads need the `SNAPCRAFT_STORE_CREDENTIALS` repository secret; without it the
  publish job skips with a warning. Agents must never read or print it. The user creates
  it with `snapcraft export-login --snaps=notidesk --acls package_access,package_push,package_update,package_release -`
  and stores it with `gh secret set SNAPCRAFT_STORE_CREDENTIALS --repo onatakduman/Notidesk`.

Screenshots for the store page are in `data/screenshots` and the metainfo points at
them on `main`. Retake them when the UI changes: a fresh `NOTIDESK_DATA_DIR`, a few
demo topics with labels, icons and colours, harmless demo messages, English UI, and
`import -window <window id>` (popovers are separate windows and won't show).
