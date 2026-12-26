#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: top-procs.sh
# DESCRIPTION: Cross-platform top CPU/memory processes snapshot (zero external deps).
# USAGE:       top-procs.sh [--limit N]
# CONFIG:      bashmenu.yml -> user.top_procs_limit (default: 4)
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

read_user_setting() {
    local key="$1"
    local cfg="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
    [ -r "$cfg" ] || return 0
    awk -v k="$key" '
        /^[[:space:]]*#/ || /^[[:space:]]*$/ { next }
        /^user:[[:space:]]*(#.*)?$/ { in_user = 1; child_indent = -1; next }
        /^[^[:space:]]/ { in_user = 0; child_indent = -1; next }
        in_user {
            match($0, /^[[:space:]]*/)
            ind = RLENGTH
            if (child_indent < 0) child_indent = ind
            if (ind != child_indent) next
            rest = substr($0, ind + 1)
            if (index(rest, k ":") != 1) next
            val = substr(rest, length(k) + 2)
            sub(/^[[:space:]]+/, "", val)
            if (substr(val, 1, 1) == "\"") {
                val = substr(val, 2)
                if (match(val, /"/)) val = substr(val, 1, RSTART - 1)
            } else if (substr(val, 1, 1) == sprintf("%c", 39)) {
                val = substr(val, 2)
                if (match(val, sprintf("%c", 39))) val = substr(val, 1, RSTART - 1)
            } else {
                sub(/[[:space:]]+#.*/, "", val)
                sub(/[[:space:]]+$/, "", val)
            }
            if (val != "" && val != "null" && val != "~") print val
            exit
        }
    ' "$cfg" 2>/dev/null || true
}

LIMIT="${CLI_LIMIT:-${BASHMENU_TOP_PROCS_LIMIT:-$(read_user_setting top_procs_limit)}}"
if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=4
fi

if ! command -v ps >/dev/null 2>&1; then
    echo "[b]Top Procs:[/b] [dim](ps not installed)[/dim]"
    exit 0
fi

# Cross-platform ps (Linux procps + macOS/BSD): exclude this script & ps itself
OUT="$(LC_NUMERIC=C ps -eo pid=,pcpu=,pmem=,comm= 2>/dev/null | LC_NUMERIC=C awk -v self="$$" '
    {
        pid = $1 + 0
        cpu = $2 + 0
        mem = $3 + 0
        # comm may contain spaces on macOS
        cmd = $4
        for (i = 5; i <= NF; i++) cmd = cmd " " $i
        sub(/^.*\//, "", cmd)
        if (pid == self || cmd == "ps" || cmd == "") next
        printf "%06.1f\t%05.1f\t%04.1f\t%s\n", cpu, cpu, mem, cmd
    }
' | LC_NUMERIC=C sort -t$'\t' -k1,1rn | head -n "$LIMIT" | LC_NUMERIC=C awk -F'\t' '
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }
    {
        cpu_num = $1 + 0
        cpu_s = $2
        mem_s = $3
        cmd = $4
        if (length(cmd) > 16) cmd = substr(cmd, 1, 15) "…"
        cmd = escape_bb(cmd)
        color = "green"
        if (cpu_num >= 70) color = "red"
        else if (cpu_num >= 25) color = "yellow"
        printf "[color=%s]%s%%[/color]  [dim]%s%%[/dim]  %s\n", color, cpu_s, mem_s, cmd
    }
')"

if [ -z "$OUT" ]; then
    echo "[b]Top Procs:[/b] [dim](unavailable)[/dim]"
else
    echo "[b]Top Procs:[/b]"
    echo "[dim]CPU     MEM    PROCESS[/dim]"
    printf '%s\n' "$OUT"
fi
