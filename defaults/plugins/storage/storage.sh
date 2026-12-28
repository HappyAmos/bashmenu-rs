#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: storage.sh
# DESCRIPTION: Cross-platform mounted filesystem usage bars (zero external deps).
# USAGE:       storage.sh [--limit N]
# DEPENDENCIES: none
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

LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_STORAGE_LIMIT:-5}}}"
if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=5
fi

if ! command -v df >/dev/null 2>&1; then
    echo "[b]Storage:[/b] [dim](df not installed)[/dim]"
    exit 0
fi

OUT="$(LC_NUMERIC=C df -P -h 2>/dev/null | LC_NUMERIC=C awk -v limit="$LIMIT" '
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }
    NR == 1 { next }
    {
        fs = $1
        size = $2
        used = $3
        pct_s = $5
        # Mount point may contain spaces; fields 6..NF
        mnt = $6
        for (i = 7; i <= NF; i++) mnt = mnt " " $i

        # Skip virtual/pseudo filesystems
        if (fs ~ /^(tmpfs|devtmpfs|efivarfs|squashfs|overlay|udev|none|proc|sysfs|cgroup|devfs|map|autofs|nsfs|portal|fuse\.portal)/) next
        if (mnt ~ /^(\/boot\/efi|\/snap\/|\/run\/|\/sys\/|\/proc\/|\/dev\/|\/System\/Volumes\/(VM|Preboot|Update|xarts|iSCPreboot|Hardware))/) next
        if (seen[mnt]++) next

        gsub(/%/, "", pct_s)
        if (pct_s !~ /^[0-9]+$/) next
        pct = pct_s + 0

        # 8-cell bar
        filled = int((pct * 8 + 50) / 100)
        if (filled > 8) filled = 8
        if (filled < 0) filled = 0
        bar = ""
        for (i = 1; i <= 8; i++) bar = bar (i <= filled ? "█" : "░")

        color = "green"
        if (pct >= 90) color = "red"
        else if (pct >= 75) color = "yellow"

        # Truncate long mount labels and escape literal brackets
        disp = mnt
        if (length(disp) > 12) disp = "…" substr(disp, length(disp) - 10)
        disp = escape_bb(disp)

        printf "[color=%s]%s[/color] %3d%% %-12s [dim]%s/%s[/dim]\n", color, bar, pct, disp, used, size
        count++
        if (count >= limit) exit
    }
')"

if [ -z "$OUT" ]; then
    echo "[b]Storage:[/b] [dim](no mounts detected)[/dim]"
else
    echo "[b]Storage:[/b]"
    printf '%s\n' "$OUT"
fi
