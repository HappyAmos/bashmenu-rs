#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: peers.sh
# DESCRIPTION: Cross-platform active SSH sessions, Tailscale peers, & LAN hosts.
# USAGE:       peers.sh [--hosts "nas,192.168.1.10"] [--max-ts <N>]
# CONFIG:      bashmenu.yml -> user.peers_hosts (comma-separated LAN hosts/IPs)
# DEPENDENCIES: none
# OPTIONAL:    tailscale, ss, ping
# ==============================================================================

set -u

CLI_HOSTS=""
MAX_TS=6

while [ "$#" -gt 0 ]; do
    case "$1" in
        --hosts)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            CLI_HOSTS="$1"
            ;;
        --hosts=*)
            CLI_HOSTS="${1#*=}"
            ;;
        --max-ts)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            if [[ "$1" =~ ^[0-9]+$ ]] && [ "$1" -gt 0 ]; then
                MAX_TS="$1"
            fi
            ;;
        --max-ts=*)
            val="${1#*=}"
            if [[ "$val" =~ ^[0-9]+$ ]] && [ "$val" -gt 0 ]; then
                MAX_TS="$val"
            fi
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--hosts \"nas,192.168.1.10\"] [--max-ts <N>]"
            exit 0
            ;;
        -*)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
        *)
            if [ -n "$CLI_HOSTS" ]; then
                CLI_HOSTS="${CLI_HOSTS},${1}"
            else
                CLI_HOSTS="$1"
            fi
            ;;
    esac
    shift
done

RAW_HOSTS="$CLI_HOSTS"
if [ -z "$RAW_HOSTS" ] && [ -n "${BASHMENU_PEERS_HOSTS:-}" ]; then
    RAW_HOSTS="$BASHMENU_PEERS_HOSTS"
fi
if [ -z "$RAW_HOSTS" ]; then
    CFG_FILE="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
    if [ -r "$CFG_FILE" ]; then
        RAW_HOSTS=$(awk '
            /^[[:space:]]*#/ {next}
            /^user:/ {in_user=1; next}
            /^[a-zA-Z0-9_-]+:/ {in_user=0}
            in_user && /^[[:space:]]+peers_hosts:[[:space:]]*/ {
                sub(/^[[:space:]]+peers_hosts:[[:space:]]*/, "");
                sub(/[[:space:]]+#.*/, "");
                gsub(/^[[:space:]]+|[[:space:]]+$/, "");
                sq = sprintf("%c", 39);
                if (length($0) >= 2 &&
                    ((substr($0,1,1) == "\"" && substr($0,length($0),1) == "\"") ||
                     (substr($0,1,1) == sq && substr($0,length($0),1) == sq))) {
                    $0 = substr($0, 2, length($0) - 2);
                }
                print; exit
            }' "$CFG_FILE" 2>/dev/null || true)
    fi
fi

OS_TYPE="$(uname -s 2>/dev/null || echo Unknown)"
LINES=()

# --- 1. Active SSH / Remote Sessions ---
SSH_SESSIONS=()
if command -v who >/dev/null 2>&1; then
    while IFS= read -r sess; do
        [ -n "$sess" ] && SSH_SESSIONS+=("$sess")
    done < <(who 2>/dev/null | awk '
        /\([^)]+\)/ {
            user = $1
            if (match($0, /\([^)]+\)/)) {
                host = substr($0, RSTART + 1, RLENGTH - 2)
                # Ignore local X11/Wayland/tmux/console pseudo-hosts
                if (host !~ /^:/ && host != "local" && host != "console" && host !~ /^tmux/) {
                    print user "@" host
                }
            }
        }' | sort -u)
fi

if [ "${#SSH_SESSIONS[@]}" -gt 0 ]; then
    ssh_preview=""
    count=0
    for s in "${SSH_SESSIONS[@]}"; do
        if [ "$count" -lt 3 ]; then
            [ -n "$ssh_preview" ] && ssh_preview="${ssh_preview}, "
            ssh_preview="${ssh_preview}${s}"
        fi
        count=$((count + 1))
    done
    extra=""
    [ "$count" -gt 3 ] && extra=" +$((count - 3))"
    LINES+=("[b]SSH:[/b] [color=green]${count}[/color] (${ssh_preview}${extra})")
else
    # Fallback check for established inbound SSH sockets when utmp is empty
    ssh_sock_count=0
    if command -v ss >/dev/null 2>&1; then
        ssh_sock_count="$(ss -tnH state established '( sport = :22 )' 2>/dev/null | wc -l | tr -d '[:space:]')"
    fi
    if [ "${ssh_sock_count:-0}" -gt 0 ]; then
        LINES+=("[b]SSH:[/b] [color=green]${ssh_sock_count}[/color] active")
    else
        LINES+=("[b]SSH:[/b] [dim]none[/dim]")
    fi
fi

# --- 2. Tailscale Peers (only when tailscale CLI is present and daemon responds) ---
if command -v tailscale >/dev/null 2>&1; then
    ts_out=""
    if command -v timeout >/dev/null 2>&1; then
        ts_out="$(timeout 2 tailscale status --self=false 2>/dev/null || true)"
    else
        ts_out="$(tailscale status --self=false 2>/dev/null || true)"
    fi

    if [ -n "$ts_out" ]; then
        TS_ONLINE=()
        while IFS= read -r peer_name; do
            [ -n "$peer_name" ] && TS_ONLINE+=("$peer_name")
        done < <(printf '%s\n' "$ts_out" | awk '
            /^[[:space:]]*#/ || NF < 5 { next }
            $1 ~ /^[0-9a-fA-F.:]+$/ && $5 !~ /^offline/ {
                split($2, parts, ".")
                if (parts[1] != "") print parts[1]
            }' | sort -u)

        if [ "${#TS_ONLINE[@]}" -gt 0 ]; then
            ts_row=""
            shown=0
            for p in "${TS_ONLINE[@]}"; do
                if [ "$shown" -ge "$MAX_TS" ]; then
                    ts_row="${ts_row} [dim]+$((${#TS_ONLINE[@]} - shown))[/dim]"
                    break
                fi
                [ -n "$ts_row" ] && ts_row="${ts_row}  "
                ts_row="${ts_row}[color=green]●[/color] ${p}"
                shown=$((shown + 1))
            done
            LINES+=("[b]TS:[/b] ${ts_row}")
        fi
    fi
fi

# --- 3. Configured LAN Hosts (parallel 1-second ping probes) ---
if [ -n "$RAW_HOSTS" ] && ! command -v ping >/dev/null 2>&1; then
    LINES+=("[b]LAN:[/b] [dim]ping not installed[/dim]")
elif [ -n "$RAW_HOSTS" ] && command -v ping >/dev/null 2>&1; then
    TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/bm-peers.XXXXXX" 2>/dev/null || true)"
    if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
        trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
        run_ping() {
            if command -v timeout >/dev/null 2>&1; then
                timeout 2 "$@"
            else
                "$@"
            fi
        }

        HOST_LIST=()
        IFS=',' read -r -a host_arr <<< "$RAW_HOSTS"
        idx=0
        for h in "${host_arr[@]}"; do
            [ "$idx" -ge 16 ] && break
            h="${h#"${h%%[![:space:]]*}"}"
            h="${h%"${h##*[![:space:]]}"}"
            [ -z "$h" ] && continue
            # Reject leading dashes and allow only safe hostname/IP characters
            case "$h" in
                -*|*[!a-zA-Z0-9._:-]*) continue ;;
            esac
            HOST_LIST+=("$h")
            (
                ok=1
                case "$OS_TYPE" in
                    Darwin|FreeBSD)
                        run_ping ping -c 1 -W 1000 -- "$h" >/dev/null 2>&1 && ok=0
                        ;;
                    OpenBSD|NetBSD)
                        run_ping ping -c 1 -w 1 -- "$h" >/dev/null 2>&1 && ok=0
                        ;;
                    *)
                        run_ping ping -c 1 -W 1 -- "$h" >/dev/null 2>&1 && ok=0
                        ;;
                esac
                printf '%d' "$ok" > "$TMP_DIR/$idx"
            ) &
            idx=$((idx + 1))
        done
        wait

        if [ "${#HOST_LIST[@]}" -gt 0 ]; then
            lan_row=""
            i=0
            for h in "${HOST_LIST[@]}"; do
                res="$(cat "$TMP_DIR/$i" 2>/dev/null || echo 1)"
                [ -n "$lan_row" ] && lan_row="${lan_row}  "
                if [ "$res" = "0" ]; then
                    lan_row="${lan_row}[color=green]●[/color] ${h}"
                else
                    lan_row="${lan_row}[color=red]●[/color] [dim]${h}[/dim]"
                fi
                i=$((i + 1))
            done
            LINES+=("[b]LAN:[/b] ${lan_row}")
        fi
    fi
fi

for line in "${LINES[@]}"; do
    echo "$line"
done
