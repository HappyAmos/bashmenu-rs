#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: weather.sh
# DESCRIPTION: Cross-platform weather widget.
#              Location priority: 1) lat,lon  2) ZIP/postal code  3) IP fallback.
#              Note: Bare 5-digit postal codes resolve via zippopotam.us/us/.
# USAGE:       weather.sh [lat,lon | postal_code] [--celsius|-c] [--fahrenheit|-f]
# DEPENDENCIES:
#   curl
# OPTIONAL:    python3, wget
# ==============================================================================

set -u
export LC_NUMERIC=C

CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/bashmenu"
mkdir -p "$CACHE_DIR" 2>/dev/null || true

UNIT=""
UNIT_SYM=""
LOC_ARG=""

for arg in "$@"; do
    case "$arg" in
        --metric|--celsius|-c)
            UNIT="celsius"
            UNIT_SYM="°C"
            ;;
        --imperial|--fahrenheit|-f)
            UNIT="fahrenheit"
            UNIT_SYM="°F"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [lat,lon | postal_code] [--metric|-c|--celsius] [--imperial|-f|--fahrenheit]"
            exit 0
            ;;
        -*)
            echo "Unknown option: $arg" >&2
            exit 2
            ;;
        *)
            # Ignore unexpanded template placeholders like {user.postal_code}
            case "$arg" in
                \{*\}) continue ;;
            esac
            if [ -n "$arg" ]; then
                LOC_ARG="${LOC_ARG:+$LOC_ARG }$arg"
            fi
            ;;
    esac
done

# Unit priority: 1) CLI flag  2) BASHMENU_UNITS  3) bashmenu.yml user.units
#                4) system locale (US/LR/MM -> imperial)  5) metric
if [ -z "$UNIT" ] && [ -n "${BASHMENU_UNITS:-}" ]; then
    case "$(printf '%s' "$BASHMENU_UNITS" | tr '[:upper:]' '[:lower:]')" in
        metric|celsius|c) UNIT="celsius"; UNIT_SYM="°C" ;;
        imperial|fahrenheit|f) UNIT="fahrenheit"; UNIT_SYM="°F" ;;
    esac
fi
if [ -z "$UNIT" ]; then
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
            metric|celsius|c) UNIT="celsius"; UNIT_SYM="°C" ;;
            imperial|fahrenheit|f) UNIT="fahrenheit"; UNIT_SYM="°F" ;;
        esac
    fi
fi
if [ -z "$UNIT" ]; then
    _loc="${LC_ALL:-${LC_MEASUREMENT:-${LANG:-}}}"
    _loc="${_loc%%.*}"
    _loc="${_loc%%@*}"
    case "$_loc" in
        *_[uU][sS]|*-[uU][sS]|*_[lL][rR]|*-[lL][rR]|*_[mM][mM]|*-[mM][mM])
            UNIT="fahrenheit"; UNIT_SYM="°F" ;;
        *)
            UNIT="celsius"; UNIT_SYM="°C" ;;
    esac
fi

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

is_coord() {
    [[ "$1" =~ ^-?[0-9]+(\.[0-9]+)?$ ]]
}

is_num() {
    [[ "$1" =~ ^-?[0-9]+(\.[0-9]+)?$ ]]
}

# Lightweight pure-Bash JSON value extractor; trims whitespace and rejects "null".
json_val() {
    local key="$1" val
    val=$(grep -oE "\"${key}\"[[:space:]]*:[[:space:]]*\"?[^\",}]+\"?" \
        | head -n 1 \
        | sed -E "s/^\"${key}\"[[:space:]]*:[[:space:]]*\"?//; s/\"?[[:space:]]*$//" || true)
    [ "$val" = "null" ] && val=""
    printf '%s' "$val"
}

url_encode() {
    local s="$1"
    if command -v python3 >/dev/null 2>&1; then
        python3 -c 'import sys, urllib.parse; sys.stdout.write(urllib.parse.quote(sys.argv[1], safe=""))' "$s" 2>/dev/null && return
    fi
    LC_ALL=C UE_IN="$s" awk 'BEGIN {
        s = ENVIRON["UE_IN"];
        for (i = 0; i < 256; i++) ord[sprintf("%c", i)] = i;
        out = "";
        for (i = 1; i <= length(s); i++) {
            c = substr(s, i, 1);
            if (c ~ /^[A-Za-z0-9._~-]$/) out = out c;
            else out = out sprintf("%%%02X", ord[c]);
        }
        printf "%s", out;
    }'
}

fetch_url() {
    local url="$1"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --connect-timeout 2 -m 4 -A "BashMenu/1.0" "$url" 2>/dev/null || true
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c '
import sys, urllib.request
try:
    req = urllib.request.Request(sys.argv[1], headers={"User-Agent": "BashMenu/1.0"})
    with urllib.request.urlopen(req, timeout=4) as r:
        sys.stdout.write(r.read().decode("utf-8", errors="replace"))
except Exception:
    pass
' "$url" 2>/dev/null || true
    elif command -v wget >/dev/null 2>&1; then
        wget -qO- -T 4 -U "BashMenu/1.0" "$url" 2>/dev/null || true
    fi
}

if ! command -v curl >/dev/null 2>&1 \
    && ! command -v python3 >/dev/null 2>&1 \
    && ! command -v wget >/dev/null 2>&1; then
    echo "[b]Weather:[/b] [dim]Requires curl, wget, or python3[/dim]"
    exit 0
fi

# Fallback to env or bashmenu.yml user.postal_code if no arg provided
if [ -z "$LOC_ARG" ]; then
    if [ -n "${WEATHER_LAT:-}" ] && [ -n "${WEATHER_LON:-}" ]; then
        LOC_ARG="${WEATHER_LAT},${WEATHER_LON}"
    elif [ -n "${WEATHER_ZIP:-}" ]; then
        LOC_ARG="${WEATHER_ZIP}"
    else
        CFG_FILE="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
        if [ -r "$CFG_FILE" ]; then
            LOC_ARG=$(awk '
                /^[[:space:]]*#/ {next}
                /^user:/ {in_user=1; next}
                /^[a-zA-Z0-9_-]+:/ {in_user=0}
                in_user && /^[[:space:]]+postal_code:[[:space:]]*/ {
                    sub(/^[[:space:]]+postal_code:[[:space:]]*/, "");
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
fi

LAT=""
LON=""
LOC_LABEL=""

# 1) Explicit lat,lon
if [[ "$LOC_ARG" =~ ^-?[0-9]+(\.[0-9]+)?,-?[0-9]+(\.[0-9]+)?$ ]]; then
    LAT="${LOC_ARG%,*}"
    LON="${LOC_ARG#*,}"
    LOC_LABEL="${LAT},${LON}"
# 2) ZIP / postal code -> lat,lon (cached as "LAT|LON|LOC_LABEL")
elif [ -n "$LOC_ARG" ]; then
    SAFE_PREFIX=$(printf '%s' "$LOC_ARG" | tr -cd '[:alnum:]_-')
    KEY_HASH=$(printf '%s' "$LOC_ARG" | cksum 2>/dev/null | awk '{print $1}' || echo 0)
    GEO_CACHE="$CACHE_DIR/weather_geo_${SAFE_PREFIX:-loc}_${KEY_HASH}.cache"
    if [ -r "$GEO_CACHE" ]; then
        IFS='|' read -r c_lat c_lon c_label < "$GEO_CACHE" 2>/dev/null || true
        if is_coord "${c_lat:-}" && is_coord "${c_lon:-}"; then
            LAT="$c_lat"
            LON="$c_lon"
            LOC_LABEL="${c_label:-$LOC_ARG}"
        fi
    fi
    if [ -z "$LAT" ] || [ -z "$LON" ]; then
        # Bare 5-digit ZIPs resolve via US Zippopotam; others fall through to Open-Meteo geocoding.
        if [[ "$LOC_ARG" =~ ^[0-9]{5}$ ]]; then
            zip_json=$(fetch_url "https://api.zippopotam.us/us/${LOC_ARG}")
            c_lat=$(printf '%s' "$zip_json" | json_val "latitude")
            c_lon=$(printf '%s' "$zip_json" | json_val "longitude")
            if is_coord "$c_lat" && is_coord "$c_lon"; then
                LAT="$c_lat"
                LON="$c_lon"
                place=$(printf '%s' "$zip_json" | json_val "place name")
                state=$(printf '%s' "$zip_json" | json_val "state abbreviation")
                if [ -n "$place" ] && [ -n "$state" ]; then
                    LOC_LABEL="${place}, ${state}"
                else
                    LOC_LABEL="ZIP ${LOC_ARG}"
                fi
            fi
        fi
        if [ -z "$LAT" ] || [ -z "$LON" ]; then
            enc=$(url_encode "$LOC_ARG")
            geo_json=$(fetch_url "https://geocoding-api.open-meteo.com/v1/search?name=${enc}&count=1&format=json")
            c_lat=$(printf '%s' "$geo_json" | json_val "latitude")
            c_lon=$(printf '%s' "$geo_json" | json_val "longitude")
            if is_coord "$c_lat" && is_coord "$c_lon"; then
                LAT="$c_lat"
                LON="$c_lon"
                place=$(printf '%s' "$geo_json" | json_val "name")
                admin1=$(printf '%s' "$geo_json" | json_val "admin1")
                cc=$(printf '%s' "$geo_json" | json_val "country_code")
                LOC_LABEL="${place:-$LOC_ARG}${admin1:+, $admin1}${cc:+ ($cc)}"
            fi
        fi
        if is_coord "$LAT" && is_coord "$LON"; then
            atomic_write "$GEO_CACHE" "${LAT}|${LON}|${LOC_LABEL}" || true
        fi
    fi
fi

# 3) Last resort: IP geolocation (with local IP geo cache for offline fallback)
IP_GEO_CACHE="$CACHE_DIR/weather_ip.cache"
if [ -z "$LAT" ] || [ -z "$LON" ]; then
    ip_json=$(fetch_url "https://ipinfo.io/json")
    ip_loc=$(printf '%s' "$ip_json" | json_val "loc")
    if [[ "$ip_loc" =~ ^-?[0-9]+(\.[0-9]+)?,-?[0-9]+(\.[0-9]+)?$ ]]; then
        LAT="${ip_loc%,*}"
        LON="${ip_loc#*,}"
        city=$(printf '%s' "$ip_json" | json_val "city")
        region=$(printf '%s' "$ip_json" | json_val "region")
        LOC_LABEL="${city:-IP}${region:+, $region}"
        atomic_write "$IP_GEO_CACHE" "${LAT}|${LON}|${LOC_LABEL}" || true
    elif [ -r "$IP_GEO_CACHE" ]; then
        IFS='|' read -r c_lat c_lon c_label < "$IP_GEO_CACHE" 2>/dev/null || true
        if is_coord "${c_lat:-}" && is_coord "${c_lon:-}"; then
            LAT="$c_lat"
            LON="$c_lon"
            LOC_LABEL="${c_label:-IP}"
        fi
    fi
fi

if ! is_coord "$LAT" || ! is_coord "$LON"; then
    echo "[b]Weather:[/b] Location unavailable"
    exit 0
fi

# Strip BBCode brackets and control characters from remote labels
LOC_LABEL=$(printf '%s' "$LOC_LABEL" | tr -d '[]' | tr -d '[:cntrl:]')

CACHE_KEY=$(printf '%s_%s_%s' "$LAT" "$LON" "$UNIT" | tr -cd '[:alnum:]_.-')
WEATHER_CACHE="$CACHE_DIR/weather_${CACHE_KEY}.cache"

url="https://api.open-meteo.com/v1/forecast?latitude=${LAT}&longitude=${LON}&current=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&temperature_unit=${UNIT}&timezone=auto&forecast_days=1"
w_json=$(fetch_url "$url")

if [ -n "$w_json" ] && printf '%s' "$w_json" | grep -q '"current"'; then
    flat_json=$(printf '%s' "$w_json" | tr '\r\n' '  ')
    cur_part=$(printf '%s' "$flat_json" | sed -n 's/.*"current"[[:space:]]*:[[:space:]]*{//p' | sed 's/}.*//')
    cur_temp=$(printf '%s' "$cur_part" | grep -oE '"temperature_2m"[[:space:]]*:[[:space:]]*-?[0-9]+(\.[0-9]+)?' | head -n 1 | sed 's/.*://; s/[[:space:]]//g')
    wcode=$(printf '%s' "$cur_part" | grep -oE '"weather_code"[[:space:]]*:[[:space:]]*[0-9]+' | head -n 1 | sed 's/.*://; s/[[:space:]]//g')
    tmax=$(printf '%s' "$flat_json" | grep -oE '"temperature_2m_max"[[:space:]]*:[[:space:]]*\[[[:space:]]*-?[0-9]+(\.[0-9]+)?' | head -n 1 | sed -E 's/.*\[[[:space:]]*//')
    tmin=$(printf '%s' "$flat_json" | grep -oE '"temperature_2m_min"[[:space:]]*:[[:space:]]*\[[[:space:]]*-?[0-9]+(\.[0-9]+)?' | head -n 1 | sed -E 's/.*\[[[:space:]]*//')

    case "${wcode:-?}" in
        0) cond="Clear" ;;
        1|2) cond="Partly Cloudy" ;;
        3) cond="Cloudy" ;;
        45|48) cond="Fog" ;;
        51|53|55|56|57) cond="Drizzle" ;;
        61|63|65|66|67) cond="Rain" ;;
        71|73|75|77) cond="Snow" ;;
        80|81|82) cond="Showers" ;;
        85|86) cond="Snow Showers" ;;
        95|96|99) cond="Thunderstorm" ;;
        *) cond="Code ${wcode:-?}" ;;
    esac

    if is_num "$cur_temp"; then
        cur_int=$(printf '%.0f' "$cur_temp")
        hi_int="?"
        lo_int="?"
        is_num "$tmax" && hi_int=$(printf '%.0f' "$tmax")
        is_num "$tmin" && lo_int=$(printf '%.0f' "$tmin")
        OUT="[b]Weather (${LOC_LABEL}):[/b] ${cur_int}${UNIT_SYM} ${cond} | H:${hi_int}${UNIT_SYM} L:${lo_int}${UNIT_SYM}"
        atomic_write "$WEATHER_CACHE" "$OUT" || true
        printf '%s\n' "$OUT"
        exit 0
    fi
fi

# Stale cache fallback if network failed
if [ -r "$WEATHER_CACHE" ]; then
    cat "$WEATHER_CACHE"
else
    echo "[b]Weather (${LOC_LABEL}):[/b] Unavailable"
fi
