#!/usr/bin/env bash
# ==============================================================================
# SCRIPT: get_term_em.sh
# DESCRIPTION: Detects the active terminal emulator (or SSH / bare Linux TTY
#              fallback) by walking the parent process tree.
# USAGE:       get_term_em.sh
# DEPENDENCIES: none
# ==============================================================================

# Detect the active terminal emulator (or SSH / bare Linux TTY fallback)
if [ -n "${SSH_CONNECTION:-}${SSH_CLIENT:-}${SSH_TTY:-}" ]; then
    term_hint="${TERM_PROGRAM:-${TERM:-unknown}}"
    echo "SSH (${term_hint})"
    exit 0
fi

BMTERM=""
p=$$
while [ "$p" -gt 1 ]; do
    c=$(ps -o comm= -p "$p" 2>/dev/null | awk -F/ '{print $NF}' | tr -d ' -')
    case "$c" in
        ""|sh|bash|zsh|fish|dash|ash|ksh|csh|tcsh|nu|pwsh|tmux*|screen|sshd*|sudo|su|login|timeout|env|nohup|strace|gdb|lldb|cargo)
            ;;
        *)
            if [ "$p" -ne "$$" ] && [ "$p" -ne "$PPID" ]; then
                BMTERM="$c"
                break
            fi
            ;;
    esac
    p=$(ps -o ppid= -p "$p" 2>/dev/null | tr -d ' ')
done

if [ -z "$BMTERM" ]; then
    if [ -n "${TERM_PROGRAM:-}" ]; then
        BMTERM="$TERM_PROGRAM"
    elif [ "${TERM:-}" = "linux" ]; then
        BMTERM="Linux TTY (linux)"
    else
        BMTERM="${TERM:-unknown}"
    fi
fi

echo "$BMTERM"
