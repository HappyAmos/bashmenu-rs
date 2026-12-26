#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: git-pulse.sh
# DESCRIPTION: Cross-platform Git repo radar showing dirty/ahead/behind repos.
# USAGE:       git-pulse.sh [--dirs <dir1,dir2>] [--max <N>] [dir ...]
# CONFIG:      bashmenu.yml -> user.git_dirs (comma/colon-separated, default ~/github)
# DEPENDENCIES:
#   git
# ==============================================================================

set -u

MAX_SHOW=6
CLI_DIRS=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --dirs)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            CLI_DIRS="$1"
            ;;
        --dirs=*)
            CLI_DIRS="${1#*=}"
            ;;
        --max)
            [ "$#" -ge 2 ] || { echo "Missing value for $1" >&2; exit 2; }
            shift
            if [[ "$1" =~ ^[0-9]+$ ]] && [ "$1" -gt 0 ]; then
                MAX_SHOW="$1"
            fi
            ;;
        --max=*)
            val="${1#*=}"
            if [[ "$val" =~ ^[0-9]+$ ]] && [ "$val" -gt 0 ]; then
                MAX_SHOW="$val"
            fi
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--dirs <dir1,dir2>] [--max <N>] [dir ...]"
            exit 0
            ;;
        -*)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
        *)
            if [ -n "$CLI_DIRS" ]; then
                CLI_DIRS="${CLI_DIRS},${1}"
            else
                CLI_DIRS="$1"
            fi
            ;;
    esac
    shift
done

if ! command -v git >/dev/null 2>&1; then
    echo "[dim]Git Pulse: git not installed[/dim]"
    exit 0
fi

# Read user.git_dirs from bashmenu.yml if not provided via CLI or env
RAW_DIRS="$CLI_DIRS"
if [ -z "$RAW_DIRS" ] && [ -n "${BASHMENU_GIT_DIRS:-}" ]; then
    RAW_DIRS="$BASHMENU_GIT_DIRS"
fi
if [ -z "$RAW_DIRS" ]; then
    CFG_FILE="${BASHMENU_CONFIG:-$HOME/.config/bashmenu/bashmenu.yml}"
    if [ -r "$CFG_FILE" ]; then
        RAW_DIRS=$(awk '
            /^[[:space:]]*#/ {next}
            /^user:/ {in_user=1; next}
            /^[a-zA-Z0-9_-]+:/ {in_user=0}
            in_user && /^[[:space:]]+git_dirs:[[:space:]]*/ {
                sub(/^[[:space:]]+git_dirs:[[:space:]]*/, "");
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

# Fallback search roots when unconfigured
ROOT_DIRS=()
if [ -n "$RAW_DIRS" ]; then
    IFS=',:' read -r -a raw_arr <<< "$RAW_DIRS"
    for entry in "${raw_arr[@]}"; do
        # Trim whitespace
        entry="${entry#"${entry%%[![:space:]]*}"}"
        entry="${entry%"${entry##*[![:space:]]}"}"
        [ -z "$entry" ] && continue
        case "$entry" in
            "~")   entry="$HOME" ;;
            "~/"*) entry="$HOME/${entry#~/}" ;;
        esac
        [ -d "$entry" ] && ROOT_DIRS+=("$entry")
    done
else
    for fallback in "$HOME/github" "$HOME/projects" "$HOME/src" "$HOME/code" "$HOME/dev"; do
        if [ -d "$fallback" ]; then
            ROOT_DIRS+=("$fallback")
            break
        fi
    done
fi

if [ "${#ROOT_DIRS[@]}" -eq 0 ]; then
    echo "[dim]Git Pulse: no repo directory found[/dim]"
    exit 0
fi

# Collect unique git repos (root itself if .git exists, otherwise depth-1 children)
REPOS=()
SEEN_REPOS=$'\n'
add_repo_if_new() {
    local cand="$1" resolved
    resolved="$(cd -P "$cand" 2>/dev/null && pwd)" || resolved="$cand"
    case "$SEEN_REPOS" in
        *$'\n'"$resolved"$'\n'*) return 0 ;;
    esac
    SEEN_REPOS="${SEEN_REPOS}${resolved}"$'\n'
    REPOS+=("$resolved")
}

for root in "${ROOT_DIRS[@]}"; do
    if [ -e "$root/.git" ]; then
        add_repo_if_new "$root"
    else
        for sub in "$root"/*; do
            [ -d "$sub" ] || continue
            [ -e "$sub/.git" ] && add_repo_if_new "$sub"
        done
    fi
done

TOTAL_REPOS="${#REPOS[@]}"
if [ "$TOTAL_REPOS" -eq 0 ]; then
    echo "[dim]Git Pulse: no git repos found[/dim]"
    exit 0
fi

DIRTY_LINES=()
for repo in "${REPOS[@]}"; do
    name="$(basename -- "$repo")"
    branch="$(git -C "$repo" symbolic-ref --short HEAD 2>/dev/null || git -C "$repo" rev-parse --short HEAD 2>/dev/null || echo "detached")"

    # Count uncommitted changes (staged, modified, untracked) without taking optional index locks
    status_out="$(git -C "$repo" --no-optional-locks status --porcelain=v1 2>/dev/null || true)"
    dirty_count=0
    if [ -n "$status_out" ]; then
        dirty_count="$(printf '%s\n' "$status_out" | wc -l | tr -d '[:space:]')"
    fi

    # Ahead / behind upstream (local refs only, no network)
    ahead=0
    behind=0
    ab_out="$(git -C "$repo" rev-list --left-right --count 'HEAD...@{upstream}' 2>/dev/null || true)"
    if [ -n "$ab_out" ]; then
        read -r ahead behind <<< "$ab_out"
        ahead="${ahead:-0}"
        behind="${behind:-0}"
    fi

    if [ "$dirty_count" -gt 0 ] || [ "$ahead" -gt 0 ] || [ "$behind" -gt 0 ]; then
        parts=""
        [ "$dirty_count" -gt 0 ] && parts="${parts} [color=yellow]*${dirty_count}[/color]"
        [ "$ahead" -gt 0 ] && parts="${parts} [color=green]+${ahead}[/color]"
        [ "$behind" -gt 0 ] && parts="${parts} [color=red]-${behind}[/color]"
        DIRTY_LINES+=("[color=yellow]●[/color] [b]${name}[/b] [dim](${branch})[/dim]${parts}")
    fi
done

DIRTY_COUNT="${#DIRTY_LINES[@]}"
if [ "$DIRTY_COUNT" -eq 0 ]; then
    repo_word="repos"
    [ "$TOTAL_REPOS" -eq 1 ] && repo_word="repo"
    echo "[color=green]●[/color] [b]Git Pulse[/b]: all ${TOTAL_REPOS} ${repo_word} clean"
    exit 0
fi

shown=0
for line in "${DIRTY_LINES[@]}"; do
    if [ "$shown" -ge "$MAX_SHOW" ]; then
        remaining=$((DIRTY_COUNT - shown))
        echo "[dim]… +${remaining} more dirty repo(s)[/dim]"
        break
    fi
    echo "$line"
    shown=$((shown + 1))
done
