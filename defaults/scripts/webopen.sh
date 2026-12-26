#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: webopen.sh
# DESCRIPTION: Cross-platform web browser launcher wrapper. Opens a specified
#              URL, file, or the default configured web browser (GUI or CLI)
#              with flags to force GUI (--gui) or console/terminal (--tty/tty).
# USAGE:       webopen.sh [options] [url_or_file]
# OPTIONS:     --gui | -g         Force GUI browser launch.
#              --tty | -t | tty   Force terminal/console browser launch.
#              --auto | -a        Auto-detect browser based on session.
#              --help | -h        Display usage summary and exit.
# DEPENDENCIES: none
# OPTIONAL:    terminal-browser, lynx, w3m
# ==============================================================================
# shellcheck disable=SC2015

set -uo pipefail

MODE="auto"
TARGET=""

# Parse flags and arguments
for arg in "$@"; do
    case "$arg" in
        --gui|-g)
            MODE="gui"
            ;;
        --tty|-t|--cli|--console|tty)
            MODE="tty"
            ;;
        --auto|-a)
            MODE="auto"
            ;;
        --help|-h)
            echo "Usage: $(basename "$0") [--gui|--tty|tty] [url_or_file]"
            echo ""
            echo "Options:"
            echo "  --gui, -g                 Force launching a graphical (GUI) browser"
            echo "  --tty, -t, tty, --cli     Force launching a console/terminal (CLI) browser"
            echo "  --auto, -a                Auto-detect browser based on environment (default)"
            echo "  --help, -h                Show this help message"
            exit 0
            ;;
        *)
            if [ -z "$TARGET" ]; then
                TARGET="$arg"
            fi
            ;;
    esac
done

# Format target path or URL if provided
if [ -n "$TARGET" ]; then
    if [ -f "$TARGET" ] || [ -d "$TARGET" ]; then
        # Local file or directory path resolution
        if command -v realpath >/dev/null 2>&1; then
            ABS_PATH="$(realpath "$TARGET")"
        elif command -v readlink >/dev/null 2>&1; then
            ABS_PATH="$(readlink -f "$TARGET" 2>/dev/null || echo "$TARGET")"
        else
            ABS_PATH="$(cd "$(dirname "$TARGET")" && pwd)/$(basename "$TARGET")"
        fi
        TARGET="file://${ABS_PATH}"
    elif [[ ! "$TARGET" =~ ^[a-zA-Z][a-zA-Z0-9+.-]*:// ]] && [[ "$TARGET" != "about:"* ]]; then
        # Standard web domain without scheme prefix (e.g., example.com)
        TARGET="https://${TARGET}"
    fi
fi

# 1. Check configured browser in bashmenu.yml (if set)
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BASHMENU_DIR="$(dirname "$SCRIPT_DIR")"
CONFIG_FILE="${BASHMENU_DIR}/bashmenu.yml"
CFG_BROWSER=""

if [ -f "$CONFIG_FILE" ]; then
    CFG_BROWSER="$(awk '
        /^settings:[[:space:]]*(#.*)?$/ { in_settings = 1; child_indent = -1; next }
        in_settings && /^[^[:space:]#]/ { in_settings = 0; next }
        in_settings && /^[[:space:]]*($|#)/ { next }
        in_settings {
            match($0, /^[[:space:]]+/)
            indent = RLENGTH
            if (child_indent < 0) child_indent = indent
            if (indent == child_indent && $0 ~ /^[[:space:]]+browser:[[:space:]]*/) {
                val = $0
                sub(/^[[:space:]]+browser:[[:space:]]*/, "", val)
                if (val ~ /^"/) {
                    sub(/^"/, "", val)
                    sub(/"[[:space:]]*(#.*)?$/, "", val)
                } else if (val ~ /^'\''/) {
                    sub(/^'\''/, "", val)
                    sub(/'\''[[:space:]]*(#.*)?$/, "", val)
                } else {
                    sub(/[[:space:]]+#.*$/, "", val)
                    sub(/[[:space:]]+$/, "", val)
                }
                if (val != "" && val != "null" && val != "~") {
                    print val
                }
                exit
            }
        }
    ' "$CONFIG_FILE" 2>/dev/null || true)"
fi

# Helper to attempt launching a browser binary
try_launch() {
    local bin="$1"
    bin="${bin/#\~/$HOME}"
    if ! command -v "$bin" >/dev/null 2>&1 && [ ! -x "$bin" ]; then
        return 1
    fi
    if [ -n "$TARGET" ]; then
        "$bin" "$TARGET" 2>/dev/null && exit 0 || return 1
    else
        "$bin" 2>/dev/null && exit 0 || return 1
    fi
}

# Graphical / pixel-capable terminal browsers in priority order
KNOWN_GRAPHICAL_TTY_BROWSERS=(
    "$HOME/.local/bin/terminal-browser"
    terminal-browser
    "$HOME/.local/bin/brow6el"
    brow6el
    carbonyl
)

# Text-only terminal / console browser candidates in priority order
KNOWN_TEXT_TTY_BROWSERS=(
    links
    links2
    lynx
    w3m
    elinks
    edbrowse
)

# Check configured browser overrides once
try_user_browser_overrides() {
    if [ -n "$CFG_BROWSER" ] && [ "$CFG_BROWSER" != "auto" ]; then
        try_launch "$CFG_BROWSER" || true
    fi
    if [ -n "${BROWSER:-}" ] && [ "$BROWSER" != "auto" ]; then
        try_launch "$BROWSER" || true
    fi
}

# Known GUI browser candidates in priority order
KNOWN_GUI_BROWSERS=(
    google-chrome
    google-chrome-stable
    firefox
    firefox-esr
    chromium
    chromium-browser
    brave-browser
    microsoft-edge
    opera
    vivaldi
    midori
    epiphany
    falkon
)

# Function: Launch in TTY / Console mode
launch_tty_mode() {
    # Prefer graphical/pixel-capable terminal browsers over text-only ones
    for tb in "${KNOWN_GRAPHICAL_TTY_BROWSERS[@]}"; do
        try_launch "$tb" || true
    done

    # Check system default CLI alternative (Debian/Ubuntu/etc., usually lynx/w3m)
    if command -v www-browser >/dev/null 2>&1; then
        try_launch www-browser || true
    fi

    # Fallback to text-only terminal browser candidates
    for tb in "${KNOWN_TEXT_TTY_BROWSERS[@]}"; do
        try_launch "$tb" || true
    done

    echo "Error: No terminal/console web browser could be found or launched." >&2
    echo "Please install a terminal browser (e.g., terminal-browser, brow6el, links, lynx, w3m, elinks)." >&2
    exit 1
}

# Function: Launch in GUI mode
launch_gui_mode() {
    # Check macOS
    if [ "$(uname -s)" = "Darwin" ]; then
        if [ -n "$TARGET" ]; then
            open "$TARGET" 2>/dev/null && exit 0 || true
        else
            open -a "Safari" 2>/dev/null && exit 0 || true
            open "https://duckduckgo.com" 2>/dev/null && exit 0 || true
        fi
    fi

    # Check WSL
    if grep -qi microsoft /proc/version 2>/dev/null; then
        local fallback="${TARGET:-https://duckduckgo.com}"
        if command -v wslview >/dev/null 2>&1; then
            wslview "$fallback" 2>/dev/null && exit 0 || true
        fi
        if command -v powershell.exe >/dev/null 2>&1; then
            powershell.exe -NoProfile -Command "Start-Process '$fallback'" 2>/dev/null && exit 0 || true
        fi
        if command -v cmd.exe >/dev/null 2>&1; then
            cmd.exe /c start "" "$fallback" 2>/dev/null && exit 0 || true
        fi
    fi

    # Check Windows (Git Bash / MSYS2)
    case "$(uname -s)" in
        MINGW*|MSYS*|CYGWIN*)
            local fallback="${TARGET:-https://duckduckgo.com}"
            if command -v start >/dev/null 2>&1; then
                start "" "$fallback" 2>/dev/null && exit 0 || true
            elif command -v cmd.exe >/dev/null 2>&1; then
                cmd.exe /c start "" "$fallback" 2>/dev/null && exit 0 || true
            fi
            ;;
    esac

    # Check Android / Termux
    if [ -n "${TERMUX_VERSION:-}" ] || [[ "${PREFIX:-}" == *"/com.termux/"* ]]; then
        local fallback="${TARGET:-https://duckduckgo.com}"
        if command -v termux-open-url >/dev/null 2>&1; then
            termux-open-url "$fallback" 2>/dev/null && exit 0 || true
        fi
        if command -v termux-open >/dev/null 2>&1; then
            termux-open "$fallback" 2>/dev/null && exit 0 || true
        fi
    fi

    # Linux / BSD with Graphical Session
    local has_display=false
    if [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; then
        has_display=true
    fi

    if [ "$has_display" = true ]; then
        # XFCE desktop launcher
        if command -v exo-open >/dev/null 2>&1; then
            if [ -n "$TARGET" ]; then
                exo-open "$TARGET" 2>/dev/null && exit 0 || true
            else
                exo-open --launch WebBrowser 2>/dev/null && exit 0 || true
            fi
        fi

        # System default GUI browser alternative (Debian/Ubuntu/Fedora/openSUSE)
        if command -v x-www-browser >/dev/null 2>&1; then
            try_launch x-www-browser || true
        fi

        # Sensible-browser dispatcher
        if command -v sensible-browser >/dev/null 2>&1; then
            try_launch sensible-browser || true
        fi

        # Desktop URL openers
        if [ -n "$TARGET" ]; then
            if command -v gio >/dev/null 2>&1; then
                gio open "$TARGET" 2>/dev/null && exit 0 || true
            fi
            if command -v xdg-open >/dev/null 2>&1; then
                xdg-open "$TARGET" 2>/dev/null && exit 0 || true
            fi
        else
            if command -v gio >/dev/null 2>&1; then
                gio open "https://duckduckgo.com" 2>/dev/null && exit 0 || true
            fi
            if command -v xdg-open >/dev/null 2>&1; then
                xdg-open "https://duckduckgo.com" 2>/dev/null && exit 0 || true
            fi
        fi

        # Known GUI browser binaries
        for b in "${KNOWN_GUI_BROWSERS[@]}"; do
            try_launch "$b" || true
        done
    fi

    echo "Error: No graphical (GUI) web browser could be found or launched." >&2
    echo "Make sure DISPLAY/WAYLAND_DISPLAY is active, or install a GUI browser (e.g. google-chrome, firefox)." >&2
    exit 1
}

# Check user overrides once before mode dispatch
try_user_browser_overrides

# Dispatch based on selected mode
case "$MODE" in
    gui)
        launch_gui_mode
        ;;
    tty)
        launch_tty_mode
        ;;
    auto)
        # Check if a graphical display is available
        if [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ] || [ "$(uname -s)" = "Darwin" ] || grep -qi microsoft /proc/version 2>/dev/null; then
            # Attempt GUI launch without exiting on failure (to permit TTY fallback)
            ( launch_gui_mode ) 2>/dev/null && exit 0 || true
        fi

        # Fallback to terminal/console mode
        launch_tty_mode
        ;;
esac