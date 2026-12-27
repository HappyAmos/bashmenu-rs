#!/usr/bin/env -S bashmenu --imh
---
title: "System Snapshot — {user}@{host}"
interactive: true
width: 100%
height: 100%
refresh: 5
---

```bashmenu-bash: id="refresh_snapshot"
#!/usr/bin/env bash
set -u
[ -n "${BASHMENU_BIN:-}" ] || exit 1

TMP_DIR="$(mktemp -d)" || exit 1
cleanup() {
    local pids
    pids="$(jobs -p 2>/dev/null || true)"
    if [ -n "$pids" ]; then
        kill $pids 2>/dev/null || true
        wait $pids 2>/dev/null || true
    fi
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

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

run_plugin() {
    local out_file="$1"
    local name="$2"
    shift 2
    local script
    if script="$(find_plugin "$name")"; then
        if command -v timeout >/dev/null 2>&1; then
            timeout 10 bash "$script" "$@" 2>/dev/null | format_md > "$out_file"
        else
            bash "$script" "$@" 2>/dev/null | format_md > "$out_file"
        fi
        if [ ! -s "$out_file" ]; then
            printf '[dim](%s: no data)[/dim]' "$name" > "$out_file"
        fi
    else
        printf '[dim](%s plugin not found)[/dim]' "$name" > "$out_file"
    fi
}

SORT_VAL="cpu"
case "${proc_sort:-CPU}" in
    MEM|mem|RAM|ram) SORT_VAL="mem" ;;
esac

run_plugin "$TMP_DIR/vitals"   vitals &
run_plugin "$TMP_DIR/weather"  weather &
run_plugin "$TMP_DIR/sysinfo"  sys-info &
run_plugin "$TMP_DIR/storage"  storage --limit 8 &
run_plugin "$TMP_DIR/memory"   memory &
run_plugin "$TMP_DIR/gpu"      gpu &
run_plugin "$TMP_DIR/procs"    top-procs --limit 10 --sort "$SORT_VAL" &
run_plugin "$TMP_DIR/watchdog" watchdog &
run_plugin "$TMP_DIR/peers"    peers &
run_plugin "$TMP_DIR/gitpulse" git-pulse --max 8 &
run_plugin "$TMP_DIR/notes"    notes-digest --limit 8 &
run_plugin "$TMP_DIR/alerts"   sys-alerts --limit 8 &
wait

NOW="$(date '+%H:%M:%S')"
"$BASHMENU_BIN" --ui-rpc-set-var updated_at   "$NOW"
"$BASHMENU_BIN" --ui-rpc-set-var vitals_out   "$(cat "$TMP_DIR/vitals")"
"$BASHMENU_BIN" --ui-rpc-set-var weather_out  "$(cat "$TMP_DIR/weather")"
"$BASHMENU_BIN" --ui-rpc-set-var sysinfo_out  "$(cat "$TMP_DIR/sysinfo")"
"$BASHMENU_BIN" --ui-rpc-set-var storage_out  "$(cat "$TMP_DIR/storage")"
"$BASHMENU_BIN" --ui-rpc-set-var memory_out   "$(cat "$TMP_DIR/memory")"
"$BASHMENU_BIN" --ui-rpc-set-var gpu_out      "$(cat "$TMP_DIR/gpu")"
"$BASHMENU_BIN" --ui-rpc-set-var procs_out    "$(cat "$TMP_DIR/procs")"
"$BASHMENU_BIN" --ui-rpc-set-var notes_out    "$(cat "$TMP_DIR/notes")"
"$BASHMENU_BIN" --ui-rpc-set-var alerts_out   "$(cat "$TMP_DIR/alerts")"

if [ "${show_dev_ops:-true}" = "true" ]; then
    DEV_BLOCK="$(printf '%s  \n%s  \n%s' \
        "$(cat "$TMP_DIR/watchdog")" \
        "$(cat "$TMP_DIR/peers")" \
        "$(cat "$TMP_DIR/gitpulse")")"
    "$BASHMENU_BIN" --ui-rpc-set-var devops_section "$DEV_BLOCK"
else
    "$BASHMENU_BIN" --ui-rpc-set-var devops_section "[dim](hidden — check 'Show Dev & Ops' and click Refresh)[/dim]"
fi

AUTO_REFRESH=0
for arg in "$@"; do
    if [ "$arg" = "--auto-refresh" ]; then
        AUTO_REFRESH=1
        break
    fi
done
if [ "$AUTO_REFRESH" -eq 0 ]; then
    "$BASHMENU_BIN" --ui-rpc-toast 1.5 "Snapshot updated at $NOW"
fi
```

{run: refresh_snapshot}

# System Snapshot — {user}@{host}

**IP:** {localip} • **Bat:** {battery} ({battery_status}) • **Theme:** {theme} • **Display:** {color_mode} ({window_width}x{window_height}) • **Updated:** `{id:updated_at}`

{radio: id="proc_sort": default="CPU": layout="horizontal": "CPU": "MEM"}
{checkbox: id="show_dev_ops": label="Show Dev & Ops (Watchdog, Peers, Git Pulse)": checked=true}

---

## Vitals, Weather & Identity

{id:vitals_out}

{id:weather_out}

{id:sysinfo_out}

---

## Storage, Memory & GPU

{id:storage_out}

{id:memory_out}

{id:gpu_out}

---

## Top Processes

{id:procs_out}

---

## Dev & Ops

{id:devops_section}

---

## Notes & System Alerts

{id:notes_out}

{id:alerts_out}

---

{button: type="action": text="Refresh": action="refresh_snapshot"}    {button: type="cancel": text="Close"}
