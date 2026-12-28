#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: memory.sh
# DESCRIPTION: Cross-platform RAM, page cache, and swap usage bars (zero
#              external dependencies).
# USAGE:       memory.sh
# DEPENDENCIES: none
# ==============================================================================

set -u
export LC_NUMERIC=C

while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h)
            echo "Usage: $(basename "$0")"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

fmt_mib() {
    awk -v mib="$1" 'BEGIN {
        if (mib >= 1024) printf "%.1fG", mib / 1024.0
        else printf "%.0fM", mib
    }'
}

render_bar_line() {
    local pct="$1" label="$2" detail="$3" force_color="${4:-}"
    local filled bar color
    if [ "$pct" -lt 0 ] 2>/dev/null; then pct=0; fi
    if [ "$pct" -gt 100 ] 2>/dev/null; then pct=100; fi
    filled=$(( (pct * 8 + 50) / 100 ))
    if [ "$filled" -gt 8 ]; then filled=8; fi
    bar=""
    local i=1
    while [ "$i" -le 8 ]; do
        if [ "$i" -le "$filled" ]; then
            bar="${bar}█"
        else
            bar="${bar}░"
        fi
        i=$((i + 1))
    done

    if [ -n "$force_color" ]; then
        color="$force_color"
    elif [ "$pct" -ge 90 ]; then
        color="red"
    elif [ "$pct" -ge 75 ]; then
        color="yellow"
    else
        color="green"
    fi

    printf '[%s]%s[/%s] %3d%% %-5s %s\n' "$color" "$bar" "$color" "$pct" "$label" "$detail"
}

MEM_TOTAL_MIB=0
MEM_USED_MIB=0
CACHE_MIB=0
SWAP_TOTAL_MIB=0
SWAP_USED_MIB=0
FOUND=false

if [ -r /proc/meminfo ]; then
    # Linux / WSL / Termux
    mem_row="$(awk '
        /^MemTotal:/     { mt = $2 }
        /^MemFree:/      { mf = $2 }
        /^MemAvailable:/ { ma = $2; has_ma = 1 }
        /^Buffers:/      { buf = $2 }
        /^Cached:/       { cac = $2 }
        /^SReclaimable:/ { sre = $2 }
        /^SwapTotal:/    { st = $2 }
        /^SwapFree:/     { sf = $2 }
        END {
            if (mt > 0) {
                cache = buf + cac + sre
                avail = has_ma ? ma : (mf + cache)
                used = mt - avail
                if (used < 0) used = 0
                sused = st - sf
                if (sused < 0) sused = 0
                printf "%.0f|%.0f|%.0f|%.0f|%.0f|true\n", mt / 1024, used / 1024, cache / 1024, st / 1024, sused / 1024
            }
        }
    ' /proc/meminfo 2>/dev/null || true)"
    if [ -n "$mem_row" ]; then
        IFS='|' read -r MEM_TOTAL_MIB MEM_USED_MIB CACHE_MIB SWAP_TOTAL_MIB SWAP_USED_MIB FOUND <<EOF
$mem_row
EOF
    fi
elif [ "$(uname -s 2>/dev/null)" = "Darwin" ] && command -v vm_stat >/dev/null 2>&1 && command -v sysctl >/dev/null 2>&1; then
    # macOS
    total_bytes="$(sysctl -n hw.memsize 2>/dev/null || echo 0)"
    if [ "${total_bytes:-0}" -gt 0 ] 2>/dev/null; then
        mem_row="$(vm_stat 2>/dev/null | awk -v tb="$total_bytes" '
            /page size of [0-9]+ bytes/ {
                match($0, /page size of [0-9]+/)
                ps = substr($0, RSTART + 13, RLENGTH - 13) + 0
            }
            /^Pages active:/                 { gsub(/\./, "", $NF); active = $NF + 0 }
            /^Pages wired down:/             { gsub(/\./, "", $NF); wired = $NF + 0 }
            /^Pages occupied by compressor:/ { gsub(/\./, "", $NF); comp = $NF + 0 }
            /^Pages inactive:/               { gsub(/\./, "", $NF); inact = $NF + 0 }
            /^Pages purgeable:/              { gsub(/\./, "", $NF); purg = $NF + 0 }
            END {
                if (ps <= 0) ps = 4096
                mt = tb / 1048576
                used = (active + wired + comp) * ps / 1048576
                cache = (inact + purg) * ps / 1048576
                if (used > mt) used = mt
                printf "%.0f|%.0f|%.0f|true\n", mt, used, cache
            }
        ' || true)"
        if [ -n "$mem_row" ]; then
            IFS='|' read -r MEM_TOTAL_MIB MEM_USED_MIB CACHE_MIB FOUND <<EOF
$mem_row
EOF
        fi
        swap_raw="$(sysctl -n vm.swapusage 2>/dev/null || true)"
        if [ -n "$swap_raw" ]; then
            swap_row="$(printf '%s\n' "$swap_raw" | awk '
                function to_mib(val,    u, num) {
                    u = toupper(val)
                    num = val
                    gsub(/[^0-9.]/, "", num)
                    num = num + 0
                    if (index(u, "G") > 0) return num * 1024
                    if (index(u, "K") > 0) return num / 1024
                    return num
                }
                {
                    st = ""; su = ""
                    for (i = 1; i <= NF; i++) {
                        if ($i == "total" && $(i+1) == "=") st = $(i+2)
                        if ($i == "used"  && $(i+1) == "=") su = $(i+2)
                    }
                    stm = to_mib(st)
                    sum = to_mib(su)
                    if (stm > 0) {
                        printf "%.0f|%.0f\n", stm, sum
                    }
                }
            ' || true)"
            if [ -n "$swap_row" ]; then
                IFS='|' read -r SWAP_TOTAL_MIB SWAP_USED_MIB <<EOF
$swap_row
EOF
            fi
        fi
    fi
elif command -v free >/dev/null 2>&1; then
    mem_row="$(free -m 2>/dev/null | awk '
        /^Mem:/  { mt = $2 + 0; mu = $3 + 0; bc = $6 + 0 }
        /^Swap:/ { st = $2 + 0; su = $3 + 0 }
        END {
            if (mt > 0) {
                printf "%.0f|%.0f|%.0f|%.0f|%.0f|true\n", mt, mu, bc, st, su
            }
        }
    ' || true)"
    if [ -n "$mem_row" ]; then
        IFS='|' read -r MEM_TOTAL_MIB MEM_USED_MIB CACHE_MIB SWAP_TOTAL_MIB SWAP_USED_MIB FOUND <<EOF
$mem_row
EOF
    fi
fi

if [ "$FOUND" != "true" ] || [ "${MEM_TOTAL_MIB:-0}" -le 0 ] 2>/dev/null; then
    echo "[b]Memory:[/b] [dim]Telemetry unavailable[/dim]"
    exit 0
fi

RAM_PCT=$(( (MEM_USED_MIB * 100 + MEM_TOTAL_MIB / 2) / MEM_TOTAL_MIB ))
CACHE_PCT=$(( (CACHE_MIB * 100 + MEM_TOTAL_MIB / 2) / MEM_TOTAL_MIB ))

echo "[b]Memory:[/b]"
render_bar_line "$RAM_PCT" "RAM" "$(fmt_mib "$MEM_USED_MIB")/$(fmt_mib "$MEM_TOTAL_MIB")"
render_bar_line "$CACHE_PCT" "Cache" "$(fmt_mib "$CACHE_MIB")" "cyan"

if [ "${SWAP_TOTAL_MIB:-0}" -gt 0 ] 2>/dev/null; then
    SWAP_PCT=$(( (SWAP_USED_MIB * 100 + SWAP_TOTAL_MIB / 2) / SWAP_TOTAL_MIB ))
    render_bar_line "$SWAP_PCT" "Swap" "$(fmt_mib "$SWAP_USED_MIB")/$(fmt_mib "$SWAP_TOTAL_MIB")"
else
    printf '[dim]░░░░░░░░   0%% Swap  off[/dim]\n'
fi
