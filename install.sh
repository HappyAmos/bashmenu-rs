#!/bin/sh
# ==============================================================================
# SCRIPT: install.sh
# DESCRIPTION: Builds release binaries and installs BashMenu-RS system tools
#              into $HOME/.local/bin.
# USAGE:       ./install.sh
# ==============================================================================

set -e

UPDATE_MENU=false
UPDATE_SCRIPTS=false
MERGE_MENU=false
OVERWRITE_CONFIG=false
BINARIES_ONLY=false
ASSUME_YES=false
BUILD_DEBUG=false
NO_LTO=false
NOTIFY=false
for arg in "$@"; do
    case "$arg" in
        -d|--debug)
            BUILD_DEBUG=true
            ;;
        --nothin|--no-lto)
            NO_LTO=true
            ;;
        --binaries-only)
            BINARIES_ONLY=true
            ;;
        --merge|--merge-menu)
            MERGE_MENU=true
            ;;
        --update-menu|--reset-menu)
            UPDATE_MENU=true
            ;;
        --update-scripts)
            UPDATE_SCRIPTS=true
            ;;
        --overwrite)
            OVERWRITE_CONFIG=true
            ;;
        -y|--yes)
            ASSUME_YES=true
            ;;
        --notify)
            NOTIFY=true
            ;;
        -h|--help)
            echo "Usage: ./install.sh [OPTIONS]"
            echo ""
            echo "Options:"
            echo "  -d, --debug             Build and install debug binaries (faster compile times)"
            echo "  --nothin, --no-lto      Disable thin LTO on release builds (faster local release compiles)"
            echo "  --binaries-only         Update binaries, assets, locales, and man page without modifying user configs"
            echo "  --merge, --merge-menu   Interactively merge new vanilla menu features with existing user menu"
            echo "  --update-menu           Replace existing user menu with vanilla template (creates .bak backup)"
            echo "  --update-scripts        Install updated upstream scripts into ~/.config/bashmenu/scripts (creates .bak for modified copies)"
            echo "  --overwrite             Overwrite ALL ~/.config/bashmenu files with installer defaults (saves a .zip backup first)"
            echo "  -y, --yes               Skip confirmation prompts (e.g. for --overwrite)"
            echo "  --notify                Send a desktop notification via notify-send when installation completes"
            echo "  -h, --help              Display this help message and exit"
            exit 0
            ;;
    esac
done

# Canonical script directory
SCRIPT_DIR="$(cd -P "$(dirname "$0")" 2>/dev/null && pwd)"

echo "==================================================================="
echo "              Installing BashMenu-RS System                        "
echo "==================================================================="

# Check for pre-built release bundle binaries in bin/
# (Never skip cargo build just because target/release/ exists from a prior build,
#  and always compile from source when --debug is requested)
HAS_PREBUILT=true
if [ "$BUILD_DEBUG" = "true" ]; then
    HAS_PREBUILT=false
else
    for bin in bashmenu bm-kitty ymlcheck menuedit shortcutedit themeedit bashedit bmpager cheat; do
        if [ ! -f "$SCRIPT_DIR/bin/$bin" ]; then
            HAS_PREBUILT=false
            break
        fi
    done
fi

# If pre-built binaries are not present, verify Cargo toolchain
if [ "$HAS_PREBUILT" = "false" ]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  [!] Cargo/Rust toolchain is not detected on your system."
        OS_NAME="$(uname -s 2>/dev/null || echo "Unknown")"

        # Interactive prompt if connected to terminal
        if [ -t 0 ]; then
            printf "  [?] Would you like to install Rust now? [y/N]: "
            read -r reply
            case "$reply" in
                [yY]|[yY][eE][sS])
                    echo "==> Installing Rust toolchain..."
                    case "$OS_NAME" in
                        OpenBSD)
                            if [ "$(id -u)" = "0" ]; then
                                pkg_add rust
                            elif command -v doas >/dev/null 2>&1; then
                                doas pkg_add rust
                            else
                                echo "Error: Root or doas privileges required to run 'pkg_add rust'." >&2
                                exit 1
                            fi
                            ;;
                        *)
                            RUSTUP_TMP="$(mktemp "${TMPDIR:-/tmp}/rustup-init.XXXXXX.sh")"
                            if command -v curl >/dev/null 2>&1; then
                                curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs -o "$RUSTUP_TMP"
                            elif command -v wget >/dev/null 2>&1; then
                                wget --https-only -qO "$RUSTUP_TMP" https://sh.rustup.rs
                            else
                                rm -f "$RUSTUP_TMP"
                                echo "Error: Neither curl nor wget was found. Please install curl or wget first." >&2
                                exit 1
                            fi
                            if [ ! -s "$RUSTUP_TMP" ]; then
                                rm -f "$RUSTUP_TMP"
                                echo "Error: Downloaded rustup installer is empty. Install manually from https://rustup.rs" >&2
                                exit 1
                            fi
                            ACTUAL_SHA=""
                            if command -v sha256sum >/dev/null 2>&1; then
                                ACTUAL_SHA="$(sha256sum "$RUSTUP_TMP" | awk '{print $1}')"
                            elif command -v shasum >/dev/null 2>&1; then
                                ACTUAL_SHA="$(shasum -a 256 "$RUSTUP_TMP" | awk '{print $1}')"
                            fi
                            if [ -n "${RUSTUP_INIT_SHA256:-}" ]; then
                                if [ -z "$ACTUAL_SHA" ] || [ "$ACTUAL_SHA" != "$RUSTUP_INIT_SHA256" ]; then
                                    rm -f "$RUSTUP_TMP"
                                    echo "Error: rustup installer SHA256 mismatch (expected $RUSTUP_INIT_SHA256, got ${ACTUAL_SHA:-unavailable})." >&2
                                    exit 1
                                fi
                                echo "  [+] Verified rustup installer SHA256: $ACTUAL_SHA"
                            elif [ -n "$ACTUAL_SHA" ]; then
                                echo "  [*] Downloaded rustup installer (SHA256: $ACTUAL_SHA; set RUSTUP_INIT_SHA256 to pin, or install manually via https://rustup.rs)"
                            fi
                            sh "$RUSTUP_TMP" -y
                            rm -f "$RUSTUP_TMP"
                            ;;
                    esac

                    # Source cargo environment immediately for this session
                    if [ -f "$HOME/.cargo/env" ]; then
                        # shellcheck disable=SC1091
                        . "$HOME/.cargo/env"
                    fi
                    export PATH="$HOME/.cargo/bin:$PATH"
                    ;;
                *)
                    echo "Aborting installation. Rust is required to build BashMenu." >&2
                    exit 1
                    ;;
            esac
        else
            echo "Error: Cargo is required to compile BashMenu, but is not installed." >&2
            echo "Install Rust via https://rustup.rs (or 'pkg_add rust' on OpenBSD)." >&2
            exit 1
        fi
    fi

    # Final check for cargo
    if ! command -v cargo >/dev/null 2>&1; then
        echo "Error: Cargo is required to compile BashMenu, but was not found in PATH." >&2
        echo "Please ensure '$HOME/.cargo/bin' is in your PATH and rerun ./install.sh" >&2
        exit 1
    fi
fi

# Determine target binary directory
BIN_DIR="$HOME/.local/bin"
if [ -n "${PREFIX:-}" ] && [ -d "$PREFIX/bin" ]; then
    BIN_DIR="$PREFIX/bin"
elif [ "$(id -u)" = "0" ]; then
    BIN_DIR="/usr/local/bin"
fi
mkdir -p "$BIN_DIR"

if [ "$BUILD_DEBUG" = "true" ]; then
    TARGET_PROFILE_DIR="target/debug"
else
    TARGET_PROFILE_DIR="target/release"
fi

if [ "$HAS_PREBUILT" = "true" ]; then
    echo "==> Using pre-built binaries (skipping compilation)..."
elif [ "$BUILD_DEBUG" = "true" ]; then
    echo "==> Building all debug binaries (workspace)..."
    (cd "$SCRIPT_DIR" && cargo build --workspace)
elif [ "$NO_LTO" = "true" ]; then
    echo "==> Building all release binaries without thin LTO (workspace)..."
    (cd "$SCRIPT_DIR" && CARGO_PROFILE_RELEASE_LTO=false cargo build --release --workspace)
else
    echo "==> Building all release binaries (workspace)..."
    (cd "$SCRIPT_DIR" && cargo build --release --workspace)
fi

echo "==> Installing binaries to $BIN_DIR..."
for bin in bashmenu bm-kitty ymlcheck menuedit shortcutedit themeedit bashedit bmpager cheat; do
    if [ "$HAS_PREBUILT" = "true" ] && [ -f "$SCRIPT_DIR/bin/$bin" ]; then
        src="$SCRIPT_DIR/bin/$bin"
    else
        src="$SCRIPT_DIR/$TARGET_PROFILE_DIR/$bin"
    fi
    if [ -f "$src" ]; then
        rm -f "$BIN_DIR/$bin"
        cp -f "$src" "$BIN_DIR/$bin"
        chmod +x "$BIN_DIR/$bin"
        echo "  [+] Installed $bin -> $BIN_DIR/$bin"
    else
        echo "  [!] Warning: Binary $bin not found in bin/ or $TARGET_PROFILE_DIR/" >&2
    fi
done

# Install 'bm' convenience shortcut
ln -sf "$BIN_DIR/bashmenu" "$BIN_DIR/bm"
echo "  [+] Created shortcut 'bm' -> $BIN_DIR/bm"

# Helper to locate an installed or freshly built companion binary
resolve_tool_bin() {
    tool="$1"
    if [ -x "$BIN_DIR/$tool" ]; then
        echo "$BIN_DIR/$tool"
    elif [ -x "$SCRIPT_DIR/$TARGET_PROFILE_DIR/$tool" ]; then
        echo "$SCRIPT_DIR/$TARGET_PROFILE_DIR/$tool"
    elif [ -x "$SCRIPT_DIR/bin/$tool" ]; then
        echo "$SCRIPT_DIR/bin/$tool"
    elif command -v "$tool" >/dev/null 2>&1; then
        command -v "$tool"
    else
        echo ""
    fi
}

# Initialize user config directory if missing
CONFIG_DIR="$HOME/.config/bashmenu"
if [ "$OVERWRITE_CONFIG" = "true" ]; then
    if [ "$ASSUME_YES" != "true" ]; then
        echo ""
        echo "  [!] WARNING: --overwrite will replace ALL configuration files, layouts,"
        echo "      scripts, templates, and notebooks/notes.yml in $CONFIG_DIR"
        echo "      with the installer's current defaults."
        printf "      Continue? [y/N]: "
        read -r reply || reply=""
        case "$reply" in
            y|Y|yes|YES|Yes)
                ;;
            *)
                echo "  [*] Overwrite cancelled. Binaries were installed; user config left untouched."
                exit 0
                ;;
        esac
    fi
    if [ -d "$CONFIG_DIR" ]; then
        BASHMENU_BIN="$(resolve_tool_bin bashmenu)"
        if [ -n "$BASHMENU_BIN" ]; then
            BACKUP_ZIP="$HOME/.config/bashmenu-backup-$(date +%Y%m%d-%H%M%S).zip"
            if "$BASHMENU_BIN" --export "$BACKUP_ZIP" >/dev/null 2>&1; then
                echo "  [+] Safety backup saved -> $BACKUP_ZIP"
                echo "      (Restore anytime with: bashmenu --import \"$BACKUP_ZIP\")"
            else
                echo "  [!] Note: skipped pre-overwrite backup (config directory may be empty)."
            fi
        fi
    fi
fi
mkdir -p "$CONFIG_DIR"

# Record install provenance so `bm --update` can distinguish binary vs git-clone installs
if [ "$HAS_PREBUILT" = "true" ]; then
    printf 'mode=binary\n' > "$CONFIG_DIR/.install-meta"
elif [ -d "$SCRIPT_DIR/.git" ]; then
    printf 'mode=git\nrepo_dir=%s\n' "$SCRIPT_DIR" > "$CONFIG_DIR/.install-meta"
else
    printf 'mode=source\n' > "$CONFIG_DIR/.install-meta"
fi

if [ "$BINARIES_ONLY" != "true" ]; then
for cfg in bashmenu.yml bashmenu.mnu bashmenu.themes shortcuts.yml cheat.yml; do
    src="$SCRIPT_DIR/defaults/$cfg"
    if [ ! -f "$src" ]; then
        src="$SCRIPT_DIR/$cfg"
    fi
    dest="$CONFIG_DIR/$cfg"
    if [ "$OVERWRITE_CONFIG" = "true" ] && [ -f "$src" ]; then
        cp -f "$src" "$dest"
        echo "  [+] Overwrote user config: $dest"
    elif [ "$cfg" = "bashmenu.mnu" ] && [ "$MERGE_MENU" = "true" ] && [ -f "$src" ]; then
        if [ -f "$dest" ]; then
            MENUEDIT_BIN="$(resolve_tool_bin menuedit)"
            YMLCHECK_BIN="$(resolve_tool_bin ymlcheck)"

            if [ -n "$MENUEDIT_BIN" ]; then
                echo "  [*] Launching interactive menu merge..."
                "$MENUEDIT_BIN" --merge --user-menu "$dest" --vanilla-menu "$src" --backup "$dest.bak"
                if [ -n "$YMLCHECK_BIN" ]; then
                    echo "  [*] Validating merged menu schema..."
                    if ! "$YMLCHECK_BIN" -m "$dest"; then
                        echo "  [!] Schema validation failed for merged menu!" >&2
                        if [ -f "$dest.bak" ]; then
                            echo "  [!] Restoring backup from $dest.bak" >&2
                            cp -f "$dest.bak" "$dest"
                        fi
                        exit 1
                    fi
                    echo "  [+] Merged menu successfully verified: $dest"
                fi
            else
                echo "  [!] Error: 'menuedit' binary not found to perform menu merge." >&2
                exit 1
            fi
        else
            cp "$src" "$dest"
            echo "  [+] Initialized user config: $dest"
        fi
    elif [ "$cfg" = "bashmenu.mnu" ] && [ "$UPDATE_MENU" = "true" ] && [ -f "$src" ]; then
        if [ -f "$dest" ]; then
            cp -f "$dest" "$dest.bak"
            echo "  [+] Backed up existing menu -> $dest.bak"
        fi
        cp -f "$src" "$dest"
        echo "  [+] Updated user menu with latest vanilla template: $dest"
    elif [ ! -f "$dest" ] && [ -f "$src" ]; then
        cp "$src" "$dest"
        echo "  [+] Initialized user config: $dest"
    elif [ "$cfg" = "bashmenu.mnu" ] && [ -f "$dest" ]; then
        echo "  [*] Preserving existing user menu: $dest"
        echo "      (Run './install.sh --merge' to interactively merge latest upstream features)"
        echo "      (Run './install.sh --update-menu' to update to latest vanilla layout with .bak backup)"
    fi
done
fi

# Copy assets and locales into user config directory (real directories, not symlinks,
# so pre-built bundles installed via get.sh / temporary extraction dirs remain intact)
if [ -d "$SCRIPT_DIR/assets" ]; then
    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$CONFIG_DIR/assets"
    elif [ -L "$CONFIG_DIR/assets" ]; then
        rm -f "$CONFIG_DIR/assets"
    fi
    mkdir -p "$CONFIG_DIR/assets"
    cp -Rf "$SCRIPT_DIR/assets"/. "$CONFIG_DIR/assets/"
    echo "  [+] Installed assets -> $CONFIG_DIR/assets"
fi
if [ -d "$SCRIPT_DIR/locales" ]; then
    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$CONFIG_DIR/locales"
    elif [ -L "$CONFIG_DIR/locales" ]; then
        rm -f "$CONFIG_DIR/locales"
    fi
    mkdir -p "$CONFIG_DIR/locales"
    cp -Rf "$SCRIPT_DIR/locales"/. "$CONFIG_DIR/locales/"
    echo "  [+] Installed locales -> $CONFIG_DIR/locales"
fi

# Portable file content hash helper for script update tracking
hash_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        cksum "$1" | awk '{print $1 ":" $2}'
    fi
}

# Copy scripts into user config directory without silently overwriting existing user scripts.
# Tracks upstream file hashes in .upstream-hashes and stages pending updates in .updates/.
SCRIPTS_SRC="$SCRIPT_DIR/defaults/scripts"
if [ -d "$SCRIPTS_SRC" ]; then
    SCRIPTS_DST="$CONFIG_DIR/scripts"
    HASH_MANIFEST="$SCRIPTS_DST/.upstream-hashes"
    UPDATES_DIR="$SCRIPTS_DST/.updates"

    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$SCRIPTS_DST"
    elif [ -L "$SCRIPTS_DST" ]; then
        rm -f "$SCRIPTS_DST"
    fi
    mkdir -p "$SCRIPTS_DST"

    TMP_HASHES="$(mktemp "${TMPDIR:-/tmp}/bm-script-hashes.XXXXXX")"
    TMP_LIST="$(mktemp "${TMPDIR:-/tmp}/bm-script-list.XXXXXX")"
    TMP_PENDING="$(mktemp "${TMPDIR:-/tmp}/bm-script-pending.XXXXXX")"
    (cd "$SCRIPTS_SRC" && find . -type f | sed 's|^\./||' | sort) > "$TMP_LIST"

    NEW_SCRIPTS=0
    APPLIED_SCRIPTS=0
    PENDING_SCRIPTS=0

    while IFS= read -r rel; do
        [ -z "$rel" ] && continue
        src_file="$SCRIPTS_SRC/$rel"
        dst_file="$SCRIPTS_DST/$rel"
        upd_file="$UPDATES_DIR/$rel"
        src_hash="$(hash_file "$src_file")"
        prev_hash=""
        if [ -f "$HASH_MANIFEST" ]; then
            prev_hash="$(awk -v k="$rel" '$2 == k {print $1; exit}' "$HASH_MANIFEST" 2>/dev/null || true)"
        fi

        if [ ! -f "$dst_file" ]; then
            mkdir -p "$(dirname "$dst_file")"
            cp -f "$src_file" "$dst_file"
            rm -f "$upd_file"
            printf '%s %s\n' "$src_hash" "$rel" >> "$TMP_HASHES"
            NEW_SCRIPTS=$((NEW_SCRIPTS + 1))
        else
            dst_hash="$(hash_file "$dst_file")"
            if [ "$src_hash" = "$dst_hash" ]; then
                rm -f "$upd_file"
                printf '%s %s\n' "$src_hash" "$rel" >> "$TMP_HASHES"
            elif [ "$UPDATE_SCRIPTS" = "true" ]; then
                if [ -n "$prev_hash" ] && [ "$dst_hash" != "$prev_hash" ]; then
                    cp -f "$dst_file" "${dst_file}.bak"
                    echo "  [*] Backed up modified script: $rel -> ${rel}.bak"
                fi
                mkdir -p "$(dirname "$dst_file")"
                cp -f "$src_file" "$dst_file"
                rm -f "$upd_file"
                printf '%s %s\n' "$src_hash" "$rel" >> "$TMP_HASHES"
                APPLIED_SCRIPTS=$((APPLIED_SCRIPTS + 1))
                echo "  [+] Updated script -> $dst_file"
            else
                mkdir -p "$(dirname "$upd_file")"
                cp -f "$src_file" "$upd_file"
                if [ -n "$prev_hash" ]; then
                    printf '%s %s\n' "$prev_hash" "$rel" >> "$TMP_HASHES"
                fi
                if [ -n "$prev_hash" ] && [ "$dst_hash" != "$prev_hash" ]; then
                    printf '      - %s (locally modified + upstream updated)\n' "$rel" >> "$TMP_PENDING"
                else
                    printf '      - %s (upstream updated)\n' "$rel" >> "$TMP_PENDING"
                fi
                PENDING_SCRIPTS=$((PENDING_SCRIPTS + 1))
            fi
        fi
    done < "$TMP_LIST"

    mv -f "$TMP_HASHES" "$HASH_MANIFEST"
    rm -f "$TMP_LIST"
    if [ "$PENDING_SCRIPTS" -eq 0 ] && [ -d "$UPDATES_DIR" ]; then
        rm -rf "$UPDATES_DIR"
    fi

    if [ "$NEW_SCRIPTS" -gt 0 ] || [ "$APPLIED_SCRIPTS" -gt 0 ]; then
        echo "  [+] Scripts synced in $SCRIPTS_DST ($NEW_SCRIPTS new, $APPLIED_SCRIPTS updated)"
    elif [ "$PENDING_SCRIPTS" -eq 0 ]; then
        echo "  [+] Scripts up to date in $SCRIPTS_DST"
    fi

    if [ "$PENDING_SCRIPTS" -gt 0 ]; then
        echo "  [!] Upstream updates available for $PENDING_SCRIPTS script(s) (existing copies were NOT overwritten):"
        cat "$TMP_PENDING"
        echo "      Staged in: $UPDATES_DIR"
        echo "      To apply:  ./install.sh --update-scripts  (or: bm --update --update-scripts)"
    fi
    rm -f "$TMP_PENDING"
fi

TEMPLATES_SRC="$SCRIPT_DIR/defaults/templates"
if [ -d "$TEMPLATES_SRC" ]; then
    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$CONFIG_DIR/templates"
    elif [ -L "$CONFIG_DIR/templates" ]; then
        rm -f "$CONFIG_DIR/templates"
    fi
    mkdir -p "$CONFIG_DIR/templates"
    cp -Rf "$TEMPLATES_SRC"/. "$CONFIG_DIR/templates/"
    echo "  [+] Installed templates -> $CONFIG_DIR/templates"
fi

LAYOUTS_SRC="$SCRIPT_DIR/defaults/layouts"
if [ -d "$LAYOUTS_SRC" ]; then
    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$CONFIG_DIR/layouts"
    elif [ -L "$CONFIG_DIR/layouts" ]; then
        rm -f "$CONFIG_DIR/layouts"
    fi
    mkdir -p "$CONFIG_DIR/layouts"
    cp -Rf "$LAYOUTS_SRC"/. "$CONFIG_DIR/layouts/"
    echo "  [+] Installed layouts -> $CONFIG_DIR/layouts"
fi

# Initialize user notebooks directory (real directory, not symlink)
if [ -L "$CONFIG_DIR/notebooks" ]; then
    rm -f "$CONFIG_DIR/notebooks"
fi
if [ "$OVERWRITE_CONFIG" = "true" ] && [ -f "$SCRIPT_DIR/defaults/notes.yml" ]; then
    mkdir -p "$CONFIG_DIR/notebooks"
    cp -f "$SCRIPT_DIR/defaults/notes.yml" "$CONFIG_DIR/notebooks/notes.yml"
    echo "  [+] Overwrote user notebook: $CONFIG_DIR/notebooks/notes.yml"
elif [ -f "$SCRIPT_DIR/defaults/notes.yml" ] && [ ! -f "$CONFIG_DIR/notebooks/notes.yml" ] && [ ! -f "$CONFIG_DIR/notes.yml" ]; then
    mkdir -p "$CONFIG_DIR/notebooks"
    cp "$SCRIPT_DIR/defaults/notes.yml" "$CONFIG_DIR/notebooks/notes.yml"
    echo "  [+] Initialized user notebook: $CONFIG_DIR/notebooks/notes.yml"
fi

# Install manual page into man1 directory
MAN_DIR="$HOME/.local/share/man/man1"
if [ -n "${PREFIX:-}" ] && [ -d "$PREFIX/share/man/man1" ]; then
    MAN_DIR="$PREFIX/share/man/man1"
elif [ "$(id -u)" = "0" ]; then
    MAN_DIR="/usr/local/share/man/man1"
fi
mkdir -p "$MAN_DIR"
if [ -f "$SCRIPT_DIR/assets/bashmenu.1" ]; then
    rm -f "$MAN_DIR/bashmenu.1"
    cp -f "$SCRIPT_DIR/assets/bashmenu.1" "$MAN_DIR/bashmenu.1"
    rm -f "$MAN_DIR/bm.1"
    ln -sf "$MAN_DIR/bashmenu.1" "$MAN_DIR/bm.1"
    echo "  [+] Installed manual page -> $MAN_DIR/bashmenu.1 (and alias $MAN_DIR/bm.1)"
    if command -v mandb >/dev/null 2>&1; then
        mandb -q -u 2>/dev/null || mandb -q "$HOME/.local/share/man" 2>/dev/null || true
    fi
fi

# Configure Linux framebuffer (/dev/fb0) permissions (video group + uaccess ACL)
OS_CHECK="$(uname -s 2>/dev/null || echo "Unknown")"
if [ "$OS_CHECK" = "Linux" ] && [ -e /dev/fb0 ]; then
    TARGET_USER="${SUDO_USER:-${USER:-$(id -un 2>/dev/null || echo "")}}"
    IN_VIDEO_GROUP=false
    if [ -n "$TARGET_USER" ] && id -nG "$TARGET_USER" 2>/dev/null | tr ' ' '\n' | grep -qx "video"; then
        IN_VIDEO_GROUP=true
    fi
    if [ "$IN_VIDEO_GROUP" = "true" ] && [ -r /dev/fb0 ] && [ -w /dev/fb0 ]; then
        echo "  [+] Linux framebuffer (/dev/fb0) access verified for '$TARGET_USER'"
    elif [ -n "$TARGET_USER" ]; then
        echo ""
        echo "==> Configuring Linux framebuffer (/dev/fb0) for console TrueColor & image mode..."
        PRIV_CMD=""
        if [ "$(id -u)" = "0" ]; then
            PRIV_CMD=""
        elif command -v sudo >/dev/null 2>&1; then
            PRIV_CMD="sudo"
        elif command -v doas >/dev/null 2>&1; then
            PRIV_CMD="doas"
        fi

        DO_FB_SETUP=false
        if [ "$(id -u)" = "0" ]; then
            DO_FB_SETUP=true
        elif [ -n "$PRIV_CMD" ] && [ "$PRIV_CMD" = "sudo" ] && sudo -n true 2>/dev/null; then
            DO_FB_SETUP=true
        elif [ -n "$PRIV_CMD" ] && [ -t 0 ]; then
            printf "  [?] Grant '%s' access to /dev/fb0 ('video' group + ACL) via %s? [Y/n]: " "$TARGET_USER" "$PRIV_CMD"
            read -r fb_reply
            case "$fb_reply" in
                ""|[yY]|[yY][eE][sS]) DO_FB_SETUP=true ;;
            esac
        fi

        if [ "$DO_FB_SETUP" = "true" ]; then
            # shellcheck disable=SC2016
            FB_SETUP_SCRIPT='
                if getent group video >/dev/null 2>&1; then
                    usermod -aG video "$1" 2>/dev/null || true
                fi
                if [ -d /etc/udev/rules.d ]; then
                    printf "SUBSYSTEM==\"graphics\", KERNEL==\"fb[0-9]*\", TAG+=\"uaccess\", GROUP=\"video\", MODE=\"0660\"\n" > /etc/udev/rules.d/70-bashmenu-fb.rules 2>/dev/null || true
                    udevadm control --reload-rules 2>/dev/null || true
                    udevadm trigger --subsystem-match=graphics 2>/dev/null || true
                fi
                if [ -c /dev/fb0 ] && [ ! -L /dev/fb0 ] && command -v setfacl >/dev/null 2>&1; then
                    setfacl -m "u:$1:rw" /dev/fb0 2>/dev/null || true
                fi
            '
            if [ -n "$PRIV_CMD" ]; then
                if $PRIV_CMD sh -c "$FB_SETUP_SCRIPT" -- "$TARGET_USER"; then
                    echo "  [+] Added '$TARGET_USER' to 'video' group and enabled immediate /dev/fb0 access"
                else
                    echo "  [!] Could not update /dev/fb0 permissions automatically."
                    echo "      Run: sudo usermod -aG video $TARGET_USER && sudo setfacl -m u:$TARGET_USER:rw /dev/fb0"
                fi
            else
                sh -c "$FB_SETUP_SCRIPT" -- "$TARGET_USER"
                echo "  [+] Added '$TARGET_USER' to 'video' group and enabled immediate /dev/fb0 access"
            fi
        else
            echo "  [!] Notice: '$TARGET_USER' does not currently have write access to /dev/fb0."
            echo "      To enable TrueColor & photo backgrounds on Linux virtual consoles (tty1-tty6), run:"
            echo "      sudo usermod -aG video $TARGET_USER && sudo setfacl -m u:$TARGET_USER:rw /dev/fb0"
        fi
    fi
fi

# Verify PATH
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
        echo ""
        echo "  [!] Notice: $BIN_DIR is not currently in your PATH."
        for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
            if [ -f "$rc" ] && ! grep -q "$BIN_DIR" "$rc"; then
                echo "export PATH=\"$BIN_DIR:\$PATH\"" >> "$rc"
                echo "  [+] Added $BIN_DIR to $rc"
            fi
        done
        echo "      Run 'export PATH=\"$BIN_DIR:\$PATH\"' or restart your terminal."
        ;;
esac

# Verify MANPATH if user has custom MANPATH set
if [ -n "${MANPATH:-}" ]; then
    case ":$MANPATH:" in
        *":$HOME/.local/share/man:"*|*":$MAN_DIR:"*) ;;
        *)
            echo ""
            echo "  [!] Notice: Custom MANPATH is set and does not include $HOME/.local/share/man."
            echo "      Add '$HOME/.local/share/man' to your MANPATH to view 'man bashmenu'."
            ;;
    esac
fi

echo ""
echo "==================================================================="
echo "            BashMenu-RS Successfully Installed!                    "
echo "==================================================================="
echo "  Commands installed:"
echo "    bashmenu     - Main menu system (shortcut: bm)"
echo "    cheat        - Interactive cheatsheet lookup tool"
echo "    menuedit     - Visual menu tree editor"
echo "    shortcutedit - Visual keyboard shortcuts editor (shortcuts.yml)"
echo "    themeedit    - Visual theme & palette editor"
echo "    bashedit     - Text editor with swap file recovery"
echo "    bmpager      - Standalone native terminal pager with markdown support"
echo "    bm-kitty     - Run Kitty Graphics apps on /dev/fb0 Linux TTYs (or natively)"
echo "    ymlcheck     - YAML schema and syntax validator"
echo "==================================================================="

if [ "$NOTIFY" = "true" ] && command -v notify-send >/dev/null 2>&1; then
    if [ "$HAS_PREBUILT" = "true" ]; then
        INSTALL_MODE="pre-built"
    elif [ "$BUILD_DEBUG" = "true" ]; then
        INSTALL_MODE="debug"
    else
        INSTALL_MODE="release"
    fi
    notify-send "BashMenu-RS Installed" "Build and installation complete ($INSTALL_MODE)." 2>/dev/null || true
fi
