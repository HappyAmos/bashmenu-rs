#!/usr/bin/env -S bashmenu --imh
---
title: "GitHub Actions — Rollout Monitor"
interactive: true
width: 78%
height: 65%
refresh: 10
---

```bashmenu-bash: id="refresh_actions"
#!/usr/bin/env bash
set -u
[ -n "${BASHMENU_BIN:-}" ] || exit 1

find_plugin() {
    local name="$1"
    local p
    for p in \
        "${BASHMENU_LOCAL_DIR:+${BASHMENU_LOCAL_DIR}/plugins/${name}/${name}.sh}" \
        "${HOME}/.config/bashmenu/plugins/${name}/${name}.sh" \
        "${BASHMENU_REPO_DIR:+${BASHMENU_REPO_DIR}/defaults/plugins/${name}/${name}.sh}" \
        "${PWD}/defaults/plugins/${name}/${name}.sh"; do
        if [ -n "$p" ] && [ -f "$p" ] && [ -r "$p" ]; then
            printf '%s\n' "$p"
            return 0
        fi
    done
    return 1
}

format_md() {
    awk '
        {
            gsub(/\r$/, "")
            sub(/^ /, "\302\240")
            while (gsub(/  /, " \302\240")) {}
            lines[NR] = $0
        }
        END {
            for (i = 1; i <= NR; i++) {
                if (i < NR) printf "%s  \n", lines[i]
                else printf "%s", lines[i]
            }
        }
    '
}

REPO_VAL="${repo_input:-HappyAmos/bashmenu-rs}"
REPO_VAL="${REPO_VAL#"${REPO_VAL%%[![:space:]]*}"}"
REPO_VAL="${REPO_VAL%"${REPO_VAL##*[![:space:]]}"}"
if [ -z "$REPO_VAL" ]; then
    REPO_VAL="HappyAmos/bashmenu-rs"
fi

MODE_VAL="${view_mode:-Rollouts}"
if [ "$MODE_VAL" = "All" ]; then
    WF_ARG="all"
    LIMIT_ARG="10"
else
    WF_ARG="Weekly Friday Release,Nightly Dev Release,Testing Build,Rust Application"
    LIMIT_ARG="6"
fi

if SCRIPT="$(find_plugin gh-actions)"; then
    OUT="$(bash "$SCRIPT" --repo "$REPO_VAL" --workflows "$WF_ARG" --limit "$LIMIT_ARG" 2>/dev/null | format_md)"
    if [ -z "$OUT" ]; then
        OUT="[dim](gh-actions: no output)[/dim]"
    fi
else
    OUT="[red]gh-actions plugin not found[/red]"
fi

NOW="$(date '+%H:%M:%S')"
"$BASHMENU_BIN" --ui-rpc-set-var updated_at "$NOW"
"$BASHMENU_BIN" --ui-rpc-set-var actions_out "$OUT"

AUTO_REFRESH=0
for arg in "$@"; do
    if [ "$arg" = "--auto-refresh" ]; then
        AUTO_REFRESH=1
        break
    fi
done
if [ "$AUTO_REFRESH" -eq 0 ]; then
    "$BASHMENU_BIN" --ui-rpc-toast 1.5 "GitHub Actions updated at $NOW"
fi
```

{run: refresh_actions}

# GitHub Actions — Rollout Monitor

**Updated:** `{id:updated_at}` • **Auto-refresh:** `10s`

<label>Repo:</label> <input type="text" name="repo_input" value="HappyAmos/bashmenu-rs" width="32" />

{radio: id="view_mode": default="Rollouts": layout="horizontal": "Rollouts": "All"}

---

<fieldset>
<legend>Workflow Status</legend>

{id:actions_out}

</fieldset>

---

{button: type="action": text="Refresh Now": action="refresh_actions"}    {button: type="cancel": text="Close"}
