#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: terminal_radar.sh
# DESCRIPTION: Pure Bash interactive animated NWS weather radar viewer using
#              curl and chafa (zero Python or external image-library deps).
# USAGE:       terminal_radar.sh [STATION] [-f|--format MODE] [-s|--symbols MODE]
# DEPENDENCIES:
#   curl, chafa
# ==============================================================================

set -euo pipefail

# --- Configuration ---
DEFAULT_LOCATION="KDTX"
FORMAT_MODE="auto"       # "auto", "kitty", "sixels", "iterm", or "symbols"
RENDER_FORMAT=""         # Resolved output format passed to chafa --format
SYMBOL_MODE="block"      # "block" (ANSI half-blocks) or "braille" (Unicode Braille)
COLOR_MODE="full"        # "full" (truecolor), "256", "16", "8", or "none"
SIZE=""                  # Optional WxH (e.g. 80x40), auto-detected if empty
DELAY_MS=250             # Initial frame delay in milliseconds
MIN_DELAY_MS=50
MAX_DELAY_MS=2000
STEP_DELAY_MS=50
USER_AGENT="terminal-radar-bash/3.1"

TMP_DIR=""
SAVED_STTY=""
TTY_INIT=0
BG_PID=""
TARGET_SIZE=""
FOOTER_ROW=24
FRAME_COUNT=0
LAST_MOD_EPOCH=0
STATION=""
RESOLVED_LABEL=""
FRAMES=()
TIMESTAMPS=()
CURL_OPTS=(-sfL --connect-timeout 8 --max-time 20)

# Print CLI usage and interactive keybindings, then exit.
usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS] [LOCATION]

Render an interactive, looping NWS weather radar in your terminal using pure Bash.
No Python or extra image libraries required—only curl and chafa.

LOCATION can be:
  - A 5-digit US ZIP code (e.g., 48201)
  - A 3- or 4-letter US airport code (e.g., DTW, KDTW, ORD)
  - A 4-letter NEXRAD radar station ID (e.g., KDTX, KGRR)
  - An NWS regional mosaic name (e.g., CENTGRLAKES, CONUS)

Options:
  -f, --format MODE     Output format: auto, kitty, sixels, iterm, symbols (default: auto)
  -b, --braille         Use Unicode Braille characters instead of ANSI half-blocks
  -c, --colors MODE     Color mode: full, 256, 16, 8, none (default: full)
  -s, --size WxH        Set output dimensions in columns x rows (e.g., 80x40)
  -d, --delay MS        Initial delay between frames in milliseconds (default: 250)
  -h, --help            Show this help message

Interactive Controls:
  + / =                 Speed up animation
  - / _                 Slow down animation
  Left / ,              Pause & step backward one frame
  Right / .             Pause & step forward one frame
  r                     Refresh radar frames from NWS
  Space                 Pause / resume playback
  q / Esc               Quit
EOF
    exit 0
}

# Clean up background jobs, Kitty graphics state, terminal settings, and temp files.
cleanup() {
    if [[ -n "$BG_PID" ]]; then
        pkill -P "$BG_PID" 2>/dev/null || true
        kill "$BG_PID" 2>/dev/null || true
        wait "$BG_PID" 2>/dev/null || true
    fi
    if (( TTY_INIT == 1 )); then
        if [[ "$RENDER_FORMAT" == "kitty" ]]; then
            printf '\033_Ga=d,d=A,q=2\033\134'
        fi
        printf "\033[?25h\033[0m"
        if [[ -n "$SAVED_STTY" ]]; then
            stty "$SAVED_STTY" 2>/dev/null || true
        else
            stty echo icanon 2>/dev/null || true
        fi
    fi
    if [[ -n "$TMP_DIR" && -d "$TMP_DIR" ]]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# --- Parse Arguments ---
TARGET=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        -f|--format)
            if [[ $# -lt 2 ]]; then
                echo "Error: '$1' requires a value (auto, kitty, sixels, iterm, symbols)." >&2
                exit 1
            fi
            FORMAT_MODE="$2"
            shift 2
            ;;
        -b|--braille)
            SYMBOL_MODE="braille"
            shift
            ;;
        -c|--colors)
            if [[ $# -lt 2 ]]; then
                echo "Error: '$1' requires a value (full, 256, 16, 8, none)." >&2
                exit 1
            fi
            COLOR_MODE="$2"
            shift 2
            ;;
        -s|--size)
            if [[ $# -lt 2 ]]; then
                echo "Error: '$1' requires a WxH value (e.g., 80x40)." >&2
                exit 1
            fi
            SIZE="$2"
            shift 2
            ;;
        -d|--delay)
            if [[ $# -lt 2 ]]; then
                echo "Error: '$1' requires a millisecond value." >&2
                exit 1
            fi
            DELAY_MS="$2"
            shift 2
            ;;
        -h|--help)
            usage
            ;;
        -*)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
        *)
            TARGET="$1"
            shift
            ;;
    esac
done

if ! [[ "$DELAY_MS" =~ ^[0-9]+$ ]]; then
    echo "Error: --delay must be a positive integer in milliseconds." >&2
    exit 1
fi
if (( DELAY_MS < MIN_DELAY_MS )); then
    DELAY_MS=$MIN_DELAY_MS
elif (( DELAY_MS > MAX_DELAY_MS )); then
    DELAY_MS=$MAX_DELAY_MS
fi

TARGET="${TARGET:-$DEFAULT_LOCATION}"
TARGET="${TARGET^^}"

case "$FORMAT_MODE" in
    auto|kitty|sixels|iterm|symbols) ;;
    *)
        echo "Error: --format must be one of: auto, kitty, sixels, iterm, symbols." >&2
        exit 1
        ;;
esac

case "$COLOR_MODE" in
    full|256|16|8|none) ;;
    *)
        echo "Error: --colors must be one of: full, 256, 16, 8, none." >&2
        exit 1
        ;;
esac

if [[ -n "$SIZE" ]] && ! [[ "$SIZE" =~ ^[1-9][0-9]*x[1-9][0-9]*$ ]]; then
    echo "Error: --size must be in WxH format (e.g., 80x40)." >&2
    exit 1
fi

# Actively probe the terminal via Kitty Graphics query + Primary DA (\033[c)
# so any Kitty- or Sixel-capable terminal is detected without hardcoding names.
probe_terminal_graphics() {
    [[ -t 0 && -t 1 ]] || return 1
    local saved_probe_stty resp ch in_csi=0
    saved_probe_stty=$(stty -g 2>/dev/null || true)
    stty -echo -icanon min 0 time 1 2>/dev/null || return 1

    printf '\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\033\\\033[c'
    resp=""
    while IFS= read -rsn1 -t 0.15 ch; do
        resp+="$ch"
        if [[ "$ch" == "[" ]]; then
            in_csi=1
        elif (( in_csi == 1 )) && [[ "$ch" == "c" ]]; then
            break
        fi
    done

    if [[ -n "$saved_probe_stty" ]]; then
        stty "$saved_probe_stty" 2>/dev/null || true
    fi

    if [[ "$resp" == *"_Gi=31;OK"* ]]; then
        RENDER_FORMAT="kitty"
        return 0
    fi
    if [[ "$resp" =~ \[\?([0-9]+\;)*4(\;|$|c) ]]; then
        RENDER_FORMAT="sixels"
        return 0
    fi
    if [[ -n "$resp" ]]; then
        RENDER_FORMAT="symbols"
        return 0
    fi
    return 1
}

# Resolve output format: explicit -f wins, then explicit -b forces symbols,
# then active TTY capability probe, then env-var fallback.
resolve_render_format() {
    if [[ "$FORMAT_MODE" != "auto" ]]; then
        RENDER_FORMAT="$FORMAT_MODE"
        return
    fi
    if [[ "$SYMBOL_MODE" == "braille" ]]; then
        RENDER_FORMAT="symbols"
        return
    fi
    if probe_terminal_graphics; then
        return
    fi
    if [[ -n "${KITTY_WINDOW_ID:-}" || "${TERM:-}" == "xterm-kitty" || "${TERM_PROGRAM:-}" == "bm-kitty" || -n "${GHOSTTY_RESOURCES_DIR:-}" || "${TERM:-}" == "xterm-ghostty" || "${TERM_PROGRAM:-}" == "ghostty" ]]; then
        RENDER_FORMAT="kitty"
    elif [[ "${TERM:-}" == foot* || "${TERM:-}" == yaft* || "${TERM:-}" == mlterm* || "${TERM_PROGRAM:-}" == "WezTerm" ]]; then
        RENDER_FORMAT="sixels"
    else
        RENDER_FORMAT="symbols"
    fi
}
resolve_render_format

# Build chafa CLI arguments; --symbols/--colors apply only in symbols mode.
build_chafa_args() {
    CHAFA_ARGS=(--format="$RENDER_FORMAT" --size "$1")
    if [[ "$RENDER_FORMAT" == "symbols" ]]; then
        CHAFA_ARGS+=(--symbols "$SYMBOL_MODE" --colors "$COLOR_MODE")
    fi
}

# --- Dependency Check (Pure Bash + curl + chafa) ---
for cmd in curl chafa; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "Error: '$cmd' is required but not installed." >&2
        exit 1
    fi
done

# --- Lightweight JSON Extractor (Pure Bash + grep/sed, no jq needed) ---
json_val() {
    local key="$1"
    (
        grep -oE "\"${key}\"[[:space:]]*:[[:space:]]*\"?[^\",}]+\"?" \
            | head -n 1 \
            | sed -E "s/^\"${key}\"[[:space:]]*:[[:space:]]*\"?//; s/\"?$//"
    ) || true
}

# --- Location Resolution ---
# Resolves mosaic name, 5-digit US ZIP, 3/4-letter airport/ICAO, or radar ID into STATION.
resolve_station() {
    local input="$1"

    case "$input" in
        ALASKA|CARIB|CENTGRLAKES|CONUS|GUAM|HAWAII|NORTHEAST|NORTHROCKIES|PACNORTHWEST|PACSOUTHWEST|SOUTHMISSVLY|SOUTHPLAINS|SOUTHEAST|UPPERMISSVLY)
            STATION="$input"
            RESOLVED_LABEL="Mosaic: $input"
            return
            ;;
    esac

    if [[ "$input" =~ ^[0-9]{5}$ ]]; then
        local zip_json lat lon points_json
        zip_json=$(curl "${CURL_OPTS[@]}" "https://api.zippopotam.us/us/$input" || true)
        lat=$(printf "%s" "$zip_json" | json_val "latitude")
        lon=$(printf "%s" "$zip_json" | json_val "longitude")

        if [[ -z "$lat" || -z "$lon" ]]; then
            echo "Error: Could not resolve ZIP code '$input'." >&2
            return 1
        fi

        points_json=$(curl "${CURL_OPTS[@]}" -H "User-Agent: $USER_AGENT" "https://api.weather.gov/points/${lat},${lon}" || true)
        STATION=$(printf "%s" "$points_json" | json_val "radarStation")
        if [[ -z "$STATION" || "$STATION" == "null" ]]; then
            echo "Error: Could not find an NWS radar station for ZIP '$input' ($lat, $lon)." >&2
            return 1
        fi
        RESOLVED_LABEL="ZIP $input -> $STATION"
        return 0
    fi

    if [[ "$input" =~ ^[A-Z]{3,4}$ ]]; then
        local icao="$input"
        if [[ ${#icao} -eq 3 ]]; then
            icao="K${icao}"
        fi

        local station_json
        station_json=$(curl "${CURL_OPTS[@]}" -H "User-Agent: $USER_AGENT" "https://api.weather.gov/stations/${icao}" 2>/dev/null || true)
        if [[ -n "$station_json" ]]; then
            local found
            found=$(printf "%s" "$station_json" | json_val "radarStation")
            if [[ -n "$found" && "$found" != "null" ]]; then
                STATION="$found"
                RESOLVED_LABEL="$icao -> $STATION"
                return 0
            fi
        fi

        STATION="$icao"
        RESOLVED_LABEL="Station $STATION"
        return 0
    fi

    STATION="$input"
    RESOLVED_LABEL="$STATION"
    return 0
}

# --- Determine Target Render Dimensions ---
# Computes WxH reserving 4 rows for header/footer and using ~2:1 terminal cell aspect ratio.
compute_target_size() {
    local cols="" rows="" max_h max_w stty_out
    if stty_out=$(stty size 2>/dev/null); then
        read -r rows cols <<< "$stty_out" || true
    fi
    if ! [[ "$cols" =~ ^[1-9][0-9]*$ ]]; then
        cols=$(tput cols 2>/dev/null || echo 80)
    fi
    if ! [[ "$rows" =~ ^[1-9][0-9]*$ ]]; then
        rows=$(tput lines 2>/dev/null || echo 36)
    fi
    if [[ -n "$SIZE" ]]; then
        TARGET_SIZE="$SIZE"
        max_h=${SIZE#*x}
    else
        max_h=$(( rows - 4 ))
        if (( max_h < 12 )); then
            max_h=12
        fi
        max_w=$(( max_h * 2 ))
        if (( max_w > cols )); then
            max_w=$cols
        fi
        TARGET_SIZE="${max_w}x${max_h}"
    fi
    FOOTER_ROW=$(( max_h + 2 ))
    if (( FOOTER_ROW > rows )); then
        FOOTER_ROW=$rows
    fi
}

# --- Animated GIF Composited Frame Renderer (chafa + awk) ---
# Lets chafa's built-in libnsgif decoder composite all delta/inter-frame layers
# in a single pass (--animate=on --duration=0 --speed=1000fps), then splits the
# ANSI stream in awk (C-speed, avoiding O(N^2) Bash string slicing) into files.
render_gif_frames_to_dir() {
    local gif_file="$1"
    local target_size="$2"
    local out_dir="$3"

    rm -f "$out_dir"/frame_*.ansi
    local count
    build_chafa_args "$target_size"
    count=$(
        chafa "${CHAFA_ARGS[@]}" --animate=on --duration=0 --speed=1000fps \
            "$gif_file" \
        | awk -v outdir="$out_dir" '
            BEGIN {
                esc = sprintf("%c", 27)
                rest_seq = esc "[u"
                idx = 0
                fname = sprintf("%s/frame_%03d.ansi", outdir, idx)
                buf = ""
            }
            {
                line = $0
                gsub(/\033\[s/, "", line)
                gsub(/\033\[\?25[lh]/, "", line)
                while ((pos = index(line, rest_seq)) > 0) {
                    before = substr(line, 1, pos - 1)
                    if (before != "") {
                        buf = (buf == "" ? before : buf "\n" before)
                    }
                    gsub(/^\n+|\n+$/, "", buf)
                    if (buf != "") {
                        printf "%s", buf > fname
                        close(fname)
                        idx++
                        fname = sprintf("%s/frame_%03d.ansi", outdir, idx)
                        buf = ""
                    }
                    line = substr(line, pos + length(rest_seq))
                }
                if (line != "") {
                    buf = (buf == "" ? line : buf "\n" line)
                }
            }
            END {
                gsub(/^\n+|\n+$/, "", buf)
                if (buf != "") {
                    printf "%s", buf > fname
                    close(fname)
                    idx++
                }
                print idx
            }
        '
    ) || return 1

    [[ "$count" =~ ^[0-9]+$ ]] && (( count > 0 )) || return 1
    printf "%s\n" "$count" > "$out_dir/count.txt"
    return 0
}

# --- Fetch & Pre-Render Frames into a Staging Directory ---
fetch_and_render_to_dir() {
    local out_dir="$1"
    local target_size="$2"
    local url="https://radar.weather.gov/ridge/standard/${STATION}_loop.gif"
    local raw_gif="$out_dir/loop.gif"
    local hdr_file="$out_dir/headers.txt"

    mkdir -p "$out_dir"
    rm -f "$out_dir"/frame_*.ansi "$out_dir/timestamps.txt" "$out_dir/count.txt" "$raw_gif" "$hdr_file"

    local loop_ok=0
    if curl "${CURL_OPTS[@]}" -D "$hdr_file" -H "User-Agent: $USER_AGENT" "$url" -o "$raw_gif"; then
        if render_gif_frames_to_dir "$raw_gif" "$target_size" "$out_dir"; then
            loop_ok=1
        fi
    fi

    # Parse HTTP Last-Modified header into epoch seconds for frame timestamps
    local last_mod_str=""
    if [[ -f "$hdr_file" ]]; then
        last_mod_str=$(
            grep -i '^last-modified:' "$hdr_file" \
                | head -n 1 \
                | sed -E 's/^[Ll]ast-[Mm]odified:[[:space:]]*//; s/\r$//'
        ) || true
    fi
    if [[ -n "$last_mod_str" ]]; then
        LAST_MOD_EPOCH=$(date -d "$last_mod_str" +%s 2>/dev/null || date +%s)
    else
        LAST_MOD_EPOCH=$(date +%s)
    fi

    if (( loop_ok == 1 )); then
        local count i
        count=$(cat "$out_dir/count.txt")
        # NWS standard loops update roughly every 5 minutes (300s) leading up to Last-Modified
        for (( i=0; i<count; i++ )); do
            local offset_sec=$(( (count - 1 - i) * 300 ))
            local frame_epoch=$(( LAST_MOD_EPOCH - offset_sec ))
            local local_ts utc_ts
            local_ts=$(date -d "@$frame_epoch" "+%Y-%m-%d %H:%M %Z" 2>/dev/null || date "+%Y-%m-%d %H:%M %Z")
            utc_ts=$(date -u -d "@$frame_epoch" "+%H:%MZ" 2>/dev/null || date -u "+%H:%MZ")
            printf "%s (%s) [est.]\n" "$local_ts" "$utc_ts" >> "$out_dir/timestamps.txt"
        done
    else
        # Fallback to single static image if station has no active multi-frame loop
        local static_url="https://radar.weather.gov/ridge/standard/${STATION}_0.gif"
        curl "${CURL_OPTS[@]}" -D "$hdr_file" -H "User-Agent: $USER_AGENT" "$static_url" -o "$raw_gif" || return 1
        build_chafa_args "$target_size"
        chafa "${CHAFA_ARGS[@]}" "$raw_gif" \
            > "$out_dir/frame_000.ansi" || return 1
        printf "1\n" > "$out_dir/count.txt"
        local local_ts utc_ts
        local_ts=$(date -d "@$LAST_MOD_EPOCH" "+%Y-%m-%d %H:%M %Z" 2>/dev/null || date "+%Y-%m-%d %H:%M %Z")
        utc_ts=$(date -u -d "@$LAST_MOD_EPOCH" "+%H:%MZ" 2>/dev/null || date -u "+%H:%MZ")
        printf "%s (%s)\n" "$local_ts" "$utc_ts" > "$out_dir/timestamps.txt"
    fi

    return 0
}

# --- Load Pre-Rendered Frames from Staging Directory into Memory ---
load_frames_from_dir() {
    local src_dir="$1"
    if [[ ! -f "$src_dir/count.txt" ]]; then
        return 1
    fi
    local count i f_path
    count=$(cat "$src_dir/count.txt")
    if ! [[ "$count" =~ ^[0-9]+$ ]] || (( count == 0 )); then
        return 1
    fi

    FRAMES=()
    for (( i=0; i<count; i++ )); do
        printf -v f_path "%s/frame_%03d.ansi" "$src_dir" "$i"
        if [[ ! -f "$f_path" ]]; then
            return 1
        fi
        FRAMES+=("$(cat "$f_path")")
    done

    TIMESTAMPS=()
    if [[ -f "$src_dir/timestamps.txt" ]]; then
        mapfile -t TIMESTAMPS < "$src_dir/timestamps.txt"
    fi
    FRAME_COUNT=${#FRAMES[@]}
    if [[ "$RENDER_FORMAT" == "kitty" ]]; then
        local esc=$'\033'
        for (( i=0; i<FRAME_COUNT; i++ )); do
            # Strip chafa's leading cursor-reservation escapes (IND/CUU) before APC
            if [[ "${FRAMES[i]}" == *"${esc}_G"* ]]; then
                FRAMES[i]="${esc}_G${FRAMES[i]#*"${esc}_G"}"
            fi
            FRAMES[i]="${FRAMES[i]/a=T,/a=T,C=1,q=2,}"
        done
    fi
    (( FRAME_COUNT > 0 ))
}

# --- Main Execution ---
TMP_DIR=$(mktemp -d)
compute_target_size

# Save terminal state, hide cursor, and disable echo immediately so q/Esc works during loading
SAVED_STTY=$(stty -g 2>/dev/null || true)
TTY_INIT=1
printf "\033[?25l"
stty -echo 2>/dev/null || true

# Run initial station lookup + fetch + render in background so UI never locks up
INIT_DIR="$TMP_DIR/init"
mkdir -p "$INIT_DIR"
(
    if ! resolve_station "$TARGET" 2>"$INIT_DIR/err.txt"; then
        exit 1
    fi
    printf "%s\n" "$STATION" > "$INIT_DIR/station.txt"
    printf "%s\n" "$RESOLVED_LABEL" > "$INIT_DIR/label.txt"
    if ! fetch_and_render_to_dir "$INIT_DIR" "$TARGET_SIZE" 2>>"$INIT_DIR/err.txt"; then
        echo "Error: Failed to retrieve radar imagery for '$STATION'." >> "$INIT_DIR/err.txt"
        exit 1
    fi
) &
BG_PID=$!

spin_chars=('|' '/' '-' "\\")
spin_i=0
while kill -0 "$BG_PID" 2>/dev/null; do
    printf "\r\033[1;36mNWS Radar:\033[0m Loading \033[1;33m%s\033[0m... %s  \033[2m(Press q/Esc to cancel)\033[0m\033[K" \
        "$TARGET" "${spin_chars[$spin_i]}"
    spin_i=$(( (spin_i + 1) % 4 ))
    cancel_key=""
    if IFS= read -rsn1 -t 0.1 cancel_key; then
        case "$cancel_key" in
            "q"|"Q"|$'\x1b')
                printf "\r\033[K"
                exit 0
                ;;
        esac
    fi
done

init_rc=0
wait "$BG_PID" || init_rc=$?
BG_PID=""
printf "\r\033[K"

if (( init_rc != 0 )); then
    if [[ -s "$INIT_DIR/err.txt" ]]; then
        cat "$INIT_DIR/err.txt" >&2
    else
        echo "Error: Failed to retrieve radar imagery for '$TARGET'." >&2
    fi
    exit 1
fi

STATION=$(cat "$INIT_DIR/station.txt")
RESOLVED_LABEL=$(cat "$INIT_DIR/label.txt")
if ! load_frames_from_dir "$INIT_DIR"; then
    echo "Error: Failed to load rendered radar frames for '$STATION'." >&2
    exit 1
fi

idx=0
paused=0
status_note=""
refresh_dir="$TMP_DIR/refresh"

printf '\033[H\033[2J'

while true; do
    # Reap completed background refresh without blocking playback
    if [[ -n "$BG_PID" ]] && ! kill -0 "$BG_PID" 2>/dev/null; then
        ref_rc=0
        wait "$BG_PID" || ref_rc=$?
        BG_PID=""
        if (( ref_rc == 0 )) && load_frames_from_dir "$refresh_dir"; then
            if (( idx >= FRAME_COUNT )); then
                idx=0
            fi
            printf '\033[H\033[2J'
            status_note="[Refreshed $(date +%H:%M:%S)]"
        else
            status_note="[Refresh failed]"
        fi
    fi

    # Build current frame output in a single buffer for tear-free terminal updates
    local_state="PLAYING"
    if (( paused == 1 )); then
        local_state="PAUSED "
    fi

    fps_x10=$(( 10000 / DELAY_MS ))
    fps_str="$(( fps_x10 / 10 )).$(( fps_x10 % 10 ))"

    live_note="$status_note"
    if [[ -n "$BG_PID" ]]; then
        live_note="[Refreshing...]"
    fi

    header_line=$(printf "\033[1;36mNWS Radar:\033[0m %-22s \033[1;33mFrame:\033[0m %02d/%02d  \033[1;32mTime:\033[0m %s" \
        "$RESOLVED_LABEL" "$(( idx + 1 ))" "$FRAME_COUNT" "${TIMESTAMPS[$idx]:-Unknown}")
    footer_line=$(printf "\033[7m %s \033[0m Speed: %dms (%s FPS) | [+/-] Speed  [</>] Step  [r] Refresh  [Space] Pause  [q/Esc] Quit %s" \
        "$local_state" "$DELAY_MS" "$fps_str" "$live_note")

    # Render frame + header + footer; Kitty mode swaps a=T inside Synchronized Output
    if [[ "$RENDER_FORMAT" == "kitty" ]]; then
        printf '\033[?2026h\033[H%s\033[K\033[2;1H\033_Ga=d,d=A,q=2\033\\%s\033[%d;1H%s\033[K\033[J\033[?2026l' \
            "$header_line" "${FRAMES[$idx]}" "$FOOTER_ROW" "$footer_line"
    else
        printf "\033[H%s\033[K\n%s\n%s\033[K\033[J" "$header_line" "${FRAMES[$idx]}" "$footer_line"
    fi
    status_note=""

    # Format delay in seconds for bash `read -t`
    printf -v sleep_sec "%d.%03d" "$(( DELAY_MS / 1000 ))" "$(( DELAY_MS % 1000 ))"

    key=""
    if IFS= read -rsn1 -t "$sleep_sec" key; then
        case "$key" in
            "+"|"=")
                DELAY_MS=$(( DELAY_MS - STEP_DELAY_MS ))
                if (( DELAY_MS < MIN_DELAY_MS )); then
                    DELAY_MS=$MIN_DELAY_MS
                fi
                ;;
            "-"|"_")
                DELAY_MS=$(( DELAY_MS + STEP_DELAY_MS ))
                if (( DELAY_MS > MAX_DELAY_MS )); then
                    DELAY_MS=$MAX_DELAY_MS
                fi
                ;;
            ",")
                if (( FRAME_COUNT > 0 )); then
                    paused=1
                    idx=$(( (idx - 1 + FRAME_COUNT) % FRAME_COUNT ))
                fi
                ;;
            ".")
                if (( FRAME_COUNT > 0 )); then
                    paused=1
                    idx=$(( (idx + 1) % FRAME_COUNT ))
                fi
                ;;
            $'\x1b')
                seq=""
                if IFS= read -rsn2 -t 0.02 seq; then
                    case "$seq" in
                        "[C")
                            if (( FRAME_COUNT > 0 )); then
                                paused=1
                                idx=$(( (idx + 1) % FRAME_COUNT ))
                            fi
                            ;;
                        "[D")
                            if (( FRAME_COUNT > 0 )); then
                                paused=1
                                idx=$(( (idx - 1 + FRAME_COUNT) % FRAME_COUNT ))
                            fi
                            ;;
                    esac
                else
                    break
                fi
                ;;
            "r"|"R")
                if [[ -z "$BG_PID" ]]; then
                    compute_target_size
                    fetch_and_render_to_dir "$refresh_dir" "$TARGET_SIZE" >/dev/null 2>&1 &
                    BG_PID=$!
                fi
                ;;
            " ")
                paused=$(( 1 - paused ))
                ;;
            "q"|"Q")
                break
                ;;
        esac
    else
        # Advance frame only on normal frame timeout (not when adjusting speed)
        if (( paused == 0 && FRAME_COUNT > 0 )); then
            idx=$(( (idx + 1) % FRAME_COUNT ))
        fi
    fi
done
