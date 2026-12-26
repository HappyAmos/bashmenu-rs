#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: watchdog.sh
# DESCRIPTION: Cross-platform local port & service health status pills.
# USAGE:       watchdog.sh [--targets "ssh:22,docker:svc,tailscaled:svc"]
# CONFIG:      bashmenu.yml -> user.watchdog_targets (comma-separated label:spec)
#              spec: <port> | svc | svc:<unit_or_proc>
# DEPENDENCIES: none
# OPTIONAL:    ss, lsof, netstat, nc, systemctl
# ==============================================================================

set -u

CLI_TARGETS=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --targets)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            CLI_TARGETS="$1"
            ;;
        --targets=*)
            CLI_TARGETS="${1#*=}"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--targets \"ssh:22,docker:svc,tailscaled:svc\"]"
            exit 0
            ;;
        -*)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
        *)
            if [ -n "$CLI_TARGETS" ]; then
                CLI_TARGETS="${CLI_TARGETS},${1}"
            else
                CLI_TARGETS="$1"
            fi
            ;;
    esac
    shift
done

RAW_TARGETS="$CLI_TARGETS"
if [ -z "$RAW_TARGETS" ] && [ -n "${BASHMENU_WATCHDOG_TARGETS:-}" ]; then
    RAW_TARGETS="$BASHMENU_WATCHDOG_TARGETS"
fi
if [ -z "$RAW_TARGETS" ]; then
    CFG_FILE="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
    if [ -r "$CFG_FILE" ]; then
        RAW_TARGETS=$(awk '
            /^[[:space:]]*#/ {next}
            /^user:/ {in_user=1; next}
            /^[a-zA-Z0-9_-]+:/ {in_user=0}
            in_user && /^[[:space:]]+watchdog_targets:[[:space:]]*/ {
                sub(/^[[:space:]]+watchdog_targets:[[:space:]]*/, "");
                sub(/[[:space:]]+#.*/, "");
                gsub(/^[[:space:]]+|[[:space:]]+$/, "");
                sq = sprintf("%c", 39);
                if (length($0) >= 2 &&
                    ((substr($0,1,1) == "\"" && substr($0,length($0),1) == "\"") ||
                     (substr($0,1,1) == sq && substr($0,length($0),1) == sq))) {
                    $0 = substr($0, 2, length($0) - 2);
                }
                print; exit
            }' "$CFG_FILE" 2>/dev/null || true)
    fi
fi

: "${RAW_TARGETS:=ssh:22,docker:svc,tailscaled:svc}"

# Snapshot listening TCP ports once for O(1) checks across targets
LISTEN_PORTS=""
HAVE_PORT_SNAPSHOT=0
if command -v ss >/dev/null 2>&1; then
    LISTEN_PORTS="$(ss -tlnH 2>/dev/null | awk '{print $4}' | sed -E 's/.*:([0-9]+)$/\1/' | sort -u)"
    HAVE_PORT_SNAPSHOT=1
elif command -v lsof >/dev/null 2>&1; then
    LISTEN_PORTS="$(lsof -nP -iTCP -sTCP:LISTEN 2>/dev/null | awk 'NR>1 {print $9}' | sed -E 's/.*:([0-9]+)$/\1/' | sort -u)"
    HAVE_PORT_SNAPSHOT=1
elif command -v netstat >/dev/null 2>&1; then
    LISTEN_PORTS="$(netstat -an 2>/dev/null | awk '/^tcp/ && /LISTEN/ {print $4}' | sed -E 's/.*[:.]([0-9]+)$/\1/' | sort -u)"
    HAVE_PORT_SNAPSHOT=1
fi

check_port() {
    local port="$1"
    if ! [[ "$port" =~ ^[0-9]+$ ]] || [ "$port" -lt 1 ] || [ "$port" -gt 65535 ]; then
        return 1
    fi
    if [ "$HAVE_PORT_SNAPSHOT" -eq 1 ]; then
        printf '%s\n' "$LISTEN_PORTS" | grep -qx -- "$port"
        return $?
    fi
    if command -v nc >/dev/null 2>&1; then
        nc -z -w 1 127.0.0.1 "$port" >/dev/null 2>&1
        return $?
    fi
    return 1
}

check_service() {
    local svc="$1"
    [ -z "$svc" ] && return 1
    case "$svc" in
        -*|*[!a-zA-Z0-9_.@:-]*) return 1 ;;
    esac
    if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
        systemctl is-active --quiet -- "$svc" 2>/dev/null && return 0
        # Also try user systemd unit if system unit is inactive
        systemctl --user is-active --quiet -- "$svc" 2>/dev/null && return 0
    elif command -v launchctl >/dev/null 2>&1; then
        # Require a live PID ($1 != "-") and exact label or ".<svc>" suffix match
        if launchctl list 2>/dev/null | awk -v s="$(printf '%s' "$svc" | tr '[:upper:]' '[:lower:]')" '
            NR > 1 && $1 != "-" && $1 ~ /^[0-9]+$/ {
                lbl = tolower($3)
                if (lbl == s || (length(lbl) > length(s) && substr(lbl, length(lbl) - length(s)) == "." s)) {
                    found = 1; exit 0
                }
            }
            END { exit(found ? 0 : 1) }'; then
            return 0
        fi
    elif command -v rcctl >/dev/null 2>&1; then
        rcctl check "$svc" >/dev/null 2>&1 && return 0
    elif command -v service >/dev/null 2>&1; then
        service "$svc" status >/dev/null 2>&1 && return 0
    fi
    if command -v pgrep >/dev/null 2>&1; then
        pgrep -x -- "$svc" >/dev/null 2>&1 && return 0
    fi
    return 1
}

PILLS=()
IFS=',' read -r -a target_arr <<< "$RAW_TARGETS"
for item in "${target_arr[@]}"; do
    item="${item#"${item%%[![:space:]]*}"}"
    item="${item%"${item##*[![:space:]]}"}"
    [ -z "$item" ] && continue

    label=""
    spec=""
    if [[ "$item" == *:* ]]; then
        label="${item%%:*}"
        spec="${item#*:}"
    else
        label="$item"
        spec="svc"
    fi

    is_up=1
    if [[ "$spec" =~ ^[0-9]+$ ]]; then
        check_port "$spec" && is_up=0
    elif [ "$spec" = "svc" ]; then
        check_service "$label" && is_up=0
    elif [[ "$spec" == svc:* ]]; then
        check_service "${spec#svc:}" && is_up=0
    else
        # Treat arbitrary spec as service/process name
        check_service "$spec" && is_up=0
    fi

    if [ "$is_up" -eq 0 ]; then
        PILLS+=("[color=green]●[/color] ${label}")
    else
        PILLS+=("[color=red]●[/color] [dim]${label}[/dim]")
    fi
done

if [ "${#PILLS[@]}" -eq 0 ]; then
    echo "[dim]Watchdog: no targets configured[/dim]"
    exit 0
fi

out=""
for pill in "${PILLS[@]}"; do
    if [ -n "$out" ]; then
        out="${out}  ${pill}"
    else
        out="${pill}"
    fi
done
echo "$out"
