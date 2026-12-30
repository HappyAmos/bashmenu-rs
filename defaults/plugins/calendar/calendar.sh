#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: calendar.sh
# DESCRIPTION: Displays a clean current-month calendar grid with today highlighted.
# USAGE:       calendar.sh [--start sun|mon] [--weeks true|false]
# OPTIONS:
#   --start sun|mon     First day of the week (default: sun)
#   --weeks true|false  Show ISO week numbers column (default: false)
# DEPENDENCIES:
#   date
# OPTIONAL:    python3, awk
# ==============================================================================

set -u

START_DAY="${BASHMENU_PLUGIN_START:-sun}"
SHOW_WEEKS="${BASHMENU_PLUGIN_WEEKS:-false}"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --start)
            if [[ $# -ge 2 && "${2}" != -* ]]; then
                START_DAY="$2"
                shift 2
            else
                shift
            fi
            ;;
        --start=*)
            START_DAY="${1#*=}"
            shift
            ;;
        --weeks)
            if [[ $# -ge 2 && "${2}" != -* ]]; then
                SHOW_WEEKS="$2"
                shift 2
            else
                shift
            fi
            ;;
        --weeks=*)
            SHOW_WEEKS="${1#*=}"
            shift
            ;;
        *)
            shift
            ;;
    esac
done

# Portable lowercase normalization (compatible with bash 3.2+)
START_DAY="$(printf '%s' "$START_DAY" | tr '[:upper:]' '[:lower:]')"
[[ "$START_DAY" != "mon" ]] && START_DAY="sun"

SHOW_WEEKS="$(printf '%s' "$SHOW_WEEKS" | tr '[:upper:]' '[:lower:]')"
if [[ "$SHOW_WEEKS" == "true" || "$SHOW_WEEKS" == "1" || "$SHOW_WEEKS" == "yes" ]]; then
    SHOW_WEEKS="true"
else
    SHOW_WEEKS="false"
fi

if command -v python3 >/dev/null 2>&1; then
    python3 - "$START_DAY" "$SHOW_WEEKS" <<'PY'
import calendar
import datetime
import sys

start_day = sys.argv[1]
show_weeks = sys.argv[2] == "true"

today = datetime.date.today()
first_weekday = calendar.MONDAY if start_day == "mon" else calendar.SUNDAY
cal = calendar.Calendar(firstweekday=first_weekday)

month_title = today.strftime("%B %Y")
grid_width = 24 if show_weeks else 20
pad_left = max(0, (grid_width - len(month_title)) // 2)
pad_right = max(0, grid_width - len(month_title) - pad_left)
print(f"{' ' * pad_left}[b]{month_title}[/b]{' ' * pad_right}")

if start_day == "mon":
    headers = "Mo Tu We Th Fr Sa Su"
else:
    headers = "Su Mo Tu We Th Fr Sa"

if show_weeks:
    print(f"[dim]Wk  {headers}[/dim]")
else:
    print(f"[dim]{headers}[/dim]")

for week in cal.monthdatescalendar(today.year, today.month):
    # ISO-8601 week number is always defined by the row's Thursday (weekday() == 3)
    ref_day = next(d for d in week if d.weekday() == 3)
    iso_wk = ref_day.isocalendar()[1]
    cells = []
    for d in week:
        if d.month != today.month:
            cells.append(f"[dim]{d.day:2d}[/dim]")
        elif d == today:
            cells.append(f"[b][cyan]{d.day:2d}[/cyan][/b]")
        else:
            cells.append(f"{d.day:2d}")
    row = " ".join(cells)
    if show_weeks:
        print(f"[dim]{iso_wk:2d}[/dim]  {row}")
    else:
        print(row)
PY
else
    # Portable bash + POSIX date + awk fallback (no cal/ncal/python3/GNU date -d required)
    DATE_OUT="$(date '+%Y %m %d %B' 2>/dev/null)" || exit 0
    read -r YEAR MONTH DAY MONTH_NAME <<< "$DATE_OUT"
    if [[ ! "$YEAR" =~ ^[0-9]{4}$ || ! "$MONTH" =~ ^[0-9]{2}$ || ! "$DAY" =~ ^[0-9]{2}$ ]]; then
        exit 0
    fi
    CAL_MONTH_NAME="$MONTH_NAME" awk \
        -v year="$((10#$YEAR))" \
        -v month="$((10#$MONTH))" \
        -v today="$((10#$DAY))" \
        -v start="$START_DAY" \
        -v show_weeks="$SHOW_WEEKS" '
    function is_leap(y) {
        return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
    }
    function dim_of(y, m) {
        if (m == 2) return is_leap(y) ? 29 : 28
        if (m == 4 || m == 6 || m == 9 || m == 11) return 30
        return 31
    }
    # Sakamoto algorithm: returns 0 = Sunday .. 6 = Saturday
    function dow_sun0(y, m, d,    t, yy) {
        split("0 3 2 5 0 3 5 1 4 6 2 4", t, " ")
        yy = (m < 3) ? y - 1 : y
        return (yy + int(yy/4) - int(yy/100) + int(yy/400) + t[m] + d) % 7
    }
    # Day of year (1..366)
    function doy_of(y, m, d,    i, total) {
        total = d
        for (i = 1; i < m; i++) total += dim_of(y, i)
        return total
    }
    # Shifts (y, m, d) by delta days (-7..+7) and computes ISO-8601 week number
    function iso_week_for_day(y, m, d, delta,    ny, nm, nd, dow_mon, th_y, th_m, th_d, jday) {
        ny = y; nm = m; nd = d + delta
        while (nd < 1) {
            nm--
            if (nm < 1) { nm = 12; ny-- }
            nd += dim_of(ny, nm)
        }
        while (nd > dim_of(ny, nm)) {
            nd -= dim_of(ny, nm)
            nm++
            if (nm > 12) { nm = 1; ny++ }
        }
        # ISO weekday: Mon=1 .. Sun=7; shift to Thursday (4) of that ISO week
        dow_mon = (dow_sun0(ny, nm, nd) + 6) % 7 + 1
        th_y = ny; th_m = nm; th_d = nd + (4 - dow_mon)
        while (th_d < 1) {
            th_m--
            if (th_m < 1) { th_m = 12; th_y-- }
            th_d += dim_of(th_y, th_m)
        }
        while (th_d > dim_of(th_y, th_m)) {
            th_d -= dim_of(th_y, th_m)
            th_m++
            if (th_m > 12) { th_m = 1; th_y++ }
        }
        jday = doy_of(th_y, th_m, th_d)
        return int((jday - 1) / 7) + 1
    }
    BEGIN {
        mname = ENVIRON["CAL_MONTH_NAME"]
        dim = dim_of(year, month)
        prev_y = (month == 1) ? year - 1 : year
        prev_m = (month == 1) ? 12 : month - 1
        prev_dim = dim_of(prev_y, prev_m)
        fdow = dow_sun0(year, month, 1)

        title = mname " " year
        grid_w = (show_weeks == "true") ? 24 : 20
        pad = int((grid_w - length(title)) / 2)
        if (pad < 0) pad = 0
        pad_r = grid_w - length(title) - pad
        if (pad_r < 0) pad_r = 0
        printf "%*s[b]%s[/b]%*s\n", pad, "", title, pad_r, ""

        if (start == "mon") {
            hdr = "Mo Tu We Th Fr Sa Su"
            offset = (fdow + 6) % 7
            thurs_col = 3
        } else {
            hdr = "Su Mo Tu We Th Fr Sa"
            offset = fdow
            thurs_col = 4
        }

        if (show_weeks == "true") {
            print "[dim]Wk  " hdr "[/dim]"
        } else {
            print "[dim]" hdr "[/dim]"
        }

        # Render full 7-column rows covering all days of the month
        total_slots = offset + dim
        rows = int((total_slots + 6) / 7)
        for (r = 0; r < rows; r++) {
            line = ""
            # Day offset relative to the 1st of the month for Thursday of this row
            thurs_day_num = r * 7 + thurs_col - offset + 1
            for (c = 0; c < 7; c++) {
                d = r * 7 + c - offset + 1
                if (d < 1) {
                    cell = sprintf("[dim]%2d[/dim]", prev_dim + d)
                } else if (d > dim) {
                    cell = sprintf("[dim]%2d[/dim]", d - dim)
                } else if (d == today) {
                    cell = sprintf("[b][cyan]%2d[/cyan][/b]", d)
                } else {
                    cell = sprintf("%2d", d)
                }
                line = line (c > 0 ? " " : "") cell
            }
            if (show_weeks == "true") {
                wk = iso_week_for_day(year, month, 1, thurs_day_num - 1)
                printf "[dim]%2d[/dim]  %s\n", wk, line
            } else {
                print line
            }
        }
    }'
fi
