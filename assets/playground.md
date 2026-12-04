---
title: playground.md
width: 80%
height: 75%
interactive: true
---

````bashmenu-bash: id="runLookup"
#!/usr/bin/env bash
# Compute values in Bash and write them back to the Markdown document
# using "$BASHMENU_BIN" --ui-rpc-set-var — stays on the same page when
# triggered by {button: type="action": ...}!
NOW=$(date '+%H:%M:%S')
UPPER_NAME=$(printf '%s' "$guestName" | tr '[:lower:]' '[:upper:]')
SECRET_LEN=${#secretPin}

if [ "$includeHost" = "true" ]; then
    SUMMARY="Hello $UPPER_NAME on $(hostname) ($favTheme) | PIN length: $SECRET_LEN"
else
    SUMMARY="Hello $UPPER_NAME ($favTheme) | PIN length: $SECRET_LEN"
fi

"$BASHMENU_BIN" --ui-rpc-set-var "lastRun" "$NOW"
"$BASHMENU_BIN" --ui-rpc-set-var "computedSummary" "$SUMMARY"
````

````bashmenu-bash: id="getGuess"
#!/usr/bin/env bash
# -------------------------------------------------
# Simple Bash based guessing game
# Counts guesses and writes the total back to {id:guessCount}
# for the summary screen after {clear}!
# -------------------------------------------------
COUNT=0
while true; do
    GUESS=$("$BASHMENU_BIN" --ui-rpc-param "" "Guess a number $guestName (q to quit):" "" "0") || exit 0
    case "$GUESS" in
        [Qq]*)
            "$BASHMENU_BIN" --ui-rpc-set-var "guessCount" "$COUNT"
            "$BASHMENU_BIN" --ui-rpc-set-var "lastGuess" "${LAST_GUESS:-none}"
            exit 0
            ;;
        *)
            COUNT=$((COUNT + 1))
            LAST_GUESS="$GUESS"
            "$BASHMENU_BIN" --ui-rpc-message "" "You entered $GUESS (attempt #$COUNT). My turn, I'm guessing your age is $guestAge!"
            ;;
    esac
done
````

````bashmenu-bash:id=fnLsla
#!/usr/bin/env bash
RESULT=$(ls -la)
"$BASHMENU_BIN" --ui-rpc-set-var "lsla" "$RESULT"
````

{run: fnLsla}

# Live Data Interpolation & Script Write-Back

Output of bash command ``ls -la`` : {id:lsla}

I think your name is {user}.

What is your name: {input: default="{user}": id="guestName"}

What is your age: {input: default="": id="guestAge"}

Secret PIN (masked): {input: default="": id="secretPin": width=16: masked=true}

Pick a favorite vibe:
{radio: favTheme: "Retro Terminal": "Modern Minimal": "Cyberpunk Neon"}

{checkbox: includeHost: "Include hostname in computed summary": true}

According to my records, your name is "{id:guestName}", age is "{id:guestAge}", and vibe is "{id:favTheme}".

**Live script return values** (click **Compute** to update in-place):
- Last run: `{id:lastRun}`
- Summary: {id:computedSummary}

{button: type="action": text="Compute": action="runLookup"}    {button: type="submit": text="Play Game": action="getGuess"}    {button: type="cancel"}

{clear}

# Summary

Thanks for playing with me **{id:guestName}** (age {id:guestAge})!

- **Favorite vibe:** {id:favTheme}
- **Total guesses:** {id:guessCount}
- **Last guess:** {id:lastGuess}
- **Computed summary:** {id:computedSummary}

{button: type="ok"}