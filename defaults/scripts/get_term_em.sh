#!/usr/bin/env bash

# Get the current terminal emulator
BMTERM=""
p=$$
while [ "$p" -gt 1 ]; do
    c=$(ps -o comm= -p "$p" 2>/dev/null | awk -F/ '{print $NF}' | tr -d ' -')
    case "$c" in
        ""|sh|bash|zsh|fish|dash|ash|ksh|csh|tcsh|nu|pwsh|tmux*|screen|sshd|sudo|su|login|timeout|env|nohup|strace|gdb|lldb|cargo)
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
echo "$BMTERM"