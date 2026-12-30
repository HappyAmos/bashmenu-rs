#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: notes-digest.sh
# DESCRIPTION: Displays note titles from BashMenu's notes.yml, or pending
#              checklist items when a specific --note is selected.
#              Pure POSIX awk (zero external dependencies).
#
# MODES:
#   Default (--note empty):
#     Lists note titles from notes.yml (up to --limit).
#     - Any note whose title begins with '#' is pinned to the top.
#     - Both pinned and unpinned groups are sorted by --sort:
#         * alpha (default): case-insensitive ASCII Aa-Zz, 0-9, then symbols.
#         * created / modified: newest UTC ISO-8601 timestamp first; notes
#           without that timestamp sort after timestamped notes (alpha).
#   Pinned single-note (--note NAME):
#     Scans the matching note's content for '- [ ]' / '- [x]' checklist items.
#
# USAGE:
#   notes-digest.sh [--file PATH] [--note NAME] [--limit N]
#                   [--sort alpha|created|modified]
#
# ENV VARS (CLI flag > BASHMENU_PLUGIN_* > BASHMENU_NOTES_DIGEST_* > default;
#           empty CLI flags fall through to env vars intentionally):
#   BASHMENU_PLUGIN_FILE  / BASHMENU_NOTES_DIGEST_FILE  (default: ~/.config/bashmenu/notebooks/notes.yml)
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

# Parse CLI flags (supports both --flag val and --flag=val forms)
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

# Resolve file path (expanding leading ~/ when configured)
NOTES_FILE="${CLI_FILE:-${BASHMENU_PLUGIN_FILE:-${BASHMENU_NOTES_DIGEST_FILE:-}}}"
if [ -z "$NOTES_FILE" ]; then
    NOTES_FILE="$HOME/.config/bashmenu/notebooks/notes.yml"
fi
case "$NOTES_FILE" in
    "~/"*) NOTES_FILE="$HOME/${NOTES_FILE#~/}" ;;
esac

# Resolve optional single-note override (empty = title-list mode)
NOTE_NAME="${CLI_NOTE:-${BASHMENU_PLUGIN_NOTE:-${BASHMENU_NOTES_DIGEST_NOTE:-}}}"

# Resolve and validate display limit (guard against integer overflow)
LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_NOTES_DIGEST_LIMIT:-4}}}"
if ! [[ "$LIMIT" =~ ^[0-9]{1,6}$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=4
fi

# Resolve and validate sort mode (case-insensitive, portable across Bash 3.2+)
SORT_MODE="${CLI_SORT:-${BASHMENU_PLUGIN_SORT:-${BASHMENU_NOTES_DIGEST_SORT:-alpha}}}"
case "$SORT_MODE" in
    [Aa][Ll][Pp][Hh][Aa]) SORT_MODE="alpha" ;;
    [Cc][Rr][Ee][Aa][Tt][Ee][Dd]) SORT_MODE="created" ;;
    [Mm][Oo][Dd][Ii][Ff][Ii][Ee][Dd]) SORT_MODE="modified" ;;
    *) SORT_MODE="alpha" ;;
esac

if [ ! -f "$NOTES_FILE" ] || [ ! -r "$NOTES_FILE" ]; then
    echo "[b]Notes:[/b] [dim](no notes.yml found)[/dim]"
    exit 0
fi

# Prevent awk from misinterpreting relative filenames starting with '-' or containing '='
case "$NOTES_FILE" in
    /*) ;;
    -*|*=*) NOTES_FILE="./$NOTES_FILE" ;;
esac

# Pass NOTE_NAME via environment (not -v) so backslashes in titles are never mangled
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
        in_notes = 0
        notes_indent = -1
        note_indent = -1
        in_note = 0
        in_item = 0
        in_content = 0
        content_indent = -1
        cur_note = 0
    }

    # Count leading spaces on a line
    function leading_spaces(s, n) {
        match(s, /^[ ]*/)
        n = RLENGTH
        return n
    }

    # Escape "[" to "\[" so user text cannot inject BBCode tags.
    # Always run AFTER truncation so an escape sequence is never split.
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }

    # Truncate s to at most max_chars UTF-8 codepoints (portable across gawk/mawk/nawk)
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

    # Strip surrounding YAML quotes (even with trailing "# comment"), unescape
    # standard YAML quote escapes, and strip inline comments from unquoted values.
    function strip_quotes(s, sq, out, i, c, nxt, trail) {
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", s)
        # sprintf("%c", 39) avoids embedding a literal single quote inside the awk script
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
        # Unquoted scalar: strip trailing inline YAML comment (" # ...")
        sub(/[[:space:]]+#.*$/, "", s)
        gsub(/[[:space:]]+$/, "", s)
        return s
    }

    # Extract mapping key from a note header line after "- "
    function parse_note_key(rest, sq, i, c, in_q, key) {
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", rest)
        sq = sprintf("%c", 39)
        if (substr(rest, 1, 1) == "\"" || substr(rest, 1, 1) == sq) {
            in_q = substr(rest, 1, 1)
            for (i = 2; i <= length(rest); i++) {
                c = substr(rest, i, 1)
                if (in_q == "\"" && c == "\\") {
                    i++
                    continue
                }
                if (in_q == sq && c == sq && substr(rest, i + 1, 1) == sq) {
                    i++
                    continue
                }
                if (c == in_q) {
                    return strip_quotes(substr(rest, 1, i))
                }
            }
        }
        # Unquoted mapping key: take everything before the first ":<ws>" or trailing ":"
        if (match(rest, /:[[:space:]]+/)) {
            key = substr(rest, 1, RSTART - 1)
        } else {
            key = rest
            sub(/:[[:space:]]*$/, "", key)
        }
        return strip_quotes(key)
    }

    # Register a note title (handles both single-key and explicit title: schemas)
    function register_title(idx, hdr, disp) {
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
    }

    # Build a case-insensitive ASCII sort key: letters (Aa-Zz) < digits (0-9) < symbols
    function alpha_key(s, low, out, i, c) {
        low = tolower(s)
        out = ""
        for (i = 1; i <= length(low); i++) {
            c = substr(low, i, 1)
            if (c >= "a" && c <= "z") {
                out = out "1" c
            } else if (c >= "0" && c <= "9") {
                out = out "2" c
            } else {
                out = out "3" c
            }
        }
        return out
    }

    # Normalize UTC ISO-8601 timestamps so fractional seconds sort accurately
    # (e.g. "...00.500Z" > "...00Z" instead of ASCII "." < "Z").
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

    # Total order comparator: pinned first, then sort_mode (newest timestamp first,
    # untimestamped after timestamped), then alpha_key, then case, then file order.
    function comes_before(a, b, ta, tb) {
        if (note_pinned[a] != note_pinned[b]) {
            return note_pinned[a] > note_pinned[b]
        }
        if (sort_mode == "created") {
            ta = note_created[a]
            tb = note_created[b]
            if (ta != tb) {
                if (ta == "") return 0
                if (tb == "") return 1
                return ta > tb
            }
        } else if (sort_mode == "modified") {
            ta = note_modified[a]
            tb = note_modified[b]
            if (ta != tb) {
                if (ta == "") return 0
                if (tb == "") return 1
                return ta > tb
            }
        }
        if (note_akey[a] != note_akey[b]) {
            return note_akey[a] < note_akey[b]
        }
        if (note_disp[a] != note_disp[b]) {
            return note_disp[a] < note_disp[b]
        }
        return a < b
    }

    # Enter the top-level "notes:" sequence
    !in_notes && /^[[:space:]]*notes:[[:space:]]*(#.*)?$/ {
        in_notes = 1
        notes_indent = leading_spaces($0)
        next
    }

    !in_notes { next }

    # Exit block-scalar content mode when a non-blank line dedents to/past content_indent
    in_content && $0 !~ /^[[:space:]]*$/ {
        if (leading_spaces($0) <= content_indent) {
            in_content = 0
            content_indent = -1
        }
    }

    # Exit notes: section if a non-blank, non-comment line dedents above notes_indent
    !in_content && $0 !~ /^[[:space:]]*$/ && $0 !~ /^[[:space:]]*#/ {
        ind = leading_spaces($0)
        if (ind < notes_indent || (ind == notes_indent && substr($0, ind + 1, 2) != "- ")) {
            in_notes = 0
            if (target != "" && in_note) exit
            next
        }
    }

    # Detect start of a new note item inside notes:
    !in_content && /^[[:space:]]*- / {
        ind = leading_spaces($0)
        if (note_indent < 0) {
            note_indent = ind
        }
        if (ind == note_indent) {
            if (target != "" && in_note) exit
            in_note = 0
            in_content = 0
            content_indent = -1
            rest = substr($0, ind + 3)

            # Support both "- title: Foo" multi-key schema and "- Foo:" single-key schema
            if (rest ~ /^title:[[:space:]]*/) {
                sub(/^title:[[:space:]]*/, "", rest)
                hdr = strip_quotes(rest)
            } else {
                hdr = parse_note_key(rest)
            }

            if (target != "") {
                in_item = 1
                if (hdr == target) {
                    in_note = 1
                    found = 1
                }
                next
            }

            note_cnt++
            cur_note = note_cnt
            note_created[cur_note] = ""
            note_modified[cur_note] = ""
            register_title(cur_note, hdr)
            next
        }
    }

    # Track block-scalar content: lines (handles metadata placed before OR after content:)
    !in_content && /^[[:space:]]+content:[[:space:]]*/ {
        val = $0
        sub(/^[[:space:]]+content:[[:space:]]*/, "", val)
        sub(/[[:space:]]+#.*$/, "", val)
        gsub(/[[:space:]]+$/, "", val)
        if (val ~ /^[|>][0-9+-]*$/) {
            in_content = 1
            content_indent = leading_spaces($0)
        }
        next
    }

    # Checklist scan inside the targeted note body (--note mode)
    target != "" && in_note && in_content {
        line = $0
        if (line ~ /^[[:space:]]+- \[[xX]\][[:space:]]+[^[:space:]]/) {
            done_cnt++
            total_cnt++
        } else if (line ~ /^[[:space:]]+- \[ \][[:space:]]+[^[:space:]]/) {
            total_cnt++
            if (shown < limit) {
                sub(/^[[:space:]]+- \[ \][[:space:]]+/, "", line)
                # Strip markdown bold/code markers before truncating and escaping BBCode
                gsub(/\*\*/, "", line)
                gsub(/`/, "", line)
                line = utf8_truncate(line, 54)
                line = escape_bb(line)
                items[++shown] = line
            }
        }
        next
    }

    # Support multi-key "- type: note / title: Foo" in --note mode too
    target != "" && in_item && !in_content && /^[[:space:]]+title:[[:space:]]*/ {
        val = $0
        sub(/^[[:space:]]+title:[[:space:]]*/, "", val)
        if (strip_quotes(val) == target) {
            in_note = 1
            found = 1
        }
        next
    }

    # Parse per-note metadata (title:, created:, modified:) in title-list mode
    target == "" && cur_note > 0 && !in_content {
        if ($0 ~ /^[[:space:]]+title:[[:space:]]*/) {
            val = $0
            sub(/^[[:space:]]+title:[[:space:]]*/, "", val)
            register_title(cur_note, strip_quotes(val))
            next
        }
        if ($0 ~ /^[[:space:]]+created:[[:space:]]*/) {
            val = $0
            sub(/^[[:space:]]+created:[[:space:]]*/, "", val)
            note_created[cur_note] = norm_ts(strip_quotes(val))
            next
        }
        if ($0 ~ /^[[:space:]]+modified:[[:space:]]*/) {
            val = $0
            sub(/^[[:space:]]+modified:[[:space:]]*/, "", val)
            note_modified[cur_note] = norm_ts(strip_quotes(val))
            next
        }
    }

    END {
        # Render single-note checklist digest when --note was specified
        if (target != "") {
            safe_target = escape_bb(target)
            if (!found) {
                printf "[b]Notes:[/b] [dim](%s not found)[/dim]\n", safe_target
                exit
            }
            printf "[b]Notes[/b] [dim](%s: %d/%d done)[/dim]\n", safe_target, done_cnt + 0, total_cnt + 0
            if (total_cnt == 0) {
                print "[dim]No checklist items[/dim]"
            } else if (shown == 0) {
                print "[color=green]●[/color] All items checked!"
            } else {
                for (i = 1; i <= shown; i++) {
                    printf "[color=yellow]☐[/color] %s\n", items[i]
                }
                rem = (total_cnt - done_cnt) - shown
                if (rem > 0) {
                    printf "[dim]+%d more pending…[/dim]\n", rem
                }
            }
            exit
        }

        # Render sorted note title list (default mode)
        if (note_cnt + 0 == 0) {
            print "[b]Notes:[/b] [dim](no notes)[/dim]"
            exit
        }

        # Insertion sort indices 1..note_cnt using comes_before()
        for (i = 1; i <= note_cnt; i++) {
            order[i] = i
        }
        for (i = 2; i <= note_cnt; i++) {
            key = order[i]
            j = i - 1
            while (j >= 1 && comes_before(key, order[j])) {
                order[j + 1] = order[j]
                j--
            }
            order[j + 1] = key
        }

        printf "[b]Notes[/b] [dim](%d)[/dim]\n", note_cnt
        show_n = (note_cnt < limit) ? note_cnt : limit
        for (i = 1; i <= show_n; i++) {
            idx = order[i]
            # Truncate BEFORE BBCode escaping so "\[" escapes are never split
            title = utf8_truncate(note_disp[idx], 54)
            title = escape_bb(title)
            if (note_pinned[idx]) {
                # Guard trailing "\" so it cannot escape the closing "[/b]" in bbcode.rs
                if (substr(title, length(title), 1) == "\\") {
                    printf "[color=yellow]★[/color] [b]%s [/b]\n", title
                } else {
                    printf "[color=yellow]★[/color] [b]%s[/b]\n", title
                }
            } else {
                printf "[dim]•[/dim] %s\n", title
            }
        }
        if (note_cnt > show_n) {
            printf "[dim]+%d more…[/dim]\n", note_cnt - show_n
        }
    }
' "$NOTES_FILE" 2>/dev/null
