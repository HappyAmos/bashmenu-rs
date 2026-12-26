#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: gpu.sh
# DESCRIPTION: Cross-platform GPU utilization, VRAM, and temperature telemetry
#              (NVIDIA, AMD/Intel Linux sysfs, macOS; zero required deps).
# USAGE:       gpu.sh [--metric|-c|--celsius] [--imperial|-f|--fahrenheit]
# DEPENDENCIES: none
# OPTIONAL:    nvidia-smi, rocm-smi, lspci
# ==============================================================================

set -u
export LC_NUMERIC=C

UNIT_MODE=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --imperial|--fahrenheit|-f)
            UNIT_MODE="imperial"
            ;;
        --metric|--celsius|-c)
            UNIT_MODE="metric"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--metric|-c|--celsius] [--imperial|-f|--fahrenheit]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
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

trim() {
    local s="$1"
    s="${s#"${s%%[![:space:]]*}"}"
    s="${s%"${s##*[![:space:]]}"}"
    printf '%s' "$s"
}

escape_bb() {
    local s="$1" out=""
    while [[ "$s" == *"["* ]]; do
        out="${out}${s%%\[*}\["
        s="${s#*\[}"
    done
    printf '%s' "${out}${s}"
}

shorten_gpu_name() {
    local n
    n="$(trim "$1")"
    n="${n#NVIDIA GeForce }"
    n="${n#NVIDIA }"
    n="${n#AMD Radeon }"
    n="${n#Advanced Micro Devices, Inc. }"
    n="${n#Intel(R) }"
    n="${n#Intel Corporation }"
    n="$(trim "$n")"
    if [ "${#n}" -gt 22 ]; then
        n="${n:0:21}…"
    fi
    escape_bb "$n"
}

fmt_temp_c() {
    local tc="$1"
    if [ -z "$tc" ] || ! [[ "$tc" =~ ^-?[0-9]+$ ]]; then
        return 0
    fi
    if [ "$UNIT_MODE" = "imperial" ]; then
        local tf=$(( (tc * 9 + 2) / 5 + 32 ))
        printf '%s°F' "$tf"
    else
        printf '%s°C' "$tc"
    fi
}

fmt_mib() {
    awk -v mib="$1" 'BEGIN {
        if (mib >= 1024) printf "%.1fG", mib / 1024.0
        else printf "%.0fM", mib
    }'
}

render_bar_line() {
    local pct="$1" label="$2" detail="${3:-}"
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

    if [ "$pct" -ge 90 ]; then
        color="red"
    elif [ "$pct" -ge 75 ]; then
        color="yellow"
    else
        color="green"
    fi

    if [ -n "$detail" ]; then
        printf '[%s]%s[/%s] %3d%% %-5s %s\n' "$color" "$bar" "$color" "$pct" "$label" "$detail"
    else
        printf '[%s]%s[/%s] %3d%% %s\n' "$color" "$bar" "$color" "$pct" "$label"
    fi
}

# 1. NVIDIA via nvidia-smi
if command -v nvidia-smi >/dev/null 2>&1; then
    nv_line="$(nvidia-smi --query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu --format=csv,noheader,nounits 2>/dev/null | head -n 1 || true)"
    if [ -n "$nv_line" ]; then
        IFS=',' read -r nv_name nv_util nv_vused nv_vtot nv_temp <<EOF
$nv_line
EOF
        nv_name="$(shorten_gpu_name "${nv_name:-NVIDIA}")"
        nv_util="$(trim "${nv_util:-}")"
        nv_vused="$(trim "${nv_vused:-}")"
        nv_vtot="$(trim "${nv_vtot:-}")"
        nv_temp="$(trim "${nv_temp:-}")"

        t_str="$(fmt_temp_c "$nv_temp")"
        if [ -n "$t_str" ]; then
            printf '[b]GPU (%s)[/b]  %s\n' "$nv_name" "$t_str"
        else
            printf '[b]GPU (%s)[/b]\n' "$nv_name"
        fi
        if [[ "$nv_util" =~ ^[0-9]+$ ]]; then
            render_bar_line "$nv_util" "Core"
        fi
        if [[ "$nv_vused" =~ ^[0-9]+$ ]] && [[ "$nv_vtot" =~ ^[0-9]+$ ]] && [ "$nv_vtot" -gt 0 ]; then
            v_pct=$(( (nv_vused * 100 + nv_vtot / 2) / nv_vtot ))
            render_bar_line "$v_pct" "VRAM" "$(fmt_mib "$nv_vused")/$(fmt_mib "$nv_vtot")"
        fi
        exit 0
    fi
fi

# 2. Linux sysfs (/sys/class/drm/card*) — AMD & Intel zero-dep path
if [ -d /sys/class/drm ]; then
    for card in /sys/class/drm/card[0-9]*; do
        # Skip connector paths like card0-DP-1
        case "$(basename "$card")" in
            *-*) continue ;;
        esac
        dev="$card/device"
        [ -d "$dev" ] || continue

        # Detect AMD GPU (gpu_busy_percent or mem_info_vram_total)
        if [ -r "$dev/gpu_busy_percent" ] || [ -r "$dev/mem_info_vram_total" ]; then
            gpu_name="AMD"
            if command -v lspci >/dev/null 2>&1 && [ -r "$dev/uevent" ]; then
                pci_slot="$(awk -F= '/^PCI_SLOT_NAME=/{print $2; exit}' "$dev/uevent" 2>/dev/null || true)"
                if [[ "$pci_slot" =~ ^[0-9a-fA-F:.]+$ ]]; then
                    lspci_name="$(lspci -s "$pci_slot" 2>/dev/null | sed 's/^[^:]*:[^:]*: //' | sed 's/ (rev .*//' || true)"
                    [ -n "$lspci_name" ] && gpu_name="$lspci_name"
                fi
            fi
            gpu_name="$(shorten_gpu_name "$gpu_name")"

            temp_c=""
            for hw in "$dev"/hwmon/hwmon*/temp1_input; do
                if [ -r "$hw" ]; then
                    raw_t="$(cat "$hw" 2>/dev/null || true)"
                    if [[ "$raw_t" =~ ^[0-9]+$ ]] && [ "$raw_t" -gt 0 ]; then
                        temp_c=$(( raw_t / 1000 ))
                        break
                    fi
                fi
            done

            t_str="$(fmt_temp_c "$temp_c")"
            if [ -n "$t_str" ]; then
                printf '[b]GPU (%s)[/b]  %s\n' "$gpu_name" "$t_str"
            else
                printf '[b]GPU (%s)[/b]\n' "$gpu_name"
            fi

            if [ -r "$dev/gpu_busy_percent" ]; then
                busy="$(trim "$(cat "$dev/gpu_busy_percent" 2>/dev/null || true)")"
                if [[ "$busy" =~ ^[0-9]+$ ]]; then
                    render_bar_line "$busy" "Core"
                fi
            fi
            if [ -r "$dev/mem_info_vram_used" ] && [ -r "$dev/mem_info_vram_total" ]; then
                vused_b="$(trim "$(cat "$dev/mem_info_vram_used" 2>/dev/null || true)")"
                vtot_b="$(trim "$(cat "$dev/mem_info_vram_total" 2>/dev/null || true)")"
                if [[ "$vused_b" =~ ^[0-9]+$ ]] && [[ "$vtot_b" =~ ^[0-9]+$ ]] && [ "$vtot_b" -gt 0 ]; then
                    vused_m=$(( vused_b / 1048576 ))
                    vtot_m=$(( vtot_b / 1048576 ))
                    v_pct=$(( (vused_b * 100 + vtot_b / 2) / vtot_b ))
                    render_bar_line "$v_pct" "VRAM" "$(fmt_mib "$vused_m")/$(fmt_mib "$vtot_m")"
                fi
            fi
            exit 0
        fi

        # Detect Intel GPU (gt_cur_freq_mhz / rps_cur_freq_mhz)
        cur_f=""
        max_f=""
        if [ -r "$card/gt_cur_freq_mhz" ] && [ -r "$card/gt_max_freq_mhz" ]; then
            cur_f="$(trim "$(cat "$card/gt_cur_freq_mhz" 2>/dev/null || true)")"
            max_f="$(trim "$(cat "$card/gt_max_freq_mhz" 2>/dev/null || true)")"
        elif [ -r "$card/gt/gt0/rps_cur_freq_mhz" ] && [ -r "$card/gt/gt0/rps_max_freq_mhz" ]; then
            cur_f="$(trim "$(cat "$card/gt/gt0/rps_cur_freq_mhz" 2>/dev/null || true)")"
            max_f="$(trim "$(cat "$card/gt/gt0/rps_max_freq_mhz" 2>/dev/null || true)")"
        fi
        if [[ "$cur_f" =~ ^[0-9]+$ ]] && [[ "$max_f" =~ ^[0-9]+$ ]] && [ "$max_f" -gt 0 ]; then
            gpu_name="Intel GPU"
            if command -v lspci >/dev/null 2>&1 && [ -r "$dev/uevent" ]; then
                pci_slot="$(awk -F= '/^PCI_SLOT_NAME=/{print $2; exit}' "$dev/uevent" 2>/dev/null || true)"
                if [[ "$pci_slot" =~ ^[0-9a-fA-F:.]+$ ]]; then
                    lspci_name="$(lspci -s "$pci_slot" 2>/dev/null | sed 's/^[^:]*:[^:]*: //' | sed 's/ (rev .*//' || true)"
                    [ -n "$lspci_name" ] && gpu_name="$lspci_name"
                fi
            fi
            gpu_name="$(shorten_gpu_name "$gpu_name")"
            clk_pct=$(( (cur_f * 100 + max_f / 2) / max_f ))
            printf '[b]GPU (%s)[/b]\n' "$gpu_name"
            render_bar_line "$clk_pct" "Clock" "${cur_f}/${max_f}MHz"
            exit 0
        fi
    done
fi

# 3. macOS fallback via ioreg / system_profiler
if [ "$(uname -s 2>/dev/null)" = "Darwin" ]; then
    mac_gpu=""
    if command -v ioreg >/dev/null 2>&1; then
        mac_gpu="$(ioreg -r -d 1 -c IOAccelerator 2>/dev/null | awk -F'"' '/"model"/{print $4; exit}' || true)"
    fi
    if [ -n "$mac_gpu" ]; then
        printf '[b]GPU:[/b] %s\n' "$(shorten_gpu_name "$mac_gpu")"
        exit 0
    fi
fi

echo "[b]GPU:[/b] [dim]No supported GPU telemetry[/dim]"
