#!/usr/bin/env bash
# Starts a headless desktop session for testing Notidesk without a monitor:
# Xvfb, a D-Bus session bus, a notification daemon (dunst) and a D-Bus monitor
# that logs every notification. Source it, then run the app:
#
#   source tools/headless-session.sh
#   NOTIDESK_DATA_DIR=/tmp/notidesk-data target/debug/notidesk &
#   import -window root /tmp/shot.png        # screenshot
#   cat "$NOTIFY_LOG"                        # notifications sent
set -e
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/tmp/runtime-$(id -u)}
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export DISPLAY=${DISPLAY:-:99}
export GDK_BACKEND=x11
export GSK_RENDERER=${GSK_RENDERER:-cairo}
export NO_AT_BRIDGE=1
pgrep -x Xvfb >/dev/null || (Xvfb "$DISPLAY" -screen 0 1280x820x24 >/tmp/xvfb.log 2>&1 &)
sleep 1
if [ -z "$DBUS_SESSION_BUS_ADDRESS" ]; then
  eval "$(dbus-launch --sh-syntax)"
fi
export NOTIFY_LOG=/tmp/notifications.log
pgrep -x dunst >/dev/null || (dunst >/tmp/dunst.log 2>&1 &)
pgrep -f "dbus-monitor.*Notifications" >/dev/null || \
  (dbus-monitor "interface=org.freedesktop.Notifications,member=Notify" >"$NOTIFY_LOG" 2>&1 &)
set +e
