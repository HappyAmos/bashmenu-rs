#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: gh-actions.sh
# DESCRIPTION: GitHub Actions workflow status monitor using a single gh CLI call.
# USAGE:       gh-actions.sh [--repo <owner/repo>] [--workflows <csv|all>]
#                            [--limit <N>] [--title <text>]
# DEPENDENCIES:
#   gh
# ==============================================================================

set -u

REPO="${BASHMENU_PLUGIN_REPO:-}"
WORKFLOWS="${BASHMENU_PLUGIN_WORKFLOWS:-all}"
LIMIT="${BASHMENU_PLUGIN_LIMIT:-6}"
TITLE="${BASHMENU_PLUGIN_TITLE:-}"

if ! [[ "$LIMIT" =~ ^[0-9]+$ ]] || [ "$LIMIT" -lt 1 ] || [ "$LIMIT" -gt 20 ]; then
    LIMIT=6
fi

while [ "$#" -gt 0 ]; do
    case "$1" in
        --repo)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            REPO="$1"
            ;;
        --repo=*)
            REPO="${1#*=}"
            ;;
        --workflows)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            WORKFLOWS="$1"
            ;;
        --workflows=*)
            WORKFLOWS="${1#*=}"
            ;;
        --limit)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            if [[ "$1" =~ ^[0-9]+$ ]] && [ "$1" -ge 1 ] && [ "$1" -le 20 ]; then
                LIMIT="$1"
            fi
            ;;
        --limit=*)
            val="${1#*=}"
            if [[ "$val" =~ ^[0-9]+$ ]] && [ "$val" -ge 1 ] && [ "$val" -le 20 ]; then
                LIMIT="$val"
            fi
            ;;
        --title)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            TITLE="$1"
            ;;
        --title=*)
            TITLE="${1#*=}"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--repo <owner/repo>] [--workflows <csv|all>] [--limit <N>] [--title <text>]"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

# Strip surrounding whitespace
trim() {
    local s="$1"
    s="${s#"${s%%[![:space:]]*}"}"
    s="${s%"${s##*[![:space:]]}"}"
    printf '%s' "$s"
}

# Bash 3.2-safe ASCII lowercasing (matches jq's ascii_downcase)
to_lower() {
    printf '%s' "$1" | LC_ALL=C tr '[:upper:]' '[:lower:]'
}

# Escape '[' for BashMenu BBCode (bbcode.rs only unescapes '\[', not '\]')
# and flatten CR/LF so untrusted strings stay single-line.
escape_bb() {
    local s="$1"
    local out=""
    s="${s//$'\r'/}"
    s="${s//$'\n'/ }"
    while [[ "$s" == *"["* ]]; do
        out+="${s%%\[*}\["
        s="${s#*\[}"
    done
    out+="$s"
    printf '%s' "$out"
}

# Flatten CR/LF, truncate raw string to max visual chars, and return padded BBCode-escaped text.
format_col() {
    local vis="$1"
    local width="$2"
    local pad_len escaped pad=""
    vis="${vis//$'\r'/}"
    vis="${vis//$'\n'/ }"
    if [ "${#vis}" -gt "$width" ]; then
        vis="${vis:0:$(( width - 1 ))}…"
    fi
    pad_len=$(( width - ${#vis} ))
    if [ "$pad_len" -gt 0 ]; then
        printf -v pad '%*s' "$pad_len" ''
    fi
    escaped="$(escape_bb "$vis")"
    printf '%s%s' "$escaped" "$pad"
}

relative_age() {
    local iso="$1"
    local now ts diff
    now="$(date +%s 2>/dev/null || echo 0)"
    ts="$(date -d "$iso" +%s 2>/dev/null || true)"
    if [ -z "$ts" ]; then
        ts="$(date -j -u -f "%Y-%m-%dT%H:%M:%SZ" "$iso" +%s 2>/dev/null || echo 0)"
    fi
    if [ "$now" -le 0 ] || [ "$ts" -le 0 ]; then
        printf '%s' "${iso%T*}"
        return
    fi
    diff=$(( now - ts ))
    if [ "$diff" -lt 0 ]; then
        diff=0
    fi
    if [ "$diff" -lt 60 ]; then
        printf '%ds ago' "$diff"
    elif [ "$diff" -lt 3600 ]; then
        printf '%dm ago' "$(( diff / 60 ))"
    elif [ "$diff" -lt 86400 ]; then
        printf '%dh ago' "$(( diff / 3600 ))"
    else
        printf '%dd ago' "$(( diff / 86400 ))"
    fi
}

run_gh() {
    if command -v timeout >/dev/null 2>&1; then
        GH_PAGER="" timeout 8 gh "$@"
    else
        GH_PAGER="" gh "$@"
    fi
}

if ! command -v gh >/dev/null 2>&1; then
    echo "[dim]GH Actions: gh CLI not installed[/dim]"
    exit 0
fi

REPO="$(trim "$REPO")"
WORKFLOWS="$(trim "$WORKFLOWS")"
TITLE="$(trim "$TITLE")"

if [ -z "$REPO" ]; then
    REPO="$(run_gh repo view --json nameWithOwner --jq '.nameWithOwner' 2>/dev/null || true)"
    REPO="$(trim "$REPO")"
fi

if [ -z "$REPO" ]; then
    echo "[dim]GH Actions: set data-repo=\"owner/repo\"[/dim]"
    exit 0
fi

# Validate owner/repo shape (no leading '-', no '..', no spaces/flags)
if ! [[ "$REPO" =~ ^[A-Za-z0-9_][A-Za-z0-9._-]*/[A-Za-z0-9_][A-Za-z0-9._-]*$ ]] || [[ "$REPO" == *".."* ]]; then
    printf '[red]GH Actions:[/red] [dim]invalid repo "%s"[/dim]\n' "$(escape_bb "$REPO")"
    exit 0
fi

if [ -z "$TITLE" ]; then
    TITLE="$REPO"
fi

# Use ASCII Unit Separator (\u001f) instead of tabs so Bash `IFS` never collapses
# empty interior fields (e.g., blank `conclusion` on queued/in_progress runs).
JQ_FILTER='
  group_by((.workflowName // "") | ascii_downcase)
  | map(sort_by(.updatedAt) | last)
  | sort_by(.updatedAt)
  | reverse
  | .[]
  | [
      (.workflowName // ""),
      (.status // ""),
      (.conclusion // ""),
      (.headBranch // ""),
      (.updatedAt // "")
    ]
  | map(gsub("[\t\r\n\u001f]"; " "))
  | join("\u001f")
'

ERR_FILE="$(mktemp)" || exit 1
cleanup() {
    rm -f "$ERR_FILE"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

RAW_OUT=""
if ! RAW_OUT="$(run_gh run list -R "$REPO" --limit 100 \
    --json workflowName,status,conclusion,headBranch,updatedAt \
    --jq "$JQ_FILTER" 2>"$ERR_FILE")"; then
    if grep -qiE 'not logged|auth login|authentication' "$ERR_FILE" 2>/dev/null; then
        echo "[yellow]GH Actions:[/yellow] [dim]run 'gh auth login' first[/dim]"
    else
        printf '[red]GH Actions:[/red] [dim]unavailable (%s)[/dim]\n' "$(escape_bb "$REPO")"
    fi
    exit 0
fi

printf '[bold][cyan]GH Actions[/cyan][/bold] [dim](%s)[/dim]\n' "$(escape_bb "$TITLE")"

if [ -z "$RAW_OUT" ]; then
    echo "[dim]  No workflow runs found[/dim]"
    exit 0
fi

# Parallel indexed arrays (Bash 3.2-compatible for stock macOS)
WF_KEYS=()
WF_NAMES=()
WF_STATUSES=()
WF_CONCLS=()
WF_BRANCHES=()
WF_UPDATEDS=()
WF_IDX=-1

find_wf_index() {
    local target="$1"
    local i
    WF_IDX=-1
    for (( i = 0; i < ${#WF_KEYS[@]}; i++ )); do
        if [ "${WF_KEYS[$i]}" = "$target" ]; then
            WF_IDX="$i"
            return 0
        fi
    done
    return 1
}

while IFS=$'\x1f' read -r wf_name wf_status wf_concl wf_branch wf_updated; do
    [ -n "$wf_name" ] || continue
    key="$(to_lower "$wf_name")"
    if find_wf_index "$key"; then
        continue
    fi
    WF_KEYS+=("$key")
    WF_NAMES+=("$wf_name")
    WF_STATUSES+=("$wf_status")
    WF_CONCLS+=("$wf_concl")
    WF_BRANCHES+=("$wf_branch")
    WF_UPDATEDS+=("$wf_updated")
done <<< "$RAW_OUT"

render_row() {
    local name="$1"
    local status="$2"
    local concl="$3"
    local branch="$4"
    local updated="$5"
    local icon state_lbl color age name_col safe_branch

    name_col="$(format_col "$name" 22)"
    safe_branch="$(escape_bb "$branch")"
    age="$(relative_age "$updated")"

    if [ "$status" != "completed" ]; then
        icon="●"
        color="yellow"
        state_lbl="${status//_/ }"
    else
        case "$concl" in
            success)
                icon="✓"
                color="green"
                state_lbl="ok"
                ;;
            failure|timed_out|startup_failure)
                icon="✗"
                color="red"
                state_lbl="${concl//_/ }"
                ;;
            cancelled|skipped|neutral)
                icon="⊘"
                color="dim"
                state_lbl="$concl"
                ;;
            *)
                icon="?"
                color="yellow"
                state_lbl="${concl:-unknown}"
                ;;
        esac
    fi

    printf '[%s]%s[/%s] %s [%s]%-15s[/%s] [dim]%s • %s[/dim]\n' \
        "$color" "$icon" "$color" \
        "$name_col" \
        "$color" "$state_lbl" "$color" \
        "$safe_branch" "$age"
}

SHOWN=0
WORKFLOWS_LOWER="$(to_lower "$WORKFLOWS")"
if [ -z "$WORKFLOWS" ] || [ "$WORKFLOWS_LOWER" = "all" ]; then
    for (( i = 0; i < ${#WF_KEYS[@]}; i++ )); do
        [ "$SHOWN" -lt "$LIMIT" ] || break
        render_row \
            "${WF_NAMES[$i]}" \
            "${WF_STATUSES[$i]}" \
            "${WF_CONCLS[$i]}" \
            "${WF_BRANCHES[$i]}" \
            "${WF_UPDATEDS[$i]}"
        SHOWN=$(( SHOWN + 1 ))
    done
else
    IFS=',' read -r -a REQ_LIST <<< "$WORKFLOWS"
    for (( i = 0; i < ${#REQ_LIST[@]}; i++ )); do
        [ "$SHOWN" -lt "$LIMIT" ] || break
        req="$(trim "${REQ_LIST[$i]}")"
        [ -n "$req" ] || continue
        key="$(to_lower "$req")"
        if find_wf_index "$key"; then
            render_row \
                "${WF_NAMES[$WF_IDX]}" \
                "${WF_STATUSES[$WF_IDX]}" \
                "${WF_CONCLS[$WF_IDX]}" \
                "${WF_BRANCHES[$WF_IDX]}" \
                "${WF_UPDATEDS[$WF_IDX]}"
        else
            printf '[dim]○ %s no recent runs[/dim]\n' "$(format_col "$req" 22)"
        fi
        SHOWN=$(( SHOWN + 1 ))
    done
fi

if [ "$SHOWN" -eq 0 ]; then
    echo "[dim]  No matching workflows[/dim]"
fi
