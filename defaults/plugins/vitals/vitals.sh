#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: vitals.sh
# DESCRIPTION: Cross-platform system vitals with rolling Unicode sparkline.
# USAGE:       vitals.sh [--imperial|-f|--fahrenheit] [--metric|-c|--celsius]
# DEPENDENCIES: none
# ==============================================================================

set -u
export LC_NUMERIC=C

UNIT_MODE=""
for arg in "$@"; do
    case "$arg" in
        --imperial|--fahrenheit|-f)
            UNIT_MODE="imperial"
            ;;
        --metric|--celsius|-c)
            UNIT_MODE="metric"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--imperial|-f|--fahrenheit] [--metric|-c|--celsius]"
            exit 0
            ;;
        -*)
            echo "Unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

# Unit priority: 1) CLI flag  2) BASHMENU_UNITS  3) bashmenu.yml user.units
#                4) system locale (US/LR/MM -> imperial)  5) metric
if [ -z "$UNIT_MODE" ] && [ -n "${BASHMENU_UNITS:-}" ]; then
    case "$(printf '%s' "$BASHMENU_UNITS" | tr '[:upper:]' '[:lower:]')" in
        imperial|fahrenheit|f) UNIT_MODE="imperial" ;;
        metric|celsius|c) UNIT_MODE="metric" ;;
    esac
fi
if [ -z "$UNIT_MODE" ]; then
    CFG_FILE="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
    if [ -r "$CFG_FILE" ]; then
        cfg_units=$(awk '
            /^[[:space:]]*#/ {next}
            /^user:/ {in_user=1; next}
            /^[a-zA-Z0-9_-]+:/ {in_user=0}
            in_user && /^[[:space:]]+units:[[:space:]]*/ {
                sub(/^[[:space:]]+units:[[:space:]]*/, "");
                sub(/[[:space:]]+#.*/, "");
                gsub(/^[[:space:]]+|[[:space:]]+$/, "");
                sq = sprintf("%c", 39);
                if (length($0) >= 2 &&
                    ((substr($0,1,1) == "\"" && substr($0,length($0),1) == "\"") ||
                     (substr($0,1,1) == sq && substr($0,length($0),1) == sq))) {
                    $0 = substr($0, 2, length($0) - 2);
                }
                print tolower($0); exit
            }' "$CFG_FILE" 2>/dev/null || true)
        case "$cfg_units" in
            imperial|fahrenheit|f) UNIT_MODE="imperial" ;;
            metric|celsius|c) UNIT_MODE="metric" ;;
        esac
    fi
fi
if [ -z "$UNIT_MODE" ]; then
    _loc="${LC_ALL:-${LC_MEASUREMENT:-${LANG:-}}}"
    _loc="${_loc%%.*}"
    _loc="${_loc%%@*}"
    case "$_loc" in
        *_[uU][sS]|*-[uU][sS]|*_[lL][rR]|*-[lL][rR]|*_[mM][mM]|*-[mM][mM])
            UNIT_MODE="imperial" ;;
        *)
            UNIT_MODE="metric" ;;
    esac
fi

CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/bashmenu"
mkdir -p "$CACHE_DIR" 2>/dev/null || true

SPARK_FILE="$CACHE_DIR/vitals_spark.hist"
CPU_PREV_FILE="$CACHE_DIR/vitals_cpu.prev"

# Write content atomically via temp file in $CACHE_DIR to prevent torn reads.
atomic_write() {
    local target="$1" content="$2" tmp
    [ -d "$CACHE_DIR" ] || return 1
    tmp=$(mktemp "$CACHE_DIR/.tmp.XXXXXX" 2>/dev/null) || return 1
    if printf '%s\n' "$content" > "$tmp" 2>/dev/null; then
        mv -f "$tmp" "$target" 2>/dev/null || rm -f "$tmp"
    else
        rm -f "$tmp"
    fi
}

OS_TYPE="$(uname -s 2>/dev/null || echo Unknown)"
CPU_PCT=""
RAM_STR=""
DISK_STR=""
TEMP_STR=""

# --- Disk usage (POSIX df -kP works on Linux, macOS, BSD) ---
if command -v df >/dev/null 2>&1; then
    DISK_STR=$(df -kP / 2>/dev/null | awk 'NR==2 {v=$(NF-1); gsub(/%/,"",v); if (v ~ /^[0-9]+$/) printf "%s%%", v}')
fi

# --- OS-specific CPU, RAM, and optional Temp ---
case "$OS_TYPE" in
    Linux)
        # Instant CPU % using cached /proc/stat delta ("total busy"); fallback to loadavg.
        if [ -r /proc/stat ]; then
            if read -r _ user nice sys idle iowait irq softirq steal _ < /proc/stat; then
                total=$(( 10#${user:-0} + 10#${nice:-0} + 10#${sys:-0} + 10#${idle:-0} + 10#${iowait:-0} + 10#${irq:-0} + 10#${softirq:-0} + 10#${steal:-0} ))
                busy=$(( total - 10#${idle:-0} - 10#${iowait:-0} ))
                if [ -r "$CPU_PREV_FILE" ]; then
                    read -r prev_total prev_busy < "$CPU_PREV_FILE" 2>/dev/null || true
                    case "${prev_total:-}" in
                        ''|*[!0-9]*) prev_total="" ;;
                    esac
                    case "${prev_busy:-}" in
                        ''|*[!0-9]*) prev_busy="" ;;
                    esac
                    if [ -n "$prev_total" ] && [ -n "$prev_busy" ]; then
                        dt=$(( total - 10#$prev_total ))
                        db=$(( busy - 10#$prev_busy ))
                        if [ "$dt" -gt 0 ] && [ "$db" -ge 0 ]; then
                            CPU_PCT=$(( (db * 100) / dt ))
                        fi
                    fi
                fi
                atomic_write "$CPU_PREV_FILE" "$total $busy" || true
            fi
        fi

        if [ -z "$CPU_PCT" ] && [ -r /proc/loadavg ]; then
            cores=$(nproc 2>/dev/null || true)
            if [ -z "$cores" ]; then
                cores=$(grep -c '^processor' /proc/cpuinfo 2>/dev/null || true)
            fi
            case "${cores:-}" in ''|*[!0-9]*|0) cores=1 ;; esac
            CPU_PCT=$(awk -v c="$cores" '{p=int(($1/c)*100); if(p>100)p=100; print p}' /proc/loadavg 2>/dev/null)
        fi

        if [ -r /proc/meminfo ]; then
            RAM_STR=$(awk '
                /^MemTotal:/ {t=$2}
                /^MemAvailable:/ {a=$2}
                /^MemFree:/ {f=$2}
                /^Buffers:/ {b=$2}
                /^Cached:/ {c=$2}
                END {
                    if (t > 0) {
                        avail = (a > 0) ? a : (f + b + c);
                        used = t - avail;
                        printf "%.1f/%.1fG", used/1048576, t/1048576;
                    }
                }' /proc/meminfo 2>/dev/null)
        fi

        TEMP_C=""
        for zone in /sys/class/thermal/thermal_zone*; do
            [ -r "$zone/type" ] || continue
            ztype=$(cat "$zone/type" 2>/dev/null || true)
            if [ "$ztype" = "x86_pkg_temp" ] || [ "$ztype" = "cpu-thermal" ]; then
                raw_t=$(cat "$zone/temp" 2>/dev/null || true)
                case "$raw_t" in
                    ''|*[!0-9]*) ;;
                    *)
                        if [ "$((10#$raw_t))" -gt 0 ]; then
                            TEMP_C="$((10#$raw_t / 1000))"
                            break
                        fi
                        ;;
                esac
            fi
        done
        if [ -z "$TEMP_C" ] && [ -r /sys/class/thermal/thermal_zone0/temp ]; then
            raw_t=$(cat /sys/class/thermal/thermal_zone0/temp 2>/dev/null || true)
            case "$raw_t" in
                ''|*[!0-9]*) ;;
                *)
                    [ "$((10#$raw_t))" -gt 0 ] && TEMP_C="$((10#$raw_t / 1000))"
                    ;;
            esac
        fi
        if [ -n "$TEMP_C" ]; then
            if [ "$UNIT_MODE" = "imperial" ]; then
                TEMP_STR="$(( (TEMP_C * 9 + 2) / 5 + 32 ))°F"
            else
                TEMP_STR="${TEMP_C}°C"
            fi
        fi
        ;;
    Darwin)
        cores=$(sysctl -n hw.ncpu 2>/dev/null || true)
        case "${cores:-}" in ''|*[!0-9]*|0) cores=1 ;; esac
        load1=$(sysctl -n vm.loadavg 2>/dev/null | awk '{gsub(/[{}]/,""); print $1}')
        if [ -n "$load1" ]; then
            CPU_PCT=$(awk -v l="$load1" -v c="$cores" 'BEGIN{p=int((l/c)*100); if(p>100)p=100; print p}')
        fi
        mem_bytes=$(sysctl -n hw.memsize 2>/dev/null || echo 0)
        if [ "$mem_bytes" -gt 0 ] 2>/dev/null && command -v vm_stat >/dev/null 2>&1; then
            # Sum active + wired + compressed pages to approximate used physical RAM on macOS.
            RAM_STR=$(vm_stat 2>/dev/null | awk -v total="$mem_bytes" '
                /page size of/ {ps=$8}
                /Pages active:/ {gsub(/\./,"",$3); act=$3}
                /Pages wired down:/ {gsub(/\./,"",$4); wir=$4}
                /Pages occupied by compressor:/ {gsub(/\./,"",$5); cmp=$5}
                END {
                    if (ps == 0) ps = 4096;
                    used = (act + wir + cmp) * ps;
                    printf "%.1f/%.1fG", used/1073741824, total/1073741824;
                }')
        fi
        ;;
    FreeBSD|OpenBSD|NetBSD)
        cores=$(sysctl -n hw.ncpu 2>/dev/null || true)
        case "${cores:-}" in ''|*[!0-9]*|0) cores=1 ;; esac
        load1=$(sysctl -n vm.loadavg 2>/dev/null | awk '{gsub(/[{}]/,""); print $1}')
        if [ -n "$load1" ]; then
            CPU_PCT=$(awk -v l="$load1" -v c="$cores" 'BEGIN{p=int((l/c)*100); if(p>100)p=100; print p}')
        fi
        mem_bytes=$(sysctl -n hw.physmem64 2>/dev/null || sysctl -n hw.physmem 2>/dev/null || echo 0)
        if [ "$mem_bytes" -gt 0 ] 2>/dev/null; then
            RAM_STR=$(awk -v total="$mem_bytes" 'BEGIN{printf "%.1fG", total/1073741824}')
        fi
        ;;
    MINGW*|MSYS*|CYGWIN*)
        if command -v powershell.exe >/dev/null 2>&1; then
            CPU_PCT=$(powershell.exe -NoProfile -Command "(Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average" 2>/dev/null | tr -d '\r' | awk '{printf "%d", $1}')
        fi
        ;;
esac

# Validate and clamp CPU_PCT to 0..100
case "${CPU_PCT:-}" in
    ''|*[!0-9]*) CPU_PCT=0 ;;
esac
[ "$CPU_PCT" -lt 0 ] && CPU_PCT=0
[ "$CPU_PCT" -gt 100 ] && CPU_PCT=100

# --- Update rolling sparkline (last 8 samples) ---
spark_vals=""
if [ -r "$SPARK_FILE" ]; then
    spark_vals=$(tr '\n' ' ' < "$SPARK_FILE" 2>/dev/null || true)
fi
spark_vals=$(printf '%s %s\n' "$spark_vals" "$CPU_PCT" | awk '{
    n = 0;
    for (i = 1; i <= NF; i++) {
        if ($i ~ /^[0-9]+$/) vals[++n] = $i;
    }
    start = (n > 8) ? n - 7 : 1;
    for (i = start; i <= n; i++) {
        printf "%s%s", vals[i], (i < n ? " " : "");
    }
}')
atomic_write "$SPARK_FILE" "$spark_vals" || true

SPARK=$(printf '%s\n' "$spark_vals" | awk '{
    split("▁ ▂ ▃ ▄ ▅ ▆ ▇ █", bars, " ");
    out = "";
    for (i = 1; i <= NF; i++) {
        v = $i + 0;
        if (v < 0) v = 0;
        if (v > 100) v = 100;
        idx = int((v * 8) / 101) + 1;
        if (idx < 1) idx = 1;
        if (idx > 8) idx = 8;
        out = out bars[idx];
    }
    print out;
}')

OUT="[b]Vitals:[/b] CPU ${SPARK} ${CPU_PCT}%"
[ -n "$RAM_STR" ] && OUT="$OUT | RAM ${RAM_STR}"
[ -n "$DISK_STR" ] && OUT="$OUT | Disk ${DISK_STR}"
[ -n "$TEMP_STR" ] && OUT="$OUT | Temp ${TEMP_STR}"

printf '%s\n' "$OUT"
