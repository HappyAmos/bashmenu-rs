#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: calendar.sh
# DESCRIPTION: Displays a clean monthly calendar grid with today (or target date)
#              highlighted. Supports month offsets (+/-N months) and explicit
#              dates in US (MM-DD-YYYY / MM/DD/YYYY), EU/UK (DD-MM-YYYY /
#              DD/MM/YYYY), or ISO (YYYY-MM-DD) formats.
# USAGE:       calendar.sh [--start sun|mon] [--weeks true|false]
#                          [--offset +-N] [--date DATE]
#                          [--date-format us|eu|iso]
# OPTIONS:
#   --start sun|mon         First day of the week (default: sun)
#   --weeks true|false      Show ISO week numbers column (default: false)
#   --offset +-N            Shift displayed month by N months (e.g. -2, +1; default: 0)
#   --date DATE             Display month containing DATE (US: MM-DD-YYYY or MM/DD/YYYY,
#                           EU/UK: DD-MM-YYYY or DD/MM/YYYY, ISO: YYYY-MM-DD)
#   --date-format us|eu|iso Interpretation of ambiguous numeric dates (default: us)
# DEPENDENCIES:
#   date
# OPTIONAL:    python3, awk
# ==============================================================================

set -u

START_DAY="${BASHMENU_PLUGIN_START:-sun}"
SHOW_WEEKS="${BASHMENU_PLUGIN_WEEKS:-false}"
MONTH_OFFSET="${BASHMENU_PLUGIN_OFFSET:-0}"
TARGET_DATE="${BASHMENU_PLUGIN_DATE:-}"
DATE_FORMAT="${BASHMENU_PLUGIN_DATE_FORMAT:-us}"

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
        --offset)
            if [[ $# -ge 2 && "${2}" =~ ^[+-]?[0-9]+$ ]]; then
                MONTH_OFFSET="$2"
                shift 2
            else
                shift
            fi
            ;;
        --offset=*)
            MONTH_OFFSET="${1#*=}"
            shift
            ;;
        --date)
            if [[ $# -ge 2 && "${2}" != --* ]]; then
                TARGET_DATE="$2"
                shift 2
            else
                shift
            fi
            ;;
        --date=*)
            TARGET_DATE="${1#*=}"
            shift
            ;;
        --date-format)
            if [[ $# -ge 2 && "${2}" != -* ]]; then
                DATE_FORMAT="$2"
                shift 2
            else
                shift
            fi
            ;;
        --date-format=*)
            DATE_FORMAT="${1#*=}"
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

DATE_FORMAT="$(printf '%s' "$DATE_FORMAT" | tr '[:upper:]' '[:lower:]')"
case "$DATE_FORMAT" in
    eu|uk|dmy) DATE_FORMAT="eu" ;;
    iso|ymd)   DATE_FORMAT="iso" ;;
    *)         DATE_FORMAT="us" ;;
esac

# Sanitize signed integer month offset (default 0, clamped to +/-1200 months)
MONTH_OFFSET="${MONTH_OFFSET#"${MONTH_OFFSET%%[![:space:]]*}"}"
MONTH_OFFSET="${MONTH_OFFSET%"${MONTH_OFFSET##*[![:space:]]}"}"
if [[ ! "$MONTH_OFFSET" =~ ^[+-]?[0-9]{1,5}$ ]]; then
    MONTH_OFFSET=0
else
    off_sign=1
    off_digits="$MONTH_OFFSET"
    case "$off_digits" in
        -*) off_sign=-1; off_digits="${off_digits#-}" ;;
        +*) off_digits="${off_digits#+}" ;;
    esac
    MONTH_OFFSET=$(( off_sign * 10#$off_digits ))
    if [ "$MONTH_OFFSET" -gt 1200 ]; then MONTH_OFFSET=1200; fi
    if [ "$MONTH_OFFSET" -lt -1200 ]; then MONTH_OFFSET=-1200; fi
fi

TARGET_DATE="${TARGET_DATE#"${TARGET_DATE%%[![:space:]]*}"}"
TARGET_DATE="${TARGET_DATE%"${TARGET_DATE##*[![:space:]]}"}"

if command -v python3 >/dev/null 2>&1; then
    python3 - "$START_DAY" "$SHOW_WEEKS" "$MONTH_OFFSET" "$TARGET_DATE" "$DATE_FORMAT" <<'PY'
import calendar
import datetime
import re
import sys

start_day = sys.argv[1]
show_weeks = sys.argv[2] == "true"
month_offset = int(sys.argv[3])
target_date_str = sys.argv[4].strip()
date_format = sys.argv[5]

today = datetime.date.today()
highlight_date = today

if target_date_str:
    m_iso = re.fullmatch(r"(\d{4})[-/](\d{1,2})[-/](\d{1,2})", target_date_str)
    m_num = re.fullmatch(r"(\d{1,2})[-/](\d{1,2})[-/](\d{4})", target_date_str)
    try:
        if m_iso:
            y, mo, d = int(m_iso.group(1)), int(m_iso.group(2)), int(m_iso.group(3))
        elif m_num and date_format != "iso":
            a, b, y = int(m_num.group(1)), int(m_num.group(2)), int(m_num.group(3))
            if date_format == "eu":
                d, mo = a, b
            else:
                mo, d = a, b
        else:
            raise ValueError("unrecognized format")
        anchor = datetime.date(y, mo, d)
        highlight_date = anchor
    except ValueError:
        safe = target_date_str.replace("[", "\\[")
        print(f"[dim]Invalid date: {safe}[/dim]")
        sys.exit(0)
else:
    anchor = today

total_months = (anchor.year * 12 + (anchor.month - 1)) + month_offset
disp_year, disp_month0 = divmod(total_months, 12)
disp_month = disp_month0 + 1
if disp_year < 2 or disp_year > 9998:
    print("[dim]Date out of range[/dim]")
    sys.exit(0)

if month_offset != 0 and target_date_str:
    highlight_date = today

first_weekday = calendar.MONDAY if start_day == "mon" else calendar.SUNDAY
cal = calendar.Calendar(firstweekday=first_weekday)

month_title = datetime.date(disp_year, disp_month, 1).strftime("%B %Y")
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

for week in cal.monthdatescalendar(disp_year, disp_month):
    # ISO-8601 week number is always defined by the row's Thursday (weekday() == 3)
    ref_day = next(d for d in week if d.weekday() == 3)
    iso_wk = ref_day.isocalendar()[1]
    cells = []
    for d in week:
        if d.month != disp_month:
            cells.append(f"[dim]{d.day:2d}[/dim]")
        elif d == highlight_date:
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
    DATE_OUT="$(date '+%Y %m %d' 2>/dev/null)" || exit 0
    read -r YEAR MONTH DAY <<< "$DATE_OUT"
    if [[ ! "$YEAR" =~ ^[0-9]{4}$ || ! "$MONTH" =~ ^[0-9]{2}$ || ! "$DAY" =~ ^[0-9]{2}$ ]]; then
        exit 0
    fi
    CAL_TARGET_DATE="$TARGET_DATE" awk \
        -v cur_year="$((10#$YEAR))" \
        -v cur_month="$((10#$MONTH))" \
        -v cur_day="$((10#$DAY))" \
        -v start="$START_DAY" \
        -v show_weeks="$SHOW_WEEKS" \
        -v month_offset="$MONTH_OFFSET" \
        -v date_format="$DATE_FORMAT" '
    function is_leap(y) {
        return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
    }
    function dim_of(y, m) {
        if (m == 2) return is_leap(y) ? 29 : 28
        if (m == 4 || m == 6 || m == 9 || m == 11) return 30
        return 31
    }
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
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
        split("January February March April May June July August September October November December", mnames, " ")
        tstr = ENVIRON["CAL_TARGET_DATE"]
        anchor_y = cur_year; anchor_m = cur_month; anchor_d = cur_day
        hi_y = cur_year; hi_m = cur_month; hi_d = cur_day

        if (tstr != "") {
            nparts = split(tstr, parts, /[-\/]/)
            valid = 0
            if (nparts == 3 && parts[1] ~ /^[0-9]+$/ && parts[2] ~ /^[0-9]+$/ && parts[3] ~ /^[0-9]+$/) {
                if (length(parts[1]) == 4 && length(parts[2]) <= 2 && length(parts[3]) <= 2) {
                    py = parts[1] + 0; pm = parts[2] + 0; pd = parts[3] + 0
                    valid = 1
                } else if (date_format != "iso" && length(parts[3]) == 4 && length(parts[1]) <= 2 && length(parts[2]) <= 2) {
                    py = parts[3] + 0
                    if (date_format == "eu") {
                        pd = parts[1] + 0; pm = parts[2] + 0
                    } else {
                        pm = parts[1] + 0; pd = parts[2] + 0
                    }
                    valid = 1
                }
            }
            if (!valid || py < 1 || py > 9999 || pm < 1 || pm > 12 || pd < 1 || pd > dim_of(py, pm)) {
                printf "[dim]Invalid date: %s[/dim]\n", escape_bb(tstr)
                exit 0
            }
            anchor_y = py; anchor_m = pm; anchor_d = pd
            if (month_offset == 0) {
                hi_y = py; hi_m = pm; hi_d = pd
            }
        }

        total_m = (anchor_y * 12 + (anchor_m - 1)) + month_offset
        if (total_m < 12) {
            print "[dim]Date out of range[/dim]"
            exit 0
        }
        year = int(total_m / 12)
        month = (total_m % 12) + 1
        if (year < 2 || year > 9998) {
            print "[dim]Date out of range[/dim]"
            exit 0
        }

        mname = mnames[month]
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
                } else if (year == hi_y && month == hi_m && d == hi_d) {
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
