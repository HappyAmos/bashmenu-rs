#!/bin/sh
# ==============================================================================
# SCRIPT: install.sh
# DESCRIPTION: Builds release binaries and installs BashMenu-RS system tools
#              into $HOME/.local/bin.
# USAGE:       ./install.sh [OPTIONS]
# DEPENDENCIES: none
# OPTIONAL:    cargo, curl, wget, sha256sum, shasum, notify-send
# ==============================================================================

set -e

UPDATE_MENU=false
UPDATE_SCRIPTS=false
UPDATE_LAYOUTS=false
UPDATE_PLUGINS=false
UPDATE_TEMPLATES=false
UPDATE_IMH=false
UPDATE_FONTS=false
MERGE_MENU=false
OVERWRITE_CONFIG=false
BINARIES_ONLY=false
ASSUME_YES=false
BUILD_DEBUG=false
NO_LTO=false
NOTIFY=false
SKIP_DEPS=false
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
        --update-layouts)
            UPDATE_LAYOUTS=true
            ;;
        --update-plugins)
            UPDATE_PLUGINS=true
            ;;
        --update-templates)
            UPDATE_TEMPLATES=true
            ;;
        --update-imh)
            UPDATE_IMH=true
            ;;
        --update-fonts)
            UPDATE_FONTS=true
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
        --no-deps)
            SKIP_DEPS=true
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
            echo "  --update-layouts        Install updated upstream layouts into ~/.config/bashmenu/layouts (creates .bak for modified copies)"
            echo "  --update-plugins        Install updated upstream plugins into ~/.config/bashmenu/plugins (creates .bak for modified copies)"
            echo "  --update-templates      Install updated upstream templates into ~/.config/bashmenu/templates (creates .bak for modified copies)"
            echo "  --update-imh            Install updated upstream IMH documents into ~/.config/bashmenu/imh (creates .bak for modified copies)"
            echo "  --update-fonts          Install updated upstream bundled fonts into ~/.config/bashmenu/fonts (creates .bak for modified copies)"
            echo "  --overwrite             Overwrite ALL ~/.config/bashmenu files with installer defaults (saves a .zip backup first)"
            echo "  -y, --yes               Skip interactive prompts (e.g. --overwrite and staged update review)"
            echo "  --notify                Send a desktop notification via notify-send when installation completes"
            echo "  --no-deps               Skip the post-install runtime dependency check and wizard"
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
    for bin in bashmenu bm-kitty bmserver ymlcheck menuedit shortcutedit themeedit bashedit bmpager cheat; do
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
for bin in bashmenu bm-kitty bmserver ymlcheck menuedit shortcutedit themeedit bashedit bmpager cheat; do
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
        echo "      plugins, scripts, templates, imh, fonts, and notebooks/Notes in $CONFIG_DIR"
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

SYNC_TMP_FILES=""
SYNC_TMP_NL="$(printf '\n_')"
SYNC_TMP_NL="${SYNC_TMP_NL%_}"
cleanup_sync_tmps() {
    [ -n "$SYNC_TMP_FILES" ] || return 0
    _cst_old_ifs="$IFS"
    _cst_noglob=false
    case "$-" in
        *f*) _cst_noglob=true ;;
    esac
    set -f
    IFS="$SYNC_TMP_NL"
    for _cst_f in $SYNC_TMP_FILES; do
        [ -n "$_cst_f" ] && rm -f -- "$_cst_f"
    done
    IFS="$_cst_old_ifs"
    if [ "$_cst_noglob" = "false" ]; then
        set +f
    fi
    SYNC_TMP_FILES=""
}
trap cleanup_sync_tmps EXIT
trap 'cleanup_sync_tmps; exit 130' INT
trap 'cleanup_sync_tmps; exit 143' TERM

infer_default_units() {
    _loc="${LC_ALL:-${LC_MEASUREMENT:-${LANG:-}}}"
    _loc="${_loc%%.*}"
    _loc="${_loc%%@*}"
    case "$_loc" in
        *_[uU][sS]|*-[uU][sS]|*_[lL][rR]|*-[lL][rR]|*_[mM][mM]|*-[mM][mM])
            printf '%s\n' "imperial"
            ;;
        *)
            printf '%s\n' "metric"
            ;;
    esac
}

apply_inferred_units() {
    _aiu_dest="$1"
    [ -f "$_aiu_dest" ] || return 0
    _aiu_units="$(infer_default_units)"
    if [ "$_aiu_units" != "metric" ]; then
        _aiu_tmp="$(mktemp "${TMPDIR:-/tmp}/bashmenu-units.XXXXXX")"
        SYNC_TMP_FILES="$_aiu_tmp"
        if awk -v u="$_aiu_units" '
            /^user:[[:space:]]*(#.*)?$/ { in_user = 1; print; next }
            /^[^[:space:]]/ { in_user = 0 }
            in_user && /^[[:space:]]+units:[[:space:]]*/ {
                sub(/:[[:space:]]*.*$/, ": " u)
                in_user = 0
            }
            { print }
        ' "$_aiu_dest" > "$_aiu_tmp" && mv -f "$_aiu_tmp" "$_aiu_dest"; then
            SYNC_TMP_FILES=""
            echo "  [+] Inferred user.units=$_aiu_units from system locale"
        else
            rm -f "$_aiu_tmp"
            SYNC_TMP_FILES=""
        fi
    fi
}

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
        if [ "$cfg" = "bashmenu.yml" ]; then
            apply_inferred_units "$dest"
        fi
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
        if [ "$cfg" = "bashmenu.yml" ]; then
            apply_inferred_units "$dest"
        fi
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

# Portable file content hash helper for update tracking.
# Hashes via stdin so GNU sha256sum never prefixes '\' on backslash paths,
# and returns non-zero on unreadable files instead of printing an empty hash.
hash_file() {
    [ -f "$1" ] && [ -r "$1" ] || return 1
    if command -v sha256sum >/dev/null 2>&1; then
        _hf_out="$(sha256sum < "$1")" || return 1
        printf '%s\n' "${_hf_out%% *}"
    elif command -v shasum >/dev/null 2>&1; then
        _hf_out="$(shasum -a 256 < "$1")" || return 1
        printf '%s\n' "${_hf_out%% *}"
    else
        _hf_out="$(cksum < "$1")" || return 1
        printf '%s\n' "$_hf_out" | awk '{print $1 ":" $2}'
    fi
}

# Sync a defaults subdirectory into $CONFIG_DIR without silently overwriting user files.
# Tracks upstream file hashes in .upstream-hashes and stages pending updates in .updates/.
sync_tracked_dir() {
    sync_label="$1"
    sync_label_lower="$2"
    sync_flag="$3"
    sync_src="$4"
    sync_dst="$5"
    sync_apply="$6"

    [ -d "$sync_src" ] || return 0

    sync_manifest="$sync_dst/.upstream-hashes"
    sync_updates_dir="$sync_dst/.updates"

    if [ "$OVERWRITE_CONFIG" = "true" ]; then
        rm -rf "$sync_dst"
    elif [ -L "$sync_dst" ]; then
        rm -f "$sync_dst"
    fi
    mkdir -p "$sync_dst"
    rm -rf "$sync_updates_dir"

    sync_tmp_hashes="$(mktemp "${TMPDIR:-/tmp}/bm-${sync_label_lower}-hashes.XXXXXX")"
    sync_tmp_list="$(mktemp "${TMPDIR:-/tmp}/bm-${sync_label_lower}-list.XXXXXX")"
    sync_tmp_pending="$(mktemp "${TMPDIR:-/tmp}/bm-${sync_label_lower}-pending.XXXXXX")"
    SYNC_TMP_FILES="${sync_tmp_hashes}${SYNC_TMP_NL}${sync_tmp_list}${SYNC_TMP_NL}${sync_tmp_pending}"
    (cd "$sync_src" && find . -type f | sed 's|^\./||' | sort) > "$sync_tmp_list"

    sync_new=0
    sync_applied=0
    sync_pending=0

    while IFS= read -r sync_rel; do
        [ -z "$sync_rel" ] && continue
        sync_src_file="$sync_src/$sync_rel"
        sync_dst_file="$sync_dst/$sync_rel"
        sync_upd_file="$sync_updates_dir/$sync_rel"
        sync_src_hash="$(hash_file "$sync_src_file")"
        sync_prev_hash=""
        if [ -f "$sync_manifest" ]; then
            sync_prev_hash="$(SYNC_REL="$sync_rel" awk '{ sp = index($0, " "); if (sp > 0 && substr($0, sp + 1) == ENVIRON["SYNC_REL"]) { print substr($0, 1, sp - 1); exit } }' "$sync_manifest" 2>/dev/null || true)"
        fi

        if [ ! -f "$sync_dst_file" ]; then
            mkdir -p "$(dirname "$sync_dst_file")"
            cp -f "$sync_src_file" "$sync_dst_file"
            case "$sync_rel" in
                *.sh) chmod +x "$sync_dst_file" ;;
            esac
            printf '%s %s\n' "$sync_src_hash" "$sync_rel" >> "$sync_tmp_hashes"
            sync_new=$((sync_new + 1))
        else
            sync_dst_hash="$(hash_file "$sync_dst_file" || true)"
            if [ "$sync_src_hash" = "$sync_dst_hash" ]; then
                case "$sync_rel" in
                    *.sh) chmod +x "$sync_dst_file" ;;
                esac
                printf '%s %s\n' "$sync_src_hash" "$sync_rel" >> "$sync_tmp_hashes"
            elif [ "$sync_apply" = "true" ]; then
                if [ -z "$sync_prev_hash" ] || [ "$sync_dst_hash" != "$sync_prev_hash" ]; then
                    cp -f "$sync_dst_file" "${sync_dst_file}.bak"
                    echo "  [*] Backed up modified $sync_label_lower file: $sync_rel -> ${sync_rel}.bak"
                fi
                mkdir -p "$(dirname "$sync_dst_file")"
                cp -f "$sync_src_file" "$sync_dst_file"
                case "$sync_rel" in
                    *.sh) chmod +x "$sync_dst_file" ;;
                esac
                printf '%s %s\n' "$sync_src_hash" "$sync_rel" >> "$sync_tmp_hashes"
                sync_applied=$((sync_applied + 1))
                echo "  [+] Updated $sync_label_lower file -> $sync_dst_file"
            elif [ -n "$sync_prev_hash" ] && [ "$sync_src_hash" = "$sync_prev_hash" ]; then
                # Upstream has not changed since last sync; preserve user's local edits silently.
                printf '%s %s\n' "$sync_prev_hash" "$sync_rel" >> "$sync_tmp_hashes"
            else
                mkdir -p "$(dirname "$sync_upd_file")"
                cp -f "$sync_src_file" "$sync_upd_file"
                if [ -n "$sync_prev_hash" ]; then
                    printf '%s %s\n' "$sync_prev_hash" "$sync_rel" >> "$sync_tmp_hashes"
                fi
                if [ -z "$sync_prev_hash" ]; then
                    printf '      - %s (existing local copy + upstream available)\n' "$sync_rel" >> "$sync_tmp_pending"
                elif [ "$sync_dst_hash" != "$sync_prev_hash" ]; then
                    printf '      - %s (locally modified + upstream updated)\n' "$sync_rel" >> "$sync_tmp_pending"
                else
                    printf '      - %s (upstream updated)\n' "$sync_rel" >> "$sync_tmp_pending"
                fi
                sync_pending=$((sync_pending + 1))
            fi
        fi
    done < "$sync_tmp_list"

    mv -f "$sync_tmp_hashes" "$sync_manifest"
    rm -f "$sync_tmp_list"

    if [ "$sync_new" -gt 0 ] || [ "$sync_applied" -gt 0 ]; then
        echo "  [+] $sync_label synced in $sync_dst ($sync_new new, $sync_applied updated)"
    elif [ "$sync_pending" -eq 0 ]; then
        echo "  [+] $sync_label up to date in $sync_dst"
    fi

    if [ "$sync_pending" -gt 0 ]; then
        echo "  [!] Upstream updates available for $sync_pending $sync_label_lower file(s) (existing copies were NOT overwritten):"
        cat "$sync_tmp_pending"
        echo "      Staged in: $sync_updates_dir"
        echo "      To apply:  ./install.sh $sync_flag  (or: bm --update $sync_flag)"
    fi
    rm -f "$sync_tmp_pending"
    SYNC_TMP_FILES=""
}

sync_tracked_dir "Scripts" "script" "--update-scripts" "$SCRIPT_DIR/defaults/scripts" "$CONFIG_DIR/scripts" "$UPDATE_SCRIPTS"
sync_tracked_dir "Templates" "template" "--update-templates" "$SCRIPT_DIR/defaults/templates" "$CONFIG_DIR/templates" "$UPDATE_TEMPLATES"
sync_tracked_dir "Layouts" "layout" "--update-layouts" "$SCRIPT_DIR/defaults/layouts" "$CONFIG_DIR/layouts" "$UPDATE_LAYOUTS"
sync_tracked_dir "Plugins" "plugin" "--update-plugins" "$SCRIPT_DIR/defaults/plugins" "$CONFIG_DIR/plugins" "$UPDATE_PLUGINS"
sync_tracked_dir "IMH" "imh" "--update-imh" "$SCRIPT_DIR/defaults/imh" "$CONFIG_DIR/imh" "$UPDATE_IMH"
sync_tracked_dir "Fonts" "font" "--update-fonts" "$SCRIPT_DIR/defaults/fonts" "$CONFIG_DIR/fonts" "$UPDATE_FONTS"

# Register bundled fonts with fontconfig on Linux/BSD so GUI terminals
# (Ghostty, Kitty, WezTerm, etc.) can automatically use JuliaMono and
# JetBrainsMonoNerdFontMono as Unicode fallbacks without duplicating files.
if [ -d "$CONFIG_DIR/fonts" ] && [ "$(uname -s 2>/dev/null || echo "Unknown")" != "Darwin" ]; then
    USER_FONTS_BASE="${XDG_DATA_HOME:-$HOME/.local/share}/fonts"
    USER_FONTS_LINK="$USER_FONTS_BASE/bashmenu"
    if mkdir -p "$USER_FONTS_BASE" 2>/dev/null; then
        if [ -L "$USER_FONTS_LINK" ]; then
            CURRENT_FONT_TARGET="$(readlink "$USER_FONTS_LINK" 2>/dev/null || echo "")"
            if [ "$CURRENT_FONT_TARGET" != "$CONFIG_DIR/fonts" ]; then
                rm -f "$USER_FONTS_LINK"
                ln -s "$CONFIG_DIR/fonts" "$USER_FONTS_LINK"
                echo "  [+] Updated fontconfig symlink -> $USER_FONTS_LINK -> $CONFIG_DIR/fonts"
            fi
        elif [ ! -e "$USER_FONTS_LINK" ]; then
            ln -s "$CONFIG_DIR/fonts" "$USER_FONTS_LINK"
            echo "  [+] Registered bundled fonts with fontconfig -> $USER_FONTS_LINK -> $CONFIG_DIR/fonts"
        else
            echo "  [!] Skipping fontconfig symlink: $USER_FONTS_LINK already exists and is not a symlink"
        fi
        if command -v fc-cache >/dev/null 2>&1; then
            fc-cache -f "$USER_FONTS_BASE" 2>/dev/null || true
        fi
    fi
fi

# Initialize user notebooks directory (real directory, not symlink)
if [ "$BINARIES_ONLY" != "true" ]; then
    if [ -L "$CONFIG_DIR/notebooks" ]; then
        rm -f "$CONFIG_DIR/notebooks"
    fi
    if [ "$OVERWRITE_CONFIG" = "true" ] && [ -d "$SCRIPT_DIR/defaults/notebooks/Notes" ]; then
        rm -rf "$CONFIG_DIR/notebooks/Notes"
        mkdir -p "$CONFIG_DIR/notebooks/Notes"
        cp -Rf "$SCRIPT_DIR/defaults/notebooks/Notes/." "$CONFIG_DIR/notebooks/Notes/"
        echo "  [+] Overwrote user notebook: $CONFIG_DIR/notebooks/Notes"
    elif [ -d "$SCRIPT_DIR/defaults/notebooks/Notes" ] && [ ! -d "$CONFIG_DIR/notebooks/Notes" ]; then
        mkdir -p "$CONFIG_DIR/notebooks/Notes"
        cp -R "$SCRIPT_DIR/defaults/notebooks/Notes/." "$CONFIG_DIR/notebooks/Notes/"
        echo "  [+] Initialized user notebook: $CONFIG_DIR/notebooks/Notes"
    fi
    if [ ! -e "$CONFIG_DIR/cheat" ] && [ ! -L "$CONFIG_DIR/cheat" ]; then
        mkdir -p "$CONFIG_DIR/cheat"
        echo "  [+] Initialized user cheatsheets dir: $CONFIG_DIR/cheat"
    fi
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

# ------------------------------------------------------------------------------
# Dynamic Runtime Dependency Scanner & Per-Dependency Interactive Wizard
# Parses `# DEPENDENCIES:` doc headers from bundled scripts and plugins.
# ------------------------------------------------------------------------------
discover_script_dependencies() {
    set --
    for _dir in "$SCRIPT_DIR/defaults/scripts" "$SCRIPT_DIR/defaults/plugins"; do
        if [ -d "$_dir" ]; then
            for _f in "$_dir"/*.sh "$_dir"/*/*.sh; do
                if [ -f "$_f" ]; then
                    set -- "$@" "$_f"
                fi
            done
        fi
    done

    if [ "$#" -eq 0 ]; then
        return 0
    fi

    awk '
    function trim(s) {
        sub(/^[[:space:]]+/, "", s)
        sub(/[[:space:]]+$/, "", s)
        return s
    }
    function basename_of(p,    i) {
        sub(/\/+$/, "", p)
        while ((i = index(p, "/")) > 0) {
            p = substr(p, i + 1)
        }
        return p
    }
    function parse_dep_chunk(chunk, script_name,    n, i, item, colon, tool, ver, low, key) {
        n = split(chunk, items, ",")
        for (i = 1; i <= n; i++) {
            item = trim(items[i])
            if (item == "") continue
            low = tolower(item)
            if (low == "none" || low == "none.") continue
            colon = index(item, ":")
            if (colon > 0) {
                tool = trim(substr(item, 1, colon - 1))
                ver = trim(substr(item, colon + 1))
                gsub(/\|/, "", ver)
            } else {
                tool = item
                ver = ""
            }
            # Strictly allow safe command/package names only
            if (tool !~ /^[A-Za-z0-9][A-Za-z0-9._+-]*$/) continue
            if (!(tool in seen_tool)) {
                seen_tool[tool] = 1
                tool_ver[tool] = ver
            } else if (tool_ver[tool] == "" && ver != "") {
                tool_ver[tool] = ver
            }
            key = tool SUBSEP script_name
            if (!(key in seen_script)) {
                seen_script[key] = 1
                if (tool_scripts[tool] == "") {
                    tool_scripts[tool] = script_name
                } else {
                    tool_scripts[tool] = tool_scripts[tool] ", " script_name
                }
            }
        }
    }
    FNR == 1 {
        in_deps = 0
        header_done = 0
        cur_script = basename_of(FILENAME)
    }
    header_done { next }
    {
        line = $0
        sub(/\r$/, "", line)
        if (FNR == 1 && line ~ /^#!/) next
        if (line !~ /^[[:space:]]*#/) {
            if (line !~ /^[[:space:]]*$/) {
                header_done = 1
                in_deps = 0
            }
            next
        }
        if (line ~ /^[[:space:]]*#[[:space:]]*={3,}/) {
            if (in_deps) {
                in_deps = 0
                header_done = 1
            }
            next
        }
        if (line ~ /^[[:space:]]*#[[:space:]]*DEPENDENCIES[[:space:]]*:/) {
            in_deps = 1
            rest = line
            sub(/^[[:space:]]*#[[:space:]]*DEPENDENCIES[[:space:]]*:/, "", rest)
            parse_dep_chunk(rest, cur_script)
            next
        }
        if (in_deps) {
            if (line ~ /^[[:space:]]*#[[:space:]]*[A-Z][A-Z0-9_-]*[[:space:]]*:/) {
                in_deps = 0
                next
            }
            rest = line
            sub(/^[[:space:]]*#/, "", rest)
            parse_dep_chunk(rest, cur_script)
        }
    }
    END {
        for (tool in seen_tool) {
            printf "%s|%s|%s\n", tool, tool_ver[tool], tool_scripts[tool]
        }
    }
    ' "$@" | LC_ALL=C sort
}

detect_pkg_manager() {
    PKG_MGR=""
    PKG_NEEDS_ROOT=true
    PKG_ELEV=""

    _is_termux=false
    if [ -n "${TERMUX_VERSION:-}" ]; then
        _is_termux=true
    else
        case "${PREFIX:-}" in
            *"/com.termux/"*) _is_termux=true ;;
        esac
    fi

    if [ "$_is_termux" = "true" ] && command -v pkg >/dev/null 2>&1; then
        PKG_MGR="termux-pkg"
        PKG_NEEDS_ROOT=false
    elif command -v apt-get >/dev/null 2>&1; then
        PKG_MGR="apt-get"
    elif command -v dnf >/dev/null 2>&1; then
        PKG_MGR="dnf"
    elif command -v pacman >/dev/null 2>&1; then
        PKG_MGR="pacman"
    elif command -v zypper >/dev/null 2>&1; then
        PKG_MGR="zypper"
    elif command -v apk >/dev/null 2>&1; then
        PKG_MGR="apk"
    elif command -v brew >/dev/null 2>&1; then
        PKG_MGR="brew"
        PKG_NEEDS_ROOT=false
    elif command -v pkg >/dev/null 2>&1; then
        PKG_MGR="freebsd-pkg"
    elif command -v pkg_add >/dev/null 2>&1; then
        PKG_MGR="pkg_add"
    elif command -v xbps-install >/dev/null 2>&1; then
        PKG_MGR="xbps-install"
    fi

    if [ -n "$PKG_MGR" ] && [ "$PKG_NEEDS_ROOT" = "true" ]; then
        if [ "$(id -u)" = "0" ]; then
            PKG_ELEV=""
        elif command -v sudo >/dev/null 2>&1; then
            PKG_ELEV="sudo"
        elif command -v doas >/dev/null 2>&1; then
            PKG_ELEV="doas"
        else
            PKG_ELEV="MISSING"
        fi
    fi
}

map_pkg_name() {
    # Map binary names to distro package names when they differ.
    # Currently curl, jq, chafa, and git match identically across distros.
    printf '%s\n' "$1"
}

format_pkg_cmd() {
    _fpc_pkg="$1"
    _fpc_prefix=""
    if [ -n "$PKG_ELEV" ] && [ "$PKG_ELEV" != "MISSING" ]; then
        _fpc_prefix="$PKG_ELEV "
    fi
    case "$PKG_MGR" in
        termux-pkg)   printf '%s\n' "pkg install -y $_fpc_pkg" ;;
        apt-get)      printf '%s\n' "${_fpc_prefix}apt-get install -y $_fpc_pkg" ;;
        dnf)          printf '%s\n' "${_fpc_prefix}dnf install -y $_fpc_pkg" ;;
        pacman)       printf '%s\n' "${_fpc_prefix}pacman -S --noconfirm --needed $_fpc_pkg" ;;
        zypper)       printf '%s\n' "${_fpc_prefix}zypper --non-interactive install $_fpc_pkg" ;;
        apk)          printf '%s\n' "${_fpc_prefix}apk add $_fpc_pkg" ;;
        brew)         printf '%s\n' "brew install $_fpc_pkg" ;;
        freebsd-pkg)  printf '%s\n' "${_fpc_prefix}pkg install -y $_fpc_pkg" ;;
        pkg_add)      printf '%s\n' "${_fpc_prefix}pkg_add $_fpc_pkg" ;;
        xbps-install) printf '%s\n' "${_fpc_prefix}xbps-install -Sy $_fpc_pkg" ;;
        *)            printf '%s\n' "" ;;
    esac
}

run_pkg_install() {
    _rpi_pkg="$1"
    case "$PKG_MGR" in
        termux-pkg)
            pkg install -y "$_rpi_pkg"
            ;;
        apt-get)
            if [ "${APT_UPDATED:-false}" != "true" ]; then
                if [ -n "$PKG_ELEV" ]; then
                    "$PKG_ELEV" apt-get update || return 1
                else
                    apt-get update || return 1
                fi
                APT_UPDATED=true
            fi
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" apt-get install -y "$_rpi_pkg"
            else
                apt-get install -y "$_rpi_pkg"
            fi
            ;;
        dnf)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" dnf install -y "$_rpi_pkg"
            else
                dnf install -y "$_rpi_pkg"
            fi
            ;;
        pacman)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" pacman -S --noconfirm --needed "$_rpi_pkg"
            else
                pacman -S --noconfirm --needed "$_rpi_pkg"
            fi
            ;;
        zypper)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" zypper --non-interactive install "$_rpi_pkg"
            else
                zypper --non-interactive install "$_rpi_pkg"
            fi
            ;;
        apk)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" apk add "$_rpi_pkg"
            else
                apk add "$_rpi_pkg"
            fi
            ;;
        brew)
            brew install "$_rpi_pkg"
            ;;
        freebsd-pkg)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" pkg install -y "$_rpi_pkg"
            else
                pkg install -y "$_rpi_pkg"
            fi
            ;;
        pkg_add)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" pkg_add "$_rpi_pkg"
            else
                pkg_add "$_rpi_pkg"
            fi
            ;;
        xbps-install)
            if [ -n "$PKG_ELEV" ]; then
                "$PKG_ELEV" xbps-install -Sy "$_rpi_pkg"
            else
                xbps-install -Sy "$_rpi_pkg"
            fi
            ;;
        *)
            return 1
            ;;
    esac
}

check_and_install_dependencies() {
    DEPS_TMP="$(mktemp "${TMPDIR:-/tmp}/bashmenu-deps.XXXXXX")"
    MISSING_TMP="$(mktemp "${TMPDIR:-/tmp}/bashmenu-missing-deps.XXXXXX")"
    SYNC_TMP_FILES="${DEPS_TMP}${SYNC_TMP_NL}${MISSING_TMP}"
    discover_script_dependencies > "$DEPS_TMP"

    if [ ! -s "$DEPS_TMP" ]; then
        rm -f "$DEPS_TMP" "$MISSING_TMP"
        SYNC_TMP_FILES=""
        return 0
    fi

    echo ""
    echo "==> Checking runtime dependencies declared by bundled scripts & plugins..."
    MISSING_COUNT=0
    while IFS='|' read -r _dep _min_ver _used_by <&3; do
        [ -n "$_dep" ] || continue
        if command -v "$_dep" >/dev/null 2>&1; then
            printf '  [+] %-12s (installed)\n' "$_dep"
        else
            MISSING_COUNT=$((MISSING_COUNT + 1))
            if [ -n "$_min_ver" ]; then
                printf '  [!] %-12s (missing; min %s — used by: %s)\n' "$_dep" "$_min_ver" "$_used_by"
            else
                printf '  [!] %-12s (missing — used by: %s)\n' "$_dep" "$_used_by"
            fi
            printf '%s|%s|%s\n' "$_dep" "$_min_ver" "$_used_by" >> "$MISSING_TMP"
        fi
    done 3<"$DEPS_TMP"

    if [ "$MISSING_COUNT" -eq 0 ]; then
        echo "  [+] All runtime dependencies are installed."
        rm -f "$DEPS_TMP" "$MISSING_TMP"
        SYNC_TMP_FILES=""
        return 0
    fi

    detect_pkg_manager

    if [ ! -t 0 ] || [ -z "$PKG_MGR" ] || [ "$PKG_ELEV" = "MISSING" ]; then
        echo ""
        echo "  [*] Optional runtime dependencies missing ($MISSING_COUNT)."
        if [ -n "$PKG_MGR" ]; then
            _manual_pkgs=""
            while IFS='|' read -r _dep _min_ver _used_by <&3; do
                _mpkg="$(map_pkg_name "$_dep")"
                _manual_pkgs="${_manual_pkgs:+$_manual_pkgs }$_mpkg"
            done 3<"$MISSING_TMP"
            _manual_cmd="$(format_pkg_cmd "$_manual_pkgs")"
            if [ -n "$_manual_cmd" ]; then
                echo "      Install manually with: $_manual_cmd"
            fi
        else
            echo "      Install the missing tools above using your system package manager."
        fi
        rm -f "$DEPS_TMP" "$MISSING_TMP"
        SYNC_TMP_FILES=""
        return 0
    fi

    echo ""
    echo "==> Optional Dependency Installer Wizard"
    APT_UPDATED=false
    while IFS='|' read -r _dep _min_ver _used_by <&3; do
        [ -n "$_dep" ] || continue
        _pkg="$(map_pkg_name "$_dep")"
        _cmd_preview="$(format_pkg_cmd "$_pkg")"
        printf "  [?] Install '%s' (used by: %s) via '%s'? [y/N]: " "$_dep" "$_used_by" "$_cmd_preview"
        if ! read -r _reply; then
            echo ""
            echo "  [*] Input closed; skipping remaining optional dependencies."
            break
        fi
        case "$_reply" in
            [yY]|[yY][eE][sS])
                echo "  ==> Installing $_pkg..."
                if run_pkg_install "$_pkg"; then
                    if command -v "$_dep" >/dev/null 2>&1; then
                        echo "  [+] Installed '$_dep'."
                    else
                        echo "  [!] Package '$_pkg' finished, but '$_dep' was not found in PATH."
                    fi
                else
                    echo "  [!] Failed to install '$_pkg'. You can install it manually later."
                fi
                ;;
            *)
                echo "  [*] Skipped '$_dep'."
                ;;
        esac
    done 3<"$MISSING_TMP"

    rm -f "$DEPS_TMP" "$MISSING_TMP"
    SYNC_TMP_FILES=""
}

if [ "$SKIP_DEPS" = "false" ] && [ "$BINARIES_ONLY" = "false" ]; then
    check_and_install_dependencies
fi

# POSIX binary-file probe: returns 0 if the file has a known binary extension
# (case-insensitive) or contains NUL bytes in its first 8 KiB.
is_binary_file() {
    _ib_path="$1"
    [ -f "$_ib_path" ] || return 1
    _ib_lower="$(printf '%s' "$_ib_path" | LC_ALL=C tr '[:upper:]' '[:lower:]')"
    case "$_ib_lower" in
        *.ttf|*.otf|*.woff|*.woff2|*.png|*.jpg|*.jpeg|*.webp|*.gif|*.bmp|*.ico|*.avif|*.pdf|*.zip|*.tar|*.gz|*.xz|*.bz2|*.zst|*.7z|*.bin|*.so|*.wasm|*.db|*.sqlite|*.mp3|*.mp4)
            return 0
            ;;
    esac
    _ib_nuls="$(dd if="$_ib_path" bs=8192 count=1 2>/dev/null | LC_ALL=C tr -cd '\000' | wc -c)"
    [ "${_ib_nuls:-0}" -gt 0 ]
}

# Interactively review staged upstream files in $CONFIG_DIR/<dir>/.updates/
# before printing the final summary. Runs in interactive terminals when -y is
# not set; defaults to [N]o so user files are never overwritten unprompted.
# (Shares sync_tracked_dir's line-oriented .upstream-hashes format: filenames
# with literal newlines are unsupported.)
prompt_staged_updates() {
    # Only prompt in interactive terminals when -y/--yes was not passed.
    if [ ! -t 0 ] || [ "$ASSUME_YES" = "true" ]; then
        return 0
    fi

    _psu_has_any=false
    for _psu_dir in scripts templates layouts plugins imh fonts; do
        _psu_upd="$CONFIG_DIR/$_psu_dir/.updates"
        if [ -d "$_psu_upd" ] && [ -n "$(find "$_psu_upd" -type f 2>/dev/null | head -n 1)" ]; then
            _psu_has_any=true
            break
        fi
    done

    if [ "$_psu_has_any" != "true" ]; then
        return 0
    fi

    echo ""
    echo "==> Staged Upstream Updates Review"
    echo "    (Default is [N]o to keep your current copy; press 'd' to view diff -u)"

    _psu_eof=false
    _psu_fonts_updated=false

    for _psu_entry in \
        "scripts:script" \
        "templates:template" \
        "layouts:layout" \
        "plugins:plugin" \
        "imh:IMH document" \
        "fonts:font"
    do
        if [ "$_psu_eof" = "true" ]; then
            break
        fi
        _psu_dir="${_psu_entry%%:*}"
        _psu_cat="${_psu_entry#*:}"
        _psu_dst="$CONFIG_DIR/$_psu_dir"
        _psu_upd="$_psu_dst/.updates"
        _psu_manifest="$_psu_dst/.upstream-hashes"

        [ -d "$_psu_upd" ] || continue

        _psu_list="$(mktemp "${TMPDIR:-/tmp}/bm-staged-list.XXXXXX")"
        SYNC_TMP_FILES="$_psu_list"
        (cd -- "$_psu_upd" && find . -type f | sed 's|^\./||' | sort) > "$_psu_list"

        if [ ! -s "$_psu_list" ]; then
            rm -f "$_psu_list"
            SYNC_TMP_FILES=""
            continue
        fi

        while IFS= read -r _psu_rel <&3; do
            [ -n "$_psu_rel" ] || continue
            _psu_upd_file="$_psu_upd/$_psu_rel"
            _psu_dst_file="$_psu_dst/$_psu_rel"
            [ -f "$_psu_upd_file" ] || continue

            if [ -d "$_psu_dst_file" ]; then
                echo "  [!] Skipping $_psu_cat '$_psu_rel': destination '$_psu_dst_file' is a directory."
                continue
            fi

            if [ ! -r "$_psu_upd_file" ]; then
                echo "  [!] Skipping $_psu_cat '$_psu_rel': staged file is not readable."
                continue
            fi

            _psu_upd_hash="$(hash_file "$_psu_upd_file" || true)"
            if [ -z "$_psu_upd_hash" ]; then
                echo "  [!] Skipping $_psu_cat '$_psu_rel': failed to hash staged file."
                continue
            fi

            _psu_prev_hash=""
            if [ -f "$_psu_manifest" ]; then
                _psu_prev_hash="$(SYNC_REL="$_psu_rel" awk '{ sp = index($0, " "); if (sp > 0 && substr($0, sp + 1) == ENVIRON["SYNC_REL"]) { print substr($0, 1, sp - 1); exit } }' "$_psu_manifest" 2>/dev/null || true)"
            fi
            _psu_dst_hash=""
            if [ -f "$_psu_dst_file" ] && [ -r "$_psu_dst_file" ]; then
                _psu_dst_hash="$(hash_file "$_psu_dst_file" || true)"
            fi

            if [ -L "$_psu_dst_file" ]; then
                _psu_status="existing symlink + upstream available"
            elif [ ! -f "$_psu_dst_file" ]; then
                _psu_status="new upstream file"
            elif [ -z "$_psu_prev_hash" ]; then
                _psu_status="existing local copy + upstream available"
            elif [ -z "$_psu_dst_hash" ] || [ "$_psu_dst_hash" != "$_psu_prev_hash" ]; then
                _psu_status="locally modified + upstream updated"
            else
                _psu_status="upstream updated"
            fi

            while true; do
                printf "  [?] Install updated %s '%s' (%s)? [y/N/d]: " "$_psu_cat" "$_psu_rel" "$_psu_status"
                if ! read -r _psu_reply; then
                    echo ""
                    echo "  [*] Input closed; skipping remaining staged updates."
                    _psu_eof=true
                    break
                fi

                case "$_psu_reply" in
                    [dD]|[dD][iI][fF][fF])
                        if is_binary_file "$_psu_upd_file" || { [ -f "$_psu_dst_file" ] && is_binary_file "$_psu_dst_file"; }; then
                            echo "  [*] Binary file; diff preview unavailable."
                        elif ! command -v diff >/dev/null 2>&1; then
                            echo "  [*] 'diff' command not found."
                        else
                            _psu_diff_rc=0
                            if [ ! -f "$_psu_dst_file" ]; then
                                diff -u -- /dev/null "$_psu_upd_file" || _psu_diff_rc=$?
                            else
                                diff -u -- "$_psu_dst_file" "$_psu_upd_file" || _psu_diff_rc=$?
                            fi
                            if [ "$_psu_diff_rc" -gt 1 ]; then
                                echo "  [!] 'diff -u' failed (exit code $_psu_diff_rc)."
                            fi
                        fi
                        ;;
                    [yY]|[yY][eE][sS])
                        if [ -L "$_psu_dst_file" ]; then
                            if [ -f "$_psu_dst_file" ] && [ -r "$_psu_dst_file" ]; then
                                cp -f "$_psu_dst_file" "${_psu_dst_file}.bak"
                                echo "  [*] Backed up symlink target: $_psu_rel -> ${_psu_rel}.bak"
                            fi
                            rm -f "$_psu_dst_file"
                        elif [ -f "$_psu_dst_file" ]; then
                            if [ -z "$_psu_prev_hash" ] || [ -z "$_psu_dst_hash" ] || [ "$_psu_dst_hash" != "$_psu_prev_hash" ]; then
                                if [ -r "$_psu_dst_file" ]; then
                                    cp -f "$_psu_dst_file" "${_psu_dst_file}.bak"
                                    echo "  [*] Backed up modified $_psu_cat file: $_psu_rel -> ${_psu_rel}.bak"
                                else
                                    echo "  [!] Could not read existing '$_psu_dst_file' for backup; skipping."
                                    break
                                fi
                            fi
                        fi
                        mkdir -p "$(dirname "$_psu_dst_file")"
                        cp -f "$_psu_upd_file" "$_psu_dst_file"
                        case "$_psu_rel" in
                            *.sh) chmod +x "$_psu_dst_file" ;;
                        esac

                        _psu_tmp_hashes="$(mktemp "${TMPDIR:-/tmp}/bm-staged-hashes.XXXXXX")"
                        SYNC_TMP_FILES="${_psu_list}${SYNC_TMP_NL}${_psu_tmp_hashes}"
                        if [ -f "$_psu_manifest" ]; then
                            SYNC_REL="$_psu_rel" awk '{ sp = index($0, " "); if (!(sp > 0 && substr($0, sp + 1) == ENVIRON["SYNC_REL"])) print }' "$_psu_manifest" > "$_psu_tmp_hashes"
                        fi
                        printf '%s %s\n' "$_psu_upd_hash" "$_psu_rel" >> "$_psu_tmp_hashes"
                        mv -f "$_psu_tmp_hashes" "$_psu_manifest"
                        SYNC_TMP_FILES="$_psu_list"

                        rm -f "$_psu_upd_file"
                        if [ "$_psu_dir" = "fonts" ]; then
                            _psu_fonts_updated=true
                        fi
                        echo "  [+] Updated $_psu_cat file -> $_psu_dst_file"
                        break
                        ;;
                    ""|[nN]|[nN][oO])
                        echo "  [*] Kept current $_psu_cat file: $_psu_rel (staged copy remains in $_psu_upd)"
                        break
                        ;;
                    *)
                        echo "  [!] Please answer 'y' (install), 'n' (keep current), or 'd' (diff)."
                        ;;
                esac
            done

            if [ "$_psu_eof" = "true" ]; then
                break
            fi
        done 3<"$_psu_list"

        rm -f "$_psu_list"
        SYNC_TMP_FILES=""

        # Clean up any empty subdirectories inside .updates/ (and .updates/ itself if empty)
        if [ -d "$_psu_upd" ]; then
            find "$_psu_upd" -depth -type d -exec rmdir {} + 2>/dev/null || true
        fi
    done

    if [ "$_psu_fonts_updated" = "true" ] && [ "$(uname -s 2>/dev/null || echo "Unknown")" != "Darwin" ]; then
        if command -v fc-cache >/dev/null 2>&1; then
            fc-cache -f "${XDG_DATA_HOME:-$HOME/.local/share}/fonts" 2>/dev/null || true
        fi
    fi
}

prompt_staged_updates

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
echo "    bmserver     - Lightweight self-hosted profile sync server daemon"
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
