#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

export DISPLAY="${DISPLAY:-:99}"
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/draki-runtime}"
export LIBGL_ALWAYS_SOFTWARE=1
export WINIT_UNIX_BACKEND="${WINIT_UNIX_BACKEND:-x11}"

# Force Lavapipe software Vulkan ICD so GPUI 0.3 / blade-graphics runs deterministically headless.
LVP_ICD="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -n 1 || true)"
if [[ -n "$LVP_ICD" ]]; then
    export VK_ICD_FILENAMES="$LVP_ICD"
    export VK_DRIVER_FILES="$LVP_ICD"
fi

mkdir -p "$XDG_RUNTIME_DIR" /tmp/.X11-unix
chmod 700 "$XDG_RUNTIME_DIR"
rm -f /tmp/draki-notifications.log

XVFB_PID=""
DUNST_PID=""
OPENBOX_PID=""
TEMP_DUNST_CONF=""
DBUS_SESSION_BUS_PID="${DBUS_SESSION_BUS_PID:-}"

terminate_pids() {
    local alive=()
    local pid
    for pid in "$@"; do
        if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
            kill -TERM "$pid" 2>/dev/null || true
            alive+=("$pid")
        fi
    done
    if [[ ${#alive[@]} -eq 0 ]]; then
        return 0
    fi
    for _ in $(seq 1 20); do
        local remaining=()
        for pid in "${alive[@]}"; do
            if kill -0 "$pid" 2>/dev/null; then
                remaining+=("$pid")
            fi
        done
        if [[ ${#remaining[@]} -eq 0 ]]; then
            return 0
        fi
        alive=("${remaining[@]}")
        sleep 0.05
    done
    for pid in "${alive[@]}"; do
        kill -KILL "$pid" 2>/dev/null || true
    done
}

cleanup() {
    terminate_pids "$OPENBOX_PID" "$DUNST_PID" "$DBUS_SESSION_BUS_PID" "$XVFB_PID"
    wait "$OPENBOX_PID" "$DUNST_PID" "$XVFB_PID" 2>/dev/null || true
    if [[ -n "$TEMP_DUNST_CONF" ]]; then
        rm -f "$TEMP_DUNST_CONF"
    fi
}
trap cleanup EXIT INT TERM

# Start virtual X11 display (1360x900 @ 96 DPI -> 1.0x logical-to-physical scale).
# Redirect stdin/stdout/stderr away from CI pipes so background daemons never hold steps open.
SCREEN_GEOM="${DRAKI_BDD_SCREEN:-1360x900x24}"
Xvfb "$DISPLAY" -screen 0 "$SCREEN_GEOM" -dpi 96 -ac -nolisten tcp </dev/null >/tmp/xvfb.log 2>&1 &
XVFB_PID=$!

for _ in $(seq 1 100); do
    if [[ -S "/tmp/.X11-unix/X${DISPLAY#:}" ]]; then
        break
    fi
    if ! kill -0 "$XVFB_PID" 2>/dev/null; then
        cat /tmp/xvfb.log >&2
        exit 1
    fi
    sleep 0.1
done
if [[ ! -S "/tmp/.X11-unix/X${DISPLAY#:}" ]]; then
    cat /tmp/xvfb.log >&2 || true
    exit 1
fi

# Start isolated D-Bus session bus + dunst notification daemon without inheriting step stdio FDs.
eval "$(dbus-launch --sh-syntax </dev/null 2>/tmp/dbus-launch.log)"
export DBUS_SESSION_BUS_ADDRESS DBUS_SESSION_BUS_PID

DUNST_ARGS=()
if [[ -f "/etc/dunst/dunstrc" ]]; then
    DUNST_ARGS=(-conf "/etc/dunst/dunstrc")
elif [[ -f "$SCRIPT_DIR/dunst/record-notification.sh" ]]; then
    chmod 0755 "$SCRIPT_DIR/dunst/record-notification.sh" || true
    TEMP_DUNST_CONF="$(mktemp /tmp/draki-dunstrc.XXXXXX)"
    cat >"$TEMP_DUNST_CONF" <<EOF
[global]
timeout = 1

[draki]
script = $SCRIPT_DIR/dunst/record-notification.sh
EOF
    DUNST_ARGS=(-conf "$TEMP_DUNST_CONF")
fi

dunst "${DUNST_ARGS[@]}" </dev/null >/tmp/dunst.log 2>&1 &
DUNST_PID=$!

# Start Openbox with borderless (0,0) placement so app coordinates align 1:1 with X11 screen.
OPENBOX_CONF="/etc/xdg/openbox/rc.xml"
if [[ -f "$SCRIPT_DIR/openbox-rc.xml" ]]; then
    OPENBOX_CONF="$SCRIPT_DIR/openbox-rc.xml"
fi
openbox --config-file "$OPENBOX_CONF" </dev/null >/tmp/openbox.log 2>&1 &
OPENBOX_PID=$!
sleep 0.3

# Run target command as a child (never `exec "$@"`, which would wipe the EXIT cleanup trap).
if [[ $# -eq 0 ]]; then
    set +e
    bash
    rc=$?
    set -e
    exit "$rc"
fi
set +e
"$@"
rc=$?
set -e
exit "$rc"
