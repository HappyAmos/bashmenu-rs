#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: sys-alerts.sh
# DESCRIPTION: Uptime, load averages, and recent system warnings/errors
#              (zero external dependencies).
# USAGE:       sys-alerts.sh [--limit N]
# DEPENDENCIES: none
# OPTIONAL:    journalctl
# ==============================================================================

set -u

CLI_LIMIT=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --limit)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            CLI_LIMIT="$1"
            ;;
        --limit=*)
            CLI_LIMIT="${1#*=}"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--limit N]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_SYS_ALERTS_LIMIT:-3}}}"
if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=3
fi

# 1. Uptime + Load average (Linux /proc first, fallback to uptime command)
UP_STR=""
LOAD_STR=""
if [ -r /proc/uptime ]; then
    UP_STR="$(awk '{
        s = int($1)
        d = int(s / 86400); s %= 86400
        h = int(s / 3600);  s %= 3600
        m = int(s / 60)
        if (d > 0) printf "%dd %dh %dm", d, h, m
        else if (h > 0) printf "%dh %dm", h, m
        else printf "%dm", m
    }' /proc/uptime 2>/dev/null || true)"
fi
if [ -r /proc/loadavg ]; then
    LOAD_STR="$(awk '{printf "%s %s %s", $1, $2, $3}' /proc/loadavg 2>/dev/null || true)"
fi
if [ -z "$UP_STR" ] || [ -z "$LOAD_STR" ]; then
    if command -v uptime >/dev/null 2>&1; then
        RAW_UP="$(uptime 2>/dev/null || true)"
        if [ -z "$UP_STR" ]; then
            UP_STR="$(printf '%s\n' "$RAW_UP" | sed -E 's/^.*up[[:space:]]+([^,]+(,[^,]+)?),[[:space:]]+[0-9]+[[:space:]]+user.*$/\1/' | sed -E 's/[[:space:]]+/ /g')"
        fi
        if [ -z "$LOAD_STR" ]; then
            LOAD_STR="$(printf '%s\n' "$RAW_UP" | sed -E 's/^.*load averages?:[[:space:]]*//')"
        fi
    fi
fi

echo "[b]System[/b] [dim]up ${UP_STR:-?} | load ${LOAD_STR:-?}[/dim]"

# 2. Recent warnings/errors (priorities 0..4: emerg through warning) via journalctl
if command -v journalctl >/dev/null 2>&1; then
    LOGS="$(journalctl -q -p warning -n "$LIMIT" --no-pager --output=short 2>/dev/null | awk '
        function escape_bb(s, out, i) {
            out = ""
            while ((i = index(s, "[")) > 0) {
                out = out substr(s, 1, i - 1) "\\" "["
                s = substr(s, i + 1)
            }
            return out s
        }
        NF >= 5 {
            time = $3
            # Strip month, day, time, host -> keep unit + message
            msg = $5
            for (i = 6; i <= NF; i++) msg = msg " " $i
            # Shorten PID brackets like daemon[1234]: -> daemon:
            sub(/\[[0-9]+\]:/, ":", msg)
            if (length(msg) > 52) msg = substr(msg, 1, 51) "…"
            msg = escape_bb(msg)
            printf "[color=yellow]![/color] [dim]%s[/dim] %s\n", time, msg
        }
    ')"
    if [ -n "$LOGS" ]; then
        printf '%s\n' "$LOGS"
    else
        echo "[color=green]●[/color] [dim]No recent warnings/errors[/dim]"
    fi
else
    echo "[dim]journalctl unavailable on this host[/dim]"
fi
