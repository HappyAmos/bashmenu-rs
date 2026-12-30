#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: yamlfoldermenuconvert.sh
# DESCRIPTION: One-off converter for legacy BashMenu YAML notebooks (*.yml)
#              into folder-based Markdown notebooks (notebooks/<Title>/*.md +
#              .notebook.yml), backing up each converted YAML file to *.yml.bak.
#
# USAGE:
#   yamlfoldermenuconvert.sh [FILE.yml ...]
#
#   With no arguments, converts all *.yml files in ~/.config/bashmenu/notebooks/
#   and updates {notebooks_dir}/notes.yml -> {notebooks_dir}/Notes in
#   ~/.config/bashmenu/bashmenu.mnu (saving a .bak copy first).
#
# DEPENDENCIES: none
# ==============================================================================

set -euo pipefail

XDG_BASE="${XDG_CONFIG_HOME:-$HOME/.config}"
CONFIG_DIR="${BASHMENU_CONFIG_DIR:-$XDG_BASE/bashmenu}"
NOTEBOOKS_DIR="$CONFIG_DIR/notebooks"
NOW_UTC=$(date -u '+%Y-%m-%dT%H:%M:%SZ')

# Track temporary work directories so EXIT/INT/TERM always cleans up safely
TMP_DIRS=()
cleanup_tmp_dirs() {
    local d
    for d in "${TMP_DIRS[@]:-}"; do
        [ -n "$d" ] && rm -rf "$d"
    done
}
trap cleanup_tmp_dirs EXIT INT TERM

# Generates an RFC 4122 UUID v4 string (with unique per-note seed fallback)
gen_uuid() {
    local seq="${1:-1}"
    if [ -r /proc/sys/kernel/random/uuid ]; then
        cat /proc/sys/kernel/random/uuid
    elif command -v uuidgen >/dev/null 2>&1; then
        uuidgen | tr '[:upper:]' '[:lower:]'
    else
        awk -v seed="$$" -v ts="$(date +%s)" -v seq="$seq" 'BEGIN {
            srand((seed + 0) * 1000 + (ts + 0) + (seq + 0) * 7919)
            hex = "0123456789abcdef"
            out = ""
            for (i = 1; i <= 32; i++) {
                v = int(rand() * 16)
                if (i == 13) v = 4
                if (i == 17) v = 8 + (v % 4)
                out = out substr(hex, v + 1, 1)
                if (i == 8 || i == 12 || i == 16 || i == 20) out = out "-"
            }
            print out
        }'
    fi
}

# Converts a note title to a safe lowercase ASCII dash-slug (never empty / dotfile)
slugify() {
    local slug
    slug=$(printf '%s' "$1" \
        | sed -E 's/^[[:space:]#]+//' \
        | tr '[:upper:]' '[:lower:]' \
        | sed -E 's/[^a-z0-9]+/-/g; s/^-+//; s/-+$//')
    if [ -z "$slug" ]; then
        slug="untitled"
    fi
    printf '%s' "$slug"
}

# Escapes a string for safe inclusion inside a double-quoted YAML scalar
# (passed via ENVIRON so awk -v never interprets backslash escapes).
yaml_quote() {
    YAML_VAL="$1" awk 'BEGIN {
        s = ENVIRON["YAML_VAL"]
        gsub(/\\/, "\\\\", s)
        gsub(/"/, "\\\"", s)
        gsub(/\t/, "\\t", s)
        gsub(/\r/, "\\r", s)
        gsub(/\n/, "\\n", s)
        printf "%s", s
    }'
}

# Computes a non-clobbering backup path (file.bak or file.bak.<timestamp>)
backup_path_for() {
    local target="$1"
    if [ ! -e "${target}.bak" ]; then
        printf '%s' "${target}.bak"
    else
        printf '%s' "${target}.bak.$(date -u '+%Y%m%d%H%M%S')"
    fi
}

convert_yaml_notebook() {
    local src="$1"
    if [ ! -f "$src" ]; then
        echo "[WARN] Skipping missing file: $src" >&2
        return 0
    fi

    # Guard filenames beginning with '-' or containing '=' when passed to awk
    local awk_src="$src"
    case "$awk_src" in
        /*) ;;
        -*|*=*) awk_src="./$awk_src" ;;
    esac

    local src_dir base stem nb_title folder_name out_dir
    src_dir=$(dirname -- "$src")
    base=$(basename -- "$src")
    stem="${base%.yml}"
    stem="${stem%.yaml}"

    # Extract notebook.title only before the `notes:` section
    nb_title=$(awk '
        function strip_q(s, sq, out_s, i, c, nxt) {
            gsub(/^[[:space:]]+|[[:space:]]+$/, "", s)
            sq = sprintf("%c", 39)
            if (substr(s, 1, 1) == "\"") {
                out_s = ""
                for (i = 2; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (c == "\\" && i < length(s)) {
                        nxt = substr(s, i + 1, 1)
                        if (nxt == "\"" || nxt == "\\") { out_s = out_s nxt; i++; continue }
                    }
                    if (c == "\"") return out_s
                    out_s = out_s c
                }
            } else if (substr(s, 1, 1) == sq) {
                out_s = ""
                for (i = 2; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (c == sq) {
                        if (substr(s, i + 1, 1) == sq) { out_s = out_s sq; i++; continue }
                        return out_s
                    }
                    out_s = out_s c
                }
            }
            sub(/[[:space:]]+#.*$/, "", s)
            gsub(/[[:space:]]+$/, "", s)
            return s
        }
        { sub(/\r$/, "") }
        /^[[:space:]]*notes:[[:space:]]*(#.*)?$/ { exit }
        /^[[:space:]]*title:[[:space:]]*/ {
            val = $0
            sub(/^[[:space:]]*title:[[:space:]]*/, "", val)
            print strip_q(val)
            exit
        }
    ' "$awk_src")
    if [ -z "$nb_title" ]; then
        nb_title=$(printf '%s' "$stem" | awk '{ print toupper(substr($0,1,1)) substr($0,2) }')
    fi

    # Sanitize folder name so it can never traverse outside src_dir (no /, ., .., or empty)
    folder_name=$(printf '%s' "$nb_title" | tr '/' '-' | sed -E 's/^[[:space:]]+|[[:space:]]+$//g')
    if [ -z "$folder_name" ] || [ "$folder_name" = "." ] || [ "$folder_name" = ".." ]; then
        folder_name=$(printf '%s' "$stem" | awk '{ print toupper(substr($0,1,1)) substr($0,2) }')
    fi
    out_dir="$src_dir/$folder_name"

    echo "Converting '$src' -> '$out_dir/' ..."
    mkdir -p -- "$out_dir"

    local tmp_dir
    tmp_dir=$(mktemp -d)
    TMP_DIRS+=("$tmp_dir")

    # Parse legacy BashMenu notes.yml (supports single-key and explicit title: schemas)
    awk -v out="$tmp_dir" '
        function leading_spaces(s) {
            match(s, /^[ ]*/)
            return RLENGTH
        }
        function strip_quotes(s, sq, out_s, i, c, nxt) {
            gsub(/^[[:space:]]+|[[:space:]]+$/, "", s)
            sq = sprintf("%c", 39)
            if (substr(s, 1, 1) == "\"") {
                out_s = ""
                for (i = 2; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (c == "\\" && i < length(s)) {
                        nxt = substr(s, i + 1, 1)
                        if (nxt == "n") { out_s = out_s "\n"; i++; continue }
                        if (nxt == "t") { out_s = out_s "\t"; i++; continue }
                        if (nxt == "\"" || nxt == "\\") { out_s = out_s nxt; i++; continue }
                    }
                    if (c == "\"") return out_s
                    out_s = out_s c
                }
            } else if (substr(s, 1, 1) == sq) {
                out_s = ""
                for (i = 2; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (c == sq) {
                        if (substr(s, i + 1, 1) == sq) { out_s = out_s sq; i++; continue }
                        return out_s
                    }
                    out_s = out_s c
                }
            }
            sub(/[[:space:]]+#.*$/, "", s)
            gsub(/[[:space:]]+$/, "", s)
            return s
        }
        function parse_key(rest, sq, i, c, in_q, key) {
            gsub(/^[[:space:]]+|[[:space:]]+$/, "", rest)
            sq = sprintf("%c", 39)
            if (substr(rest, 1, 1) == "\"" || substr(rest, 1, 1) == sq) {
                in_q = substr(rest, 1, 1)
                for (i = 2; i <= length(rest); i++) {
                    c = substr(rest, i, 1)
                    if (in_q == "\"" && c == "\\") { i++; continue }
                    if (in_q == sq && c == sq && substr(rest, i + 1, 1) == sq) { i++; continue }
                    if (c == in_q) return strip_quotes(substr(rest, 1, i))
                }
            }
            if (match(rest, /:[[:space:]]+/)) {
                key = substr(rest, 1, RSTART - 1)
            } else {
                key = rest
                sub(/:[[:space:]]*$/, "", key)
            }
            return strip_quotes(key)
        }
        function flush_note(body) {
            if (cur <= 0) return
            if (note_title[cur] == "") note_title[cur] = "Untitled"
            printf "%s\n", note_title[cur] > (out "/note_" cur ".title")
            close(out "/note_" cur ".title")
            if (note_icon[cur] != "") {
                printf "%s\n", note_icon[cur] > (out "/note_" cur ".icon")
                close(out "/note_" cur ".icon")
            }
            body = note_body[cur]
            if (note_chomp[cur] == "-") {
                sub(/\n+$/, "\n", body)
            }
            printf "%s", body > (out "/note_" cur ".body")
            close(out "/note_" cur ".body")
        }
        BEGIN {
            in_notes = 0; notes_indent = -1; item_indent = -1
            in_content = 0; content_indent = -1; cur = 0
        }
        {
            sub(/\r$/, "")
            ind = leading_spaces($0)
            trimmed = substr($0, ind + 1)

            if (!in_notes) {
                if (trimmed ~ /^notes:[[:space:]]*(#.*)?$/) {
                    in_notes = 1
                    notes_indent = ind
                }
                next
            }

            if (in_content) {
                if (trimmed == "") {
                    note_body[cur] = note_body[cur] "\n"
                    next
                }
                if (content_indent < 0) {
                    if (ind > content_key_indent) {
                        content_indent = ind
                    } else {
                        in_content = 0
                    }
                }
                if (in_content && ind >= content_indent) {
                    note_body[cur] = note_body[cur] substr($0, content_indent + 1) "\n"
                    next
                }
                in_content = 0
            }

            if (trimmed == "" || trimmed ~ /^#/) next
            if (ind <= notes_indent && trimmed !~ /^-[[:space:]]*($|[[:space:]])/) {
                in_notes = 0
                next
            }

            # Start of a new sequence entry: "- Title:", "- title: Foo", or bare "-"
            if ((trimmed ~ /^-[[:space:]]+/ || trimmed == "-") && (item_indent < 0 || ind == item_indent)) {
                flush_note()
                item_indent = ind
                cur++
                note_title[cur] = ""
                note_icon[cur] = ""
                note_body[cur] = ""
                note_chomp[cur] = ""
                if (trimmed != "-") {
                    rest = trimmed
                    sub(/^-[[:space:]]+/, "", rest)
                    if (rest ~ /^title:[[:space:]]+/) {
                        v = rest; sub(/^title:[[:space:]]+/, "", v)
                        note_title[cur] = strip_quotes(v)
                    } else if (rest ~ /^type:[[:space:]]+/ || rest ~ /^format:[[:space:]]+/) {
                        # Explicit-property map starting with type:/format:; title: follows
                    } else {
                        note_title[cur] = parse_key(rest)
                    }
                }
                next
            }

            if (cur > 0) {
                if (trimmed ~ /^title:[[:space:]]*/) {
                    v = trimmed; sub(/^title:[[:space:]]*/, "", v)
                    note_title[cur] = strip_quotes(v)
                } else if (trimmed ~ /^icon:[[:space:]]*/) {
                    v = trimmed; sub(/^icon:[[:space:]]*/, "", v)
                    note_icon[cur] = strip_quotes(v)
                } else if (trimmed ~ /^content:[[:space:]]*[|>][0-9]*[-+]?[[:space:]]*(#.*)?$/) {
                    in_content = 1
                    content_key_indent = ind
                    content_indent = -1
                    if (trimmed ~ /^content:[[:space:]]*[|>][0-9]*-/) {
                        note_chomp[cur] = "-"
                    }
                } else if (trimmed ~ /^content:[[:space:]]+/) {
                    v = trimmed; sub(/^content:[[:space:]]+/, "", v)
                    note_body[cur] = strip_quotes(v) "\n"
                }
            }
        }
        END {
            flush_note()
            print cur > (out "/count")
            close(out "/count")
        }
    ' "$awk_src"

    # Write .notebook.yml
    {
        printf 'title: "%s"\n' "$(yaml_quote "$nb_title")"
        printf 'format: markdown\n'
        printf 'sort: alpha\n'
    } > "$out_dir/.notebook.yml"

    local count=0
    if [ -f "$tmp_dir/count" ]; then
        count=$(cat "$tmp_dir/count")
    fi

    local i=1
    local written=0
    while [ "$i" -le "$count" ]; do
        local title icon slug fname suffix uuid target
        title=$(cat "$tmp_dir/note_${i}.title")
        icon=""
        [ -f "$tmp_dir/note_${i}.icon" ] && icon=$(cat "$tmp_dir/note_${i}.icon")
        slug=$(slugify "$title")
        fname="${slug}.md"
        suffix=2
        while [ -e "$out_dir/$fname" ]; do
            fname="${slug}-${suffix}.md"
            suffix=$((suffix + 1))
        done
        uuid=$(gen_uuid "$i")
        target="$out_dir/$fname"

        {
            printf -- '---\n'
            printf 'id: %s\n' "$uuid"
            printf 'title: "%s"\n' "$(yaml_quote "$title")"
            printf 'created: %s\n' "$NOW_UTC"
            printf 'modified: %s\n' "$NOW_UTC"
            if [ -n "$icon" ]; then
                printf 'icon: "%s"\n' "$(yaml_quote "$icon")"
            fi
            printf -- '---\n\n'
            if [ -f "$tmp_dir/note_${i}.body" ]; then
                cat "$tmp_dir/note_${i}.body"
            fi
        } > "$target"

        echo "  [+] $title -> $fname"
        written=$((written + 1))
        i=$((i + 1))
    done

    local bak_path
    bak_path=$(backup_path_for "$src")
    mv -- "$src" "$bak_path"
    echo "  [OK] Converted $written note(s). Original backed up to $bak_path"
}

if [ "$#" -gt 0 ]; then
    for arg in "$@"; do
        convert_yaml_notebook "$arg"
    done
else
    if [ ! -d "$NOTEBOOKS_DIR" ]; then
        echo "No notebooks directory found at $NOTEBOOKS_DIR"
        exit 0
    fi
    shopt -s nullglob
    yml_files=("$NOTEBOOKS_DIR"/*.yml "$NOTEBOOKS_DIR"/*.yaml)
    shopt -u nullglob
    if [ "${#yml_files[@]}" -eq 0 ]; then
        echo "No legacy *.yml notebooks found in $NOTEBOOKS_DIR"
    else
        for f in "${yml_files[@]}"; do
            convert_yaml_notebook "$f"
        done
    fi

    # Update local bashmenu.mnu reference from notes.yml -> Notes if present
    MNU_FILE="$CONFIG_DIR/bashmenu.mnu"
    if [ -f "$MNU_FILE" ] && grep -Eq '\{(notebooks_dir|notebooks)\}/notes\.yml' "$MNU_FILE"; then
        mnu_bak=$(backup_path_for "$MNU_FILE")
        cp -- "$MNU_FILE" "$mnu_bak"
        sed -i.tmp -E 's|\{(notebooks_dir|notebooks)\}/notes\.yml|{\1}/Notes|g' "$MNU_FILE"
        rm -f -- "${MNU_FILE}.tmp"
        echo "  [OK] Updated {notebooks_dir}/notes.yml -> {notebooks_dir}/Notes in $MNU_FILE (backup: $mnu_bak)"
    fi
fi
