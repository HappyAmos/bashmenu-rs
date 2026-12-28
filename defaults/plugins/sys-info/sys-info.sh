#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: sys-info.sh
# DESCRIPTION: Cross-platform OS, kernel, architecture, and shell environment
#              summary (zero external dependencies).
# USAGE:       sys-info.sh
# DEPENDENCIES: none
# ==============================================================================

set -u

while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h)
            echo "Usage: $(basename "$0")"
            exit 0
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
    shift
done

trim() {
    local s="$1"
    s="${s#"${s%%[![:space:]]*}"}"
    s="${s%"${s##*[![:space:]]}"}"
    printf '%s' "$s"
}

escape_bb() {
    local s="$1" out=""
    s="${s//$'\r'/}"
    s="${s//$'\n'/ }"
    while [[ "$s" == *"["* ]]; do
        out+="${s%%\[*}\["
        s="${s#*\[}"
    done
    printf '%s%s' "$out" "$s"
}

detect_os() {
    local os_name=""
    if [ -r /etc/os-release ]; then
        os_name="$(awk -F= '
            function unquote(v) {
                sub(/^[[:space:]]+/, "", v)
                sub(/[[:space:]]+$/, "", v)
                if (length(v) >= 2 && substr(v, 1, 1) == "\"" && substr(v, length(v), 1) == "\"") {
                    v = substr(v, 2, length(v) - 2)
                } else if (length(v) >= 2 && substr(v, 1, 1) == sprintf("%c", 39) && substr(v, length(v), 1) == sprintf("%c", 39)) {
                    v = substr(v, 2, length(v) - 2)
                }
                return v
            }
            $1 == "PRETTY_NAME" { pretty = unquote(substr($0, index($0, "=") + 1)) }
            $1 == "NAME"        { name   = unquote(substr($0, index($0, "=") + 1)) }
            $1 == "VERSION_ID"  { ver    = unquote(substr($0, index($0, "=") + 1)) }
            END {
                if (pretty != "") print pretty
                else if (name != "" && ver != "") print name " " ver
                else if (name != "") print name
            }
        ' /etc/os-release 2>/dev/null || true)"
    elif command -v sw_vers >/dev/null 2>&1; then
        local prod ver
        prod="$(sw_vers -productName 2>/dev/null || true)"
        ver="$(sw_vers -productVersion 2>/dev/null || true)"
        if [ -n "$prod" ]; then
            os_name="${prod}${ver:+ $ver}"
        fi
    fi

    if [ -z "$os_name" ]; then
        os_name="$(uname -s 2>/dev/null || echo "Unknown OS")"
    fi
    printf '%s' "$os_name"
}

OS_NAME="$(detect_os)"
KERNEL_SYS="$(trim "$(uname -s 2>/dev/null || true)")"
KERNEL_REL="$(trim "$(uname -r 2>/dev/null || true)")"
ARCH="$(trim "$(uname -m 2>/dev/null || true)")"

KERNEL_STR="$(trim "${KERNEL_SYS} ${KERNEL_REL}")"
[ -n "$KERNEL_STR" ] || KERNEL_STR="unknown"
[ -n "$ARCH" ] && KERNEL_STR="${KERNEL_STR} (${ARCH})"

RAW_SHELL="$(trim "${SHELL:-}")"
while [[ "$RAW_SHELL" == */ && "$RAW_SHELL" != "/" ]]; do
    RAW_SHELL="${RAW_SHELL%/}"
done
SHELL_NAME="${RAW_SHELL##*/}"
[ -n "$SHELL_NAME" ] || SHELL_NAME="unknown"

TRIM_VISUAL="$(trim "${VISUAL:-}")"
TRIM_EDITOR="$(trim "${EDITOR:-}")"
RAW_EDITOR="${TRIM_VISUAL:-$TRIM_EDITOR}"
if [ -n "$RAW_EDITOR" ]; then
    EDITOR_BIN="${RAW_EDITOR%%[[:space:]]*}"
    while [[ "$EDITOR_BIN" == */ && "$EDITOR_BIN" != "/" ]]; do
        EDITOR_BIN="${EDITOR_BIN%/}"
    done
    EDITOR_NAME="${EDITOR_BIN##*/}"
    [ -n "$EDITOR_NAME" ] || EDITOR_NAME="$RAW_EDITOR"
else
    EDITOR_NAME="unset"
fi

TERM_NAME="$(trim "${TERM:-}")"
[ -n "$TERM_NAME" ] || TERM_NAME="unknown"

OS_ESC="$(escape_bb "$OS_NAME")"
KERNEL_ESC="$(escape_bb "$KERNEL_STR")"
SHELL_ESC="$(escape_bb "$SHELL_NAME")"
EDITOR_ESC="$(escape_bb "$EDITOR_NAME")"
TERM_ESC="$(escape_bb "$TERM_NAME")"

printf '[b]System:[/b] %s  •  [dim]%s[/dim]\n' "$OS_ESC" "$KERNEL_ESC"
printf '[b]Env:[/b] %s  •  [b]Editor:[/b] %s  •  [b]Term:[/b] %s\n' "$SHELL_ESC" "$EDITOR_ESC" "$TERM_ESC"
