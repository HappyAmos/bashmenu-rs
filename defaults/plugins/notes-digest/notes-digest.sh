#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: notes-digest.sh
# DESCRIPTION: Displays note titles from a folder-based BashMenu Markdown
#              notebook (notebooks/Notes/*.md), or pending checklist items when
#              a specific --note is selected.
#              Pure POSIX awk (zero external dependencies).
#
# MODES:
#   Default (--note empty):
#     Lists note titles from the notebook directory (up to --limit).
#     - Any note whose title begins with '#' is pinned to the top.
#     - Both pinned and unpinned groups are sorted by --sort:
#         * alpha (default): case-insensitive ASCII Aa-Zz, 0-9, then symbols.
#         * created / modified: newest UTC ISO-8601 timestamp first; notes
#           without that timestamp sort after timestamped notes (alpha).
#   Pinned single-note (--note NAME):
#     Scans the matching note's content for '- [ ]' / '- [x]' (or '* [ ]' / '* [x]')
#     checklist items outside fenced code blocks.
#
# USAGE:
#   notes-digest.sh [--file PATH] [--note NAME] [--limit N]
#                   [--sort alpha|created|modified]
#
# ENV VARS (CLI flag > BASHMENU_PLUGIN_* > BASHMENU_NOTES_DIGEST_* > default;
#           empty CLI flags fall through to env vars intentionally):
#   BASHMENU_PLUGIN_FILE  / BASHMENU_NOTES_DIGEST_FILE  (default: <active notebooks dir>/Notes)
#   BASHMENU_PLUGIN_NOTE  / BASHMENU_NOTES_DIGEST_NOTE  (default: "")
#   BASHMENU_PLUGIN_LIMIT / BASHMENU_NOTES_DIGEST_LIMIT (default: 4)
#   BASHMENU_PLUGIN_SORT  / BASHMENU_NOTES_DIGEST_SORT  (default: alpha)
#
# DEPENDENCIES: none
# ==============================================================================

set -u

CLI_FILE=""
CLI_NOTE=""
CLI_LIMIT=""
CLI_SORT=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --file)
            [ "$#" -ge 2 ] || { printf 'Missing value for %s\n' "$1" >&2; exit 2; }
            shift; CLI_FILE="$1"
            ;;
        --file=*) CLI_FILE="${1#*=}" ;;
        --note)
            [ "$#" -ge 2 ] || { printf 'Missing value for %s\n' "$1" >&2; exit 2; }
            shift; CLI_NOTE="$1"
            ;;
        --note=*) CLI_NOTE="${1#*=}" ;;
        --limit)
            [ "$#" -ge 2 ] || { printf 'Missing value for %s\n' "$1" >&2; exit 2; }
            shift; CLI_LIMIT="$1"
            ;;
        --limit=*) CLI_LIMIT="${1#*=}" ;;
        --sort)
            [ "$#" -ge 2 ] || { printf 'Missing value for %s\n' "$1" >&2; exit 2; }
            shift; CLI_SORT="$1"
            ;;
        --sort=*) CLI_SORT="${1#*=}" ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--file PATH] [--note NAME] [--limit N] [--sort alpha|created|modified]"
            exit 0
            ;;
        *)
            printf 'Unknown option: %s\n' "$1" >&2
            exit 2
            ;;
    esac
    shift
done

NOTES_DIR="${CLI_FILE:-${BASHMENU_PLUGIN_FILE:-${BASHMENU_NOTES_DIGEST_FILE:-}}}"
if [ -z "$NOTES_DIR" ]; then
    if [ -n "${BASHMENU_REPO_DIR:-}" ]; then
        NOTES_DIR="$BASHMENU_REPO_DIR/defaults/notebooks/Notes"
    elif [ -n "${BASHMENU_LOCAL_DIR:-}" ]; then
        NOTES_DIR="$BASHMENU_LOCAL_DIR/notebooks/Notes"
    else
        XDG_BASE="${XDG_CONFIG_HOME:-$HOME/.config}"
        NOTES_DIR="$XDG_BASE/bashmenu/notebooks/Notes"
    fi
fi
# shellcheck disable=SC2088
case "$NOTES_DIR" in
    "~/"*) NOTES_DIR="$HOME/${NOTES_DIR#~/}" ;;
esac

NOTE_NAME="${CLI_NOTE:-${BASHMENU_PLUGIN_NOTE:-${BASHMENU_NOTES_DIGEST_NOTE:-}}}"

LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_NOTES_DIGEST_LIMIT:-4}}}"
if ! [[ "$LIMIT" =~ ^[0-9]{1,6}$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=4
fi

SORT_MODE="${CLI_SORT:-${BASHMENU_PLUGIN_SORT:-${BASHMENU_NOTES_DIGEST_SORT:-alpha}}}"
case "$SORT_MODE" in
    [Aa][Ll][Pp][Hh][Aa]) SORT_MODE="alpha" ;;
    [Cc][Rr][Ee][Aa][Tt][Ee][Dd]) SORT_MODE="created" ;;
    [Mm][Oo][Dd][Ii][Ff][Ii][Ee][Dd]) SORT_MODE="modified" ;;
    *) SORT_MODE="alpha" ;;
esac

if [ ! -d "$NOTES_DIR" ] || [ ! -r "$NOTES_DIR" ]; then
    echo "[b]Notes:[/b] [dim](no notebook found)[/dim]"
    exit 0
fi

# Recursively collect visible *.md files case-insensitively without duplicates,
# skipping hidden dot-entries, reserved attachments/ folders, and directory symlinks.
MD_FILES=()
collect_md_files() {
    local dir="$1"
    local f base
    for f in "$dir"/*; do
        [ -e "$f" ] || continue
        base=$(basename -- "$f")
        case "$base" in
            .*) continue ;;
        esac
        if [ -d "$f" ]; then
            [ -L "$f" ] && continue
            case "$base" in
                [Aa][Tt][Tt][Aa][Cc][Hh][Mm][Ee][Nn][Tt][Ss]) continue ;;
            esac
            [ -r "$f" ] && [ -x "$f" ] && collect_md_files "$f"
            continue
        fi
        case "$base" in
            *.[Mm][Dd]) ;;
            *) continue ;;
        esac
        if [ ! -f "$f" ] || [ ! -r "$f" ]; then
            continue
        fi
        case "$f" in
            /*) MD_FILES+=("$f") ;;
            -*|*=*) MD_FILES+=("./$f") ;;
            *) MD_FILES+=("$f") ;;
        esac
    done
}
shopt -s nullglob
collect_md_files "$NOTES_DIR"
shopt -u nullglob

if [ "${#MD_FILES[@]}" -eq 0 ]; then
    if [ -n "$NOTE_NAME" ]; then
        echo "[b]Notes:[/b] [dim]${NOTE_NAME} not found[/dim]"
    else
        echo "[b]Notes:[/b] [dim](no notes)[/dim]"
    fi
    exit 0
fi

TARGET_NOTE="$NOTE_NAME" awk -v limit="$LIMIT" -v sort_mode="$SORT_MODE" '
    BEGIN {
        target = ENVIRON["TARGET_NOTE"]
        # Detect byte-oriented awk (mawk / LC_ALL=C) vs char-oriented awk (gawk UTF-8)
        is_byte_awk = (length("…") == 3)
        if (is_byte_awk) {
            for (i = 128; i < 256; i++) {
                ord[sprintf("%c", i)] = i
            }
        }
        cur_note = 0
        in_fm = 0
        fm_buf_cnt = 0
        in_fence = ""
    }

    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }

    function utf8_truncate(s, max_chars, pos, slen, chars, c, b, step, cut_end) {
        if (!is_byte_awk) {
            if (length(s) > max_chars) {
                return substr(s, 1, max_chars - 1) "…"
            }
            return s
        }
        slen = length(s)
        pos = 1
        chars = 0
        cut_end = 0
        while (pos <= slen) {
            c = substr(s, pos, 1)
            if (c in ord) {
                b = ord[c]
                if (b >= 240 && b <= 247) step = 4
                else if (b >= 224 && b <= 239) step = 3
                else if (b >= 192 && b <= 223) step = 2
                else step = 1
            } else {
                step = 1
            }
            chars++
            if (chars == max_chars - 1) {
                cut_end = pos + step - 1
            }
            if (chars > max_chars) {
                return substr(s, 1, cut_end) "…"
            }
            pos += step
        }
        return s
    }

    function strip_quotes(s, sq, out, i, c, nxt, trail) {
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", s)
        sq = sprintf("%c", 39)
        if (substr(s, 1, 1) == "\"") {
            out = ""
            for (i = 2; i <= length(s); i++) {
                c = substr(s, i, 1)
                if (c == "\\" && i < length(s)) {
                    nxt = substr(s, i + 1, 1)
                    if (nxt == "\"" || nxt == "\\") {
                        out = out nxt
                        i++
                        continue
                    }
                }
                if (c == "\"") {
                    trail = substr(s, i + 1)
                    if (trail ~ /^[[:space:]]*(#.*)?$/) {
                        return out
                    }
                }
                out = out c
            }
        } else if (substr(s, 1, 1) == sq) {
            out = ""
            for (i = 2; i <= length(s); i++) {
                c = substr(s, i, 1)
                if (c == sq) {
                    if (substr(s, i + 1, 1) == sq) {
                        out = out sq
                        i++
                        continue
                    }
                    trail = substr(s, i + 1)
                    if (trail ~ /^[[:space:]]*(#.*)?$/) {
                        return out
                    }
                }
                out = out c
            }
        }
        sub(/[[:space:]]+#.*$/, "", s)
        gsub(/[[:space:]]+$/, "", s)
        return s
    }

    function alpha_key(s, low, out, i, c) {
        low = tolower(s)
        out = ""
        for (i = 1; i <= length(low); i++) {
            c = substr(low, i, 1)
            if (c >= "a" && c <= "z") out = out "1" c
            else if (c >= "0" && c <= "9") out = out "2" c
            else out = out "3" c
        }
        return out
    }

    # Normalize UTC ISO-8601 timestamps so fractional seconds sort accurately
    function norm_ts(ts, base, frac, dot) {
        if (ts == "") return ""
        sub(/([Zz]|\+00:00)$/, "", ts)
        dot = index(ts, ".")
        if (dot > 0) {
            base = substr(ts, 1, dot - 1)
            frac = substr(ts, dot + 1)
        } else {
            base = ts
            frac = ""
        }
        while (length(frac) < 9) frac = frac "0"
        return base "." substr(frac, 1, 9)
    }

    function is_yaml_null(v, low) {
        low = tolower(v)
        return (low == "" || low == "null" || low == "~")
    }

    function file_stem(path, base) {
        base = path
        sub(/^.*\//, "", base)
        sub(/\.[Mm][Dd]$/, "", base)
        return base
    }

    # Scan a body line for first # Heading fallback and checklist items, skipping code fences
    function scan_body_line(idx, line, trimmed, h, item, cnt) {
        trimmed = line
        sub(/^[[:space:]]+/, "", trimmed)
        if (in_fence != "") {
            if ((in_fence == "`" && trimmed ~ /^```/) || (in_fence == "~" && trimmed ~ /^~~~/)) {
                in_fence = ""
            }
            return
        }
        if (trimmed ~ /^```/) { in_fence = "`"; return }
        if (trimmed ~ /^~~~/) { in_fence = "~"; return }

        if (note_h1[idx] == "" && trimmed ~ /^#[[:space:]]+/) {
            h = trimmed
            sub(/^#[[:space:]]+/, "", h)
            sub(/[[:space:]]+#+[[:space:]]*$/, "", h)
            sub(/[[:space:]]+$/, "", h)
            if (h != "") note_h1[idx] = h
        }

        if (target != "") {
            if (trimmed ~ /^[-*][[:space:]]+\[[xX]\][[:space:]]+/) {
                note_total[idx]++
                note_done[idx]++
            } else if (trimmed ~ /^[-*][[:space:]]+\[[[:space:]]\][[:space:]]+/) {
                note_total[idx]++
                item = trimmed
                sub(/^[-*][[:space:]]+\[[[:space:]]\][[:space:]]+/, "", item)
                gsub(/\*\*/, "", item)
                gsub(/`/, "", item)
                cnt = ++note_todo_cnt[idx]
                note_todo[idx, cnt] = item
            }
        }
    }

    function finalize_note(idx, hdr, disp, k) {
        if (idx <= 0) return
        # If opening "---" was never closed, treat buffered lines as plain Markdown body
        if (in_fm) {
            note_title[idx] = ""
            note_created[idx] = ""
            note_modified[idx] = ""
            note_deleted[idx] = ""
            in_fm = 0
            in_fence = ""
            for (k = 1; k <= fm_buf_cnt; k++) {
                scan_body_line(idx, fm_buf[k])
            }
            fm_buf_cnt = 0
        }
        if (!is_yaml_null(note_deleted[idx])) return
        hdr = note_title[idx]
        if (hdr == "") hdr = note_h1[idx]
        if (hdr == "") hdr = note_stem[idx]
        note_raw_title[idx] = hdr
        if (substr(hdr, 1, 1) == "#") {
            note_pinned[idx] = 1
            disp = substr(hdr, 2)
            sub(/^[[:space:]]+/, "", disp)
            if (disp == "") disp = "#"
        } else {
            note_pinned[idx] = 0
            disp = hdr
        }
        note_disp[idx] = disp
        note_akey[idx] = alpha_key(disp)
        note_live[idx] = 1
    }

    function comes_before(a, b, ta, tb) {
        if (note_pinned[a] != note_pinned[b]) {
            return note_pinned[a] > note_pinned[b]
        }
        if (sort_mode == "created" || sort_mode == "modified") {
            ta = (sort_mode == "created") ? note_created[a] : note_modified[a]
            tb = (sort_mode == "created") ? note_created[b] : note_modified[b]
            if (ta != "" && tb == "") return 1
            if (ta == "" && tb != "") return 0
            if (ta != tb) return ta > tb
        }
        if (note_akey[a] != note_akey[b]) {
            return note_akey[a] < note_akey[b]
        }
        if (note_disp[a] != note_disp[b]) {
            return note_disp[a] < note_disp[b]
        }
        return a < b
    }

    FNR == 1 {
        if (cur_note > 0) finalize_note(cur_note)
        cur_note++
        note_stem[cur_note] = file_stem(FILENAME)
        note_title[cur_note] = ""
        note_h1[cur_note] = ""
        note_created[cur_note] = ""
        note_modified[cur_note] = ""
        note_deleted[cur_note] = ""
        note_live[cur_note] = 0
        note_total[cur_note] = 0
        note_done[cur_note] = 0
        note_todo_cnt[cur_note] = 0
        in_fm = 0
        fm_buf_cnt = 0
        in_fence = ""
        sub(/\r$/, "")
        # Strip optional UTF-8 BOM on line 1
        sub(/^\xef\xbb\xbf/, "")
        if ($0 ~ /^---[[:space:]]*$/) {
            in_fm = 1
            next
        }
    }

    {
        sub(/\r$/, "")
        if (in_fm) {
            if ($0 ~ /^(---|\.\.\.)[[:space:]]*$/) {
                in_fm = 0
                fm_buf_cnt = 0
                next
            }
            fm_buf[++fm_buf_cnt] = $0
            if ($0 ~ /^title[[:space:]]*:/) {
                val = $0
                sub(/^title[[:space:]]*:[[:space:]]*/, "", val)
                note_title[cur_note] = strip_quotes(val)
            } else if ($0 ~ /^created[[:space:]]*:/) {
                val = $0
                sub(/^created[[:space:]]*:[[:space:]]*/, "", val)
                note_created[cur_note] = norm_ts(strip_quotes(val))
            } else if ($0 ~ /^modified[[:space:]]*:/) {
                val = $0
                sub(/^modified[[:space:]]*:[[:space:]]*/, "", val)
                note_modified[cur_note] = norm_ts(strip_quotes(val))
            } else if ($0 ~ /^deleted_at[[:space:]]*:/) {
                val = $0
                sub(/^deleted_at[[:space:]]*:[[:space:]]*/, "", val)
                note_deleted[cur_note] = strip_quotes(val)
            }
            next
        }

        scan_body_line(cur_note, $0)
    }

    END {
        if (cur_note > 0) finalize_note(cur_note)

        if (target != "") {
            found = 0
            for (i = 1; i <= cur_note; i++) {
                if (!note_live[i]) continue
                if (note_raw_title[i] == target || note_disp[i] == target) {
                    found = i
                    break
                }
            }
            if (!found) {
                printf "[b]Notes:[/b] [dim]%s not found[/dim]\n", escape_bb(target)
                exit
            }
            total = note_total[found]
            done = note_done[found]
            pending = total - done
            pct = (total > 0) ? int((done * 100) / total) : 0
            printf "[b]%s[/b]  [green]%d/%d[/green] [dim](%d%%)[/dim]\n", escape_bb(note_disp[found]), done, total, pct
            if (pending == 0) {
                print "[green]✓ All items complete![/green]"
                exit
            }
            shown = 0
            for (k = 1; k <= note_todo_cnt[found] && shown < limit; k++) {
                line = utf8_truncate(note_todo[found, k], 52)
                printf "[yellow]☐[/yellow] %s\n", escape_bb(line)
                shown++
            }
            if (pending > shown) {
                printf "[dim]+%d more pending[/dim]\n", pending - shown
            }
            exit
        }

        n = 0
        for (i = 1; i <= cur_note; i++) {
            if (!note_live[i]) continue
            order[++n] = i
        }
        if (n == 0) {
            print "[b]Notes:[/b] [dim](no notes)[/dim]"
            exit
        }
        for (i = 2; i <= n; i++) {
            key = order[i]
            j = i - 1
            while (j >= 1 && comes_before(key, order[j])) {
                order[j + 1] = order[j]
                j--
            }
            order[j + 1] = key
        }

        printf "[b]Notes[/b] [dim](%d)[/dim]\n", n
        shown = (n < limit) ? n : limit
        for (i = 1; i <= shown; i++) {
            idx = order[i]
            disp = utf8_truncate(note_disp[idx], 48)
            if (note_pinned[idx]) {
                printf "[yellow]★[/yellow] %s\n", escape_bb(disp)
            } else {
                printf "[dim]•[/dim] %s\n", escape_bb(disp)
            }
        }
        if (n > shown) {
            printf "[dim]+%d more[/dim]\n", n - shown
        }
    }
' "${MD_FILES[@]}"
