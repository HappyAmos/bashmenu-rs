#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: man-roulette.sh
# DESCRIPTION: Cross-platform random CLI/manpage tip from local whatis/apropos,
#              $PATH fallback, or built-in POSIX/CLI bank.
# USAGE:       man-roulette.sh
# DEPENDENCIES: none
# OPTIONAL:    apropos, whatis
# ==============================================================================

set -u

if [ -z "${COLUMNS:-}" ]; then
    COLUMNS="$(tput cols 2>/dev/null || echo 80)"
fi
case "$COLUMNS" in
    ''|*[!0-9]*|0) COLUMNS=80 ;;
esac
export COLUMNS

# O(1) memory reservoir sampling with caller-supplied or PID+epoch seed.
pick_random_line() {
    local seed="${1:-$(( $$ + $(date +%s 2>/dev/null || echo 0) ))}"
    awk -v seed="$seed" '
        BEGIN { srand(seed) }
        { if (int(rand() * NR) == 0) chosen = $0 }
        END { if (NR > 0) print chosen }
    '
}

wrap_text() {
    if command -v fold >/dev/null 2>&1; then
        fold -s -w "$COLUMNS"
    else
        cat
    fi
}

ENTRY=""

# 1) Try apropos (works on Linux man-db, macOS, and BSD when indexed)
if command -v apropos >/dev/null 2>&1; then
    ENTRY=$(apropos . 2>/dev/null | grep -E '\((1|8)[a-zA-Z]*\)[[:space:]]+-' | pick_random_line || true)
fi

# 2) Fallback: pick a random executable from $PATH and query whatis (up to 5 tries)
if [ -z "$ENTRY" ] && command -v whatis >/dev/null 2>&1; then
    candidates=$(printf '%s\n' "$PATH" | tr ':' '\n' | while IFS= read -r dir; do
        [ -d "$dir" ] || continue
        for f in "$dir"/*; do
            [ -x "$f" ] && [ ! -d "$f" ] || continue
            name="${f##*/}"
            case "$name" in -*) continue ;; esac
            printf '%s\n' "$name"
        done
    done)
    tries=0
    while [ "$tries" -lt 5 ] && [ -z "$ENTRY" ]; do
        tries=$((tries + 1))
        seed=$(( $$ + $(date +%s 2>/dev/null || echo 0) + RANDOM ))
        cmd=$(printf '%s\n' "$candidates" | pick_random_line "$seed" || true)
        [ -n "$cmd" ] || break
        w_out=$(whatis "$cmd" 2>/dev/null | head -n 1 || true)
        if printf '%s' "$w_out" | grep -qE '\([0-9][a-zA-Z]*\)[[:space:]]+-'; then
            ENTRY="$w_out"
        fi
    done
fi

# 3) Final universal fallback (containers, minimal systems, Git Bash)
if [ -z "$ENTRY" ]; then
    ENTRY=$(cat <<'EOF' | pick_random_line
comm (1) - compare two sorted files line by line (-12 shows common lines only)
awk (1) - pattern scanning and text processing language
xargs (1) - build and execute command lines from standard input (-P runs in parallel)
find (1) - search for files in a directory hierarchy (-maxdepth, -exec +)
tar (1) - manipulate tape archives (-tzf lists without extracting)
df (1) - report file system space usage (-P for POSIX portable columns)
tr (1) - translate or delete characters (-d deletes, -s squeezes repeats)
sort (1) - sort lines of text files (-u unique, -h human-numeric)
uniq (1) - report or omit repeated lines (-c prefixes occurrence counts)
cut (1) - remove sections from each line of files (-d delimiter, -f fields)
EOF
)
fi

echo "[b]Manpage Roulette:[/b]"
printf '%s\n' "$ENTRY" | wrap_text
