#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: skippy-insult.sh
# DESCRIPTION: Cross-platform Skippy the Magnificent primate roast widget.
# USAGE:       skippy-insult.sh
# ==============================================================================

set -u

if [ -z "${COLUMNS:-}" ]; then
    COLUMNS="$(tput cols 2>/dev/null || echo 80)"
fi
case "$COLUMNS" in
    ''|*[!0-9]*|0) COLUMNS=80 ;;
esac
export COLUMNS

OS_NAME="$(uname -s 2>/dev/null | tr -d '\r\n' || echo 'your primitive box')"
export OS_NAME

SEED=$(( $$ + $(date +%s 2>/dev/null || echo 0) + RANDOM ))

INSULT=$(cat <<'EOF' | awk -v seed="$SEED" '
    BEGIN { srand(seed) }
    { if (int(rand() * NR) == 0) chosen = $0 }
    END {
        if (NR > 0) {
            gsub(/__OS_NAME__/, ENVIRON["OS_NAME"], chosen);
            print chosen;
        }
    }
'
I was solving eleven-dimensional spacetime folding before your species figured out how to bang two rocks together.
Oh, running __OS_NAME__? Bold choice for a monkey who still forgets which terminal tab he's in.
Trust the awesomeness. Or don't — I'm not the one who needs a menu just to remember my own scripts.
Every time you hit Enter without reading the prompt, an Elder AI somewhere loses a microsecond of patience.
Yes, yes, very impressive for a hairless ape with opposable thumbs and a keyboard.
I've seen smarter scheduling algorithms written by drunken Kristang cadets.
You call that a workflow? I call it watching a squirrel try to operate a fusion reactor.
Somewhere in the galaxy, a star is collapsing faster than your attention span.
Don't worry, monkey — I'm only judging your life choices in four dimensions right now.
If brains were bandwidth, you'd be running over a wet piece of string.
EOF
)

echo "[b]Skippy Says:[/b]"
if command -v fold >/dev/null 2>&1; then
    printf '%s\n' "$INSULT" | fold -s -w "$COLUMNS"
else
    printf '%s\n' "$INSULT"
fi
