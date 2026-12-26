#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: top-procs.sh
# DESCRIPTION: Cross-platform top CPU/memory processes snapshot (zero external deps).
# USAGE:       top-procs.sh [--limit N] [--sort cpu|mem]
# DEPENDENCIES: none
# ==============================================================================

set -u

CLI_LIMIT=""
CLI_SORT=""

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
        --sort)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            CLI_SORT="$1"
            ;;
        --sort=*)
            CLI_SORT="${1#*=}"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--limit N] [--sort cpu|mem]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_TOP_PROCS_LIMIT:-4}}}"
if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=4
fi

SORT_BY="$(printf '%s' "${CLI_SORT:-${BASHMENU_PLUGIN_SORT:-cpu}}" | tr '[:upper:]' '[:lower:]')"
case "$SORT_BY" in
    mem|memory|ram|rss) SORT_KEY="2" ;;
    *)                  SORT_KEY="1" ;;
esac

if ! command -v ps >/dev/null 2>&1; then
    echo "[b]Top Procs:[/b] [dim](ps not installed)[/dim]"
    exit 0
fi

# Cross-platform ps (Linux procps + macOS/BSD): exclude this script & ps itself
OUT="$(LC_NUMERIC=C ps -eo pid=,pcpu=,pmem=,rss=,comm= 2>/dev/null | LC_NUMERIC=C awk -v self="$$" '
    {
        pid = $1 + 0
        cpu = $2 + 0
        mem = $3 + 0
        rss = $4 + 0
        # comm may contain spaces on macOS
        cmd = $5
        for (i = 6; i <= NF; i++) cmd = cmd " " $i
        sub(/^.*\//, "", cmd)
        if (pid == self || cmd == "ps" || cmd == "") next
        printf "%06.1f\t%012.0f\t%05.1f\t%04.1f\t%s\n", cpu, rss, cpu, mem, cmd
    }
' | LC_NUMERIC=C sort -t$'\t' -k"${SORT_KEY},${SORT_KEY}rn" | head -n "$LIMIT" | LC_NUMERIC=C awk -F'\t' '
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }
    function format_rss(kb) {
        if (kb >= 1073741824) return sprintf("%4.1fT", kb / 1073741824.0)
        if (kb >= 104857600)  return sprintf("%4.0fG", kb / 1048576.0)
        if (kb >= 1048576)    return sprintf("%4.1fG", kb / 1048576.0)
        if (kb >= 10240)      return sprintf("%4.0fM", kb / 1024.0)
        if (kb >= 1024)       return sprintf("%4.1fM", kb / 1024.0)
        return sprintf("%4dK", int(kb))
    }
    {
        cpu_num = $1 + 0
        rss_kb = $2 + 0
        cpu_s = $3
        mem_s = $4
        cmd = $5
        if (length(cmd) > 14) cmd = substr(cmd, 1, 13) "…"
        cmd = escape_bb(cmd)
        ram_s = format_rss(rss_kb)
        color = "green"
        if (cpu_num >= 70) color = "red"
        else if (cpu_num >= 25) color = "yellow"
        printf "[color=%s]%s%%[/color]  [dim]%s%%[/dim]  [dim]%5s[/dim]  %s\n", color, cpu_s, mem_s, ram_s, cmd
    }
')"

if [ -z "$OUT" ]; then
    echo "[b]Top Procs:[/b] [dim](unavailable)[/dim]"
else
    echo "[b]Top Procs:[/b]"
    echo "[dim]CPU     MEM      RAM  PROCESS[/dim]"
    printf '%s\n' "$OUT"
fi
