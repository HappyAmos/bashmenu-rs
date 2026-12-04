---
title: System Environment
width: 80%
height: 70%
interactive: true
---

{page:page-1:title="System Environments"}

````bashmenu-bash:id="init"
#!/usr/bin/env bash

# Get the current OS
BMOS=$(grep -m1 '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d'"' -f2 || sw_vers -productName 2>/dev/null || uname -s)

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

# Get the color mode
BMCOLORMODE=$(printf '%s' "${COLORTERM:-$TERM}")

# Get the current installed Rust version
BMRUSTVERSION=$(printf '%s' "$(rustc --version)")

# Export our variables to the markdown document
"$BASHMENU_BIN" --ui-rpc-set-var "guestOS" "$BMOS"
"$BASHMENU_BIN" --ui-rpc-set-var "guestTerm" "$BMTERM"
"$BASHMENU_BIN" --ui-rpc-set-var "guestColorMode" "$BMCOLORMODE"
"$BASHMENU_BIN" --ui-rpc-set-var "guestRustVersion" "$BMRUSTVERSION"
````
{run: init}

Welcome, {user}{concat: {concat: ", on a ": {id:guestOS}}: " machine"}!

# Environment Report For GitHub Issue Tracker

- **OS:** (e.g. Ubuntu 24.04, Arch Linux, macOS Sonoma, WSL2)
  Operating System: {input: id="guestOS"}
- **Terminal Emulator:** (e.g. Alacritty, Kitty, WezTerm, iTerm2, tmux)
  Terminal: {input: id="guestTerm"}
- **$TERM / $COLORTERM:** (e.g. xterm-256color / truecolor)
  Color Mode: {input: id="guestColorMode"}
- **Rust Version:** (if building from source: `rustc --version`)
  Rust Version: {input: id="guestRustVersion"}
- **BashMenu Version:** (e.g. from `bashmenu --version` or git commit)
  Bashmenu Version: {input: id="guestBashmenuVersion": default="{version}"}


{button: type="ok": action="{forward}": text="Next"} {button: type="cancel": text="Cancel"}

{page:page-2: title="Summary"}

````bashmenu-bash: id="summary"
#!/usr/bin/env bash


IFS='' read -r -d '' BMSUMMARY << EOF || true
- **OS:** (e.g. Ubuntu 24.04, Arch Linux, macOS Sonoma, WSL2)
  Operating System: ${guestOS:-}
- **Terminal Emulator:** (e.g. Alacritty, Kitty, WezTerm, iTerm2, tmux)
  Terminal: ${guestTerm:-}
- **\$TERM / \$COLORTERM:** (e.g. xterm-256color / truecolor)
  Color Mode: ${guestColorMode:-}
- **Rust Version:** (if building from source: \`rustc --version\`)
  Rust Version: ${guestRustVersion:-}
- **BashMenu Version:** (e.g. from \`bashmenu --version\` or git commit)
  Bashmenu Version: ${guestBashmenuVersion:-}
EOF

"$BASHMENU_BIN" --ui-rpc-set-var "guestSummary" "$BMSUMMARY"
````

{run:summary}

# Summary:
{id: guestSummary}

{button: type="clipboard-copy": text="Copy To Clipboard" :data={id:guestSummary}} {button: type="back": action="{back}": text="Back"} {button: type="cancel": text="Cancel"}