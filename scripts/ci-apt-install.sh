#!/usr/bin/env bash
# Bounded, stall-proof Ubuntu APT installer for GitHub Actions runners.
# Prevents 20-35+ minute hangs when an azure.archive.ubuntu.com backend
# throttles single TCP streams to ~50 KB/s without closing the connection.
set -euo pipefail

if [[ $# -eq 0 ]]; then
    echo "[ci-apt] usage: $0 <package> [package ...]" >&2
    exit 2
fi

UPDATE_TIMEOUT="${SPARK_APT_UPDATE_TIMEOUT:-45}"
DOWNLOAD_TIMEOUT="${SPARK_APT_DOWNLOAD_TIMEOUT:-90}"
MIRRORS_FILE="${SPARK_APT_MIRRORS_FILE:-/etc/apt/apt-mirrors.txt}"
SOURCES_LIST="${SPARK_APT_SOURCES_LIST:-/etc/apt/sources.list}"
SOURCES_DIR="${SPARK_APT_SOURCES_DIR:-/etc/apt/sources.list.d}"

SUDO_CMD=()
if [[ "${SPARK_APT_SUDO-sudo}" != "" ]]; then
    SUDO_CMD=("${SPARK_APT_SUDO-sudo}")
fi

APT_OPTS=(
    -o Acquire::Retries=2
    -o Acquire::http::Timeout=15
    -o Acquire::https::Timeout=15
    -o Acquire::http::Pipeline-Depth=0
    -o DPkg::Lock::Timeout=120
    -o Dpkg::Use-Pty=0
)

run_root() {
    if [[ ${#SUDO_CMD[@]} -gt 0 ]]; then
        "${SUDO_CMD[@]}" env DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a "$@"
    else
        env DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=a "$@"
    fi
}

switch_ubuntu_mirrors() {
    local tier="$1"
    local primary="https://mirrors.edge.kernel.org/ubuntu/"
    if [[ "$tier" -ge 2 ]]; then
        primary="http://archive.ubuntu.com/ubuntu/"
    fi
    echo "[ci-apt] switching Ubuntu APT mirrors away from azure.archive.ubuntu.com (tier=${tier}, primary=${primary})" >&2
    if [[ -f "$MIRRORS_FILE" ]]; then
        if [[ "$tier" -eq 1 ]]; then
            printf '%s\n' \
                "https://mirrors.edge.kernel.org/ubuntu/	priority:1" \
                "https://archive.ubuntu.com/ubuntu/	priority:2" \
                "http://archive.ubuntu.com/ubuntu/	priority:3" \
                "https://security.ubuntu.com/ubuntu/	priority:4" |
                run_root tee "$MIRRORS_FILE" >/dev/null
        else
            printf '%s\n' \
                "http://archive.ubuntu.com/ubuntu/	priority:1" \
                "http://security.ubuntu.com/ubuntu/	priority:2" |
                run_root tee "$MIRRORS_FILE" >/dev/null
        fi
    fi
    local files=()
    [[ -f "$SOURCES_LIST" ]] && files+=("$SOURCES_LIST")
    if [[ -d "$SOURCES_DIR" ]]; then
        while IFS= read -r -d '' file; do
            files+=("$file")
        done < <(find "$SOURCES_DIR" -maxdepth 1 -type f \( -name '*.list' -o -name '*.sources' \) -print0)
    fi
    if [[ ${#files[@]} -gt 0 ]]; then
        local file rewritten
        for file in "${files[@]}"; do
            rewritten="$(sed \
                -e "s|https\\{0,1\\}://azure\\.archive\\.ubuntu\\.com/ubuntu/\\{0,1\\}|${primary}|g" \
                -e "s|https\\{0,1\\}://[^[:space:]]*\\.clouds\\.archive\\.ubuntu\\.com/ubuntu/\\{0,1\\}|${primary}|g" \
                "$file")"
            printf '%s\n' "$rewritten" | run_root tee "$file" >/dev/null
        done
    fi
}

fetch_archives() {
    local dl_timeout="$1"
    shift
    # Run `timeout` inside root so it owns the privileged apt-get + http worker
    # process group and can SIGTERM/SIGKILL throttled connections cleanly.
    # `--download-only` performs zero dpkg unpack mutations while network I/O runs.
    run_root timeout --kill-after=10 "$UPDATE_TIMEOUT" apt-get "${APT_OPTS[@]}" update &&
        run_root timeout --kill-after=10 "$dl_timeout" \
            apt-get "${APT_OPTS[@]}" install -y --download-only --no-install-recommends "$@"
}

downloaded=0
for attempt in 1 2 3; do
    dl_limit="$DOWNLOAD_TIMEOUT"
    if [[ "$attempt" -eq 3 ]]; then
        dl_limit=$((DOWNLOAD_TIMEOUT * 2))
    fi
    if fetch_archives "$dl_limit" "$@"; then
        downloaded=1
        break
    fi
    echo "[ci-apt] warning: apt archive download timed out or failed on attempt ${attempt}/3" >&2
    if [[ "$attempt" -lt 3 ]]; then
        switch_ubuntu_mirrors "$attempt"
    fi
done

if [[ "$downloaded" -ne 1 ]]; then
    echo "::error::[ci-apt] failed to download Ubuntu packages after 3 bounded attempts" >&2
    exit 1
fi

run_root apt-get "${APT_OPTS[@]}" install -y --no-install-recommends "$@"
