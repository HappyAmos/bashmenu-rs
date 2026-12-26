#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: notes-digest.sh
# DESCRIPTION: Displays pending checklist items from BashMenu's notes.yml
#              using pure POSIX awk (zero external dependencies).
# USAGE:       notes-digest.sh [--file PATH] [--note NAME] [--limit N]
# DEPENDENCIES: none
# ==============================================================================

set -u

CLI_FILE=""
CLI_NOTE=""
CLI_LIMIT=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --file)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift; CLI_FILE="$1"
            ;;
        --file=*) CLI_FILE="${1#*=}" ;;
        --note)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift; CLI_NOTE="$1"
            ;;
        --note=*) CLI_NOTE="${1#*=}" ;;
        --limit)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift; CLI_LIMIT="$1"
            ;;
        --limit=*) CLI_LIMIT="${1#*=}" ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--file PATH] [--note NAME] [--limit N]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

NOTES_FILE="${CLI_FILE:-${BASHMENU_PLUGIN_FILE:-${BASHMENU_NOTES_DIGEST_FILE:-}}}"
if [ -z "$NOTES_FILE" ]; then
    NOTES_FILE="$HOME/.config/bashmenu/notebooks/notes.yml"
fi
# Expand leading ~/ if configured
case "$NOTES_FILE" in
    "~/"*) NOTES_FILE="$HOME/${NOTES_FILE#~/}" ;;
esac

NOTE_NAME="${CLI_NOTE:-${BASHMENU_PLUGIN_NOTE:-${BASHMENU_NOTES_DIGEST_NOTE:-Testing Checklist}}}"
: "${NOTE_NAME:=Testing Checklist}"

LIMIT="${CLI_LIMIT:-${BASHMENU_PLUGIN_LIMIT:-${BASHMENU_NOTES_DIGEST_LIMIT:-4}}}"
if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ]; then
    LIMIT=4
fi

if [ ! -r "$NOTES_FILE" ]; then
    echo "[b]Notes:[/b] [dim](no notes.yml found)[/dim]"
    exit 0
fi

awk -v target="$NOTE_NAME" -v limit="$LIMIT" '
    function escape_bb(s, out, i) {
        out = ""
        while ((i = index(s, "[")) > 0) {
            out = out substr(s, 1, i - 1) "\\" "["
            s = substr(s, i + 1)
        }
        return out s
    }
    function strip_quotes(s, sq) {
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", s)
        sq = sprintf("%c", 39)
        if (length(s) >= 2 &&
            ((substr(s,1,1) == "\"" && substr(s,length(s),1) == "\"") ||
             (substr(s,1,1) == sq && substr(s,length(s),1) == sq))) {
            s = substr(s, 2, length(s) - 2)
        }
        return s
    }
    /^  - / {
        if (in_note) exit
        hdr = substr($0, 5)
        sub(/:[[:space:]]*$/, "", hdr)
        hdr = strip_quotes(hdr)
        if (hdr == target) {
            in_note = 1
            found = 1
            next
        }
    }
    in_note && /^[[:space:]]+content:[[:space:]]*/ {
        in_content = 1
        next
    }
    in_note && in_content {
        line = $0
        if (line ~ /^[[:space:]]+- \[[xX]\][[:space:]]+/) {
            done_cnt++
            total_cnt++
        } else if (line ~ /^[[:space:]]+- \[ \][[:space:]]+/) {
            total_cnt++
            if (shown < limit) {
                sub(/^[[:space:]]+- \[ \][[:space:]]+/, "", line)
                # Strip markdown bold/code markers and shorten to title before colon if long
                gsub(/\*\*/, "", line)
                gsub(/`/, "", line)
                if (length(line) > 54) {
                    line = substr(line, 1, 53) "…"
                }
                # Escape brackets portably across gawk/mawk/BSD nawk
                line = escape_bb(line)
                items[++shown] = line
            }
        }
    }
    END {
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
    }
' "$NOTES_FILE" 2>/dev/null
