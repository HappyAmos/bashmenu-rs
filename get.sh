#!/bin/sh
# ==============================================================================
# SCRIPT: get.sh
# DESCRIPTION: Downloads, verifies (SHA-256), and installs pre-built
#              BashMenu-RS release binaries and default assets.
# USAGE:       curl --proto '=https' --tlsv1.2 -fsSL \
#                https://raw.githubusercontent.com/HappyAmos/bashmenu-rs/main/get.sh | sh
#              sh get.sh [--version vX.Y.Z] [--target TRIPLE] [--merge] [--overwrite] [-y]
# DEPENDENCIES: curl
# OPTIONAL:    wget, sha256sum, shasum
# ==============================================================================

set -eu

REPO="${BASHMENU_REPO:-HappyAmos/bashmenu-rs}"
VERSION=""
TARGET_OVERRIDE=""
INSTALL_ARGS=""

usage() {
    cat <<'EOF'
Usage: get.sh [OPTIONS]

Downloads and verifies a pre-built BashMenu-RS release tarball from GitHub
Releases, then delegates installation to the bundle's ./install.sh.

Options:
  -v, --version TAG       Install a specific release tag (e.g. v0.1.15; default: latest)
      --testing           Install the rolling testing build (same as --version testing)
      --nightly           Install the rolling nightly pre-release (same as --version nightly)
      --weekly, --stable  Install the latest stable/weekly release (default)
      --target TRIPLE     Override detected Rust target triple
      --binaries-only     Update binaries, assets, locales, and man page without touching user configs
      --merge             Pass --merge to install.sh (merge new menu items)
      --update-menu       Pass --update-menu to install.sh
      --update-scripts    Pass --update-scripts to install.sh (apply pending script updates)
      --update-layouts    Pass --update-layouts to install.sh (apply pending layout updates)
      --update-plugins    Pass --update-plugins to install.sh (apply pending plugin updates)
      --update-templates  Pass --update-templates to install.sh (apply pending template updates)
      --update-imh        Pass --update-imh to install.sh (apply pending IMH document updates)
      --update-fonts      Pass --update-fonts to install.sh (apply pending bundled font updates)
      --overwrite         Pass --overwrite to install.sh (backs up ~/.config/bashmenu first)
  -y, --yes               Pass --yes to install.sh (non-interactive)
      --notify            Pass --notify to install.sh
  -h, --help              Display this help message and exit
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        -v|--version)
            if [ "$#" -lt 2 ]; then
                echo "Error: $1 requires a release tag argument (e.g. v0.1.14)." >&2
                exit 1
            fi
            VERSION="$2"
            shift 2
            ;;
        --version=*)
            VERSION="${1#*=}"
            shift
            ;;
        --testing)
            VERSION="testing"
            shift
            ;;
        --nightly)
            VERSION="nightly"
            shift
            ;;
        --weekly|--stable)
            VERSION=""
            shift
            ;;
        --target)
            if [ "$#" -lt 2 ]; then
                echo "Error: --target requires a target triple argument." >&2
                exit 1
            fi
            TARGET_OVERRIDE="$2"
            shift 2
            ;;
        --target=*)
            TARGET_OVERRIDE="${1#*=}"
            shift
            ;;
        --binaries-only|--merge|--merge-menu|--update-menu|--reset-menu|--update-scripts|--update-layouts|--update-plugins|--update-templates|--update-imh|--update-fonts|--overwrite|-y|--yes|--notify)
            INSTALL_ARGS="$INSTALL_ARGS $1"
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: Unknown option '$1'. Run with --help for usage." >&2
            exit 1
            ;;
    esac
done

download_file() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 --retry 3 --retry-delay 2 -fsSL "$url" -o "$dest"
    elif command -v wget >/dev/null 2>&1; then
        wget --https-only --tries=3 --waitretry=2 -qO "$dest" "$url"
    else
        echo "Error: Neither 'curl' nor 'wget' was found. Please install one and retry." >&2
        exit 1
    fi
}

fetch_text() {
    url="$1"
    if command -v curl >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 --retry 3 --retry-delay 2 -fsSL "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget --https-only --tries=3 --waitretry=2 -qO- "$url"
    else
        echo "Error: Neither 'curl' nor 'wget' was found. Please install one and retry." >&2
        exit 1
    fi
}

detect_target() {
    if [ -n "$TARGET_OVERRIDE" ]; then
        printf '%s\n' "$TARGET_OVERRIDE"
        return
    fi

    os="$(uname -s 2>/dev/null || echo unknown)"
    arch="$(uname -m 2>/dev/null || echo unknown)"

    case "$os" in
        Linux)
            case "$arch" in
                x86_64|amd64)
                    # Prefer static musl binary for maximum distro/glibc compatibility
                    printf '%s\n' "x86_64-unknown-linux-musl"
                    ;;
                aarch64|arm64)
                    printf '%s\n' "aarch64-unknown-linux-musl"
                    ;;
                *)
                    echo "Error: Unsupported Linux architecture '$arch'." >&2
                    exit 1
                    ;;
            esac
            ;;
        Darwin)
            case "$arch" in
                arm64|aarch64)
                    printf '%s\n' "aarch64-apple-darwin"
                    ;;
                x86_64)
                    printf '%s\n' "x86_64-apple-darwin"
                    ;;
                *)
                    echo "Error: Unsupported macOS architecture '$arch'." >&2
                    exit 1
                    ;;
            esac
            ;;
        *)
            echo "Error: Unsupported OS '$os'. Download a release archive from https://github.com/$REPO/releases or build from source." >&2
            exit 1
            ;;
    esac
}

resolve_latest_tag() {
    api_url="https://api.github.com/repos/$REPO/releases/latest"
    json="$(fetch_text "$api_url")"
    tag="$(printf '%s\n' "$json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    if [ -z "$tag" ]; then
        echo "Error: Could not determine latest release tag from $api_url." >&2
        exit 1
    fi
    printf '%s\n' "$tag"
}

verify_sha256() {
    archive_path="$1"
    archive_name="$2"
    sums_path="$3"

    expected="$(awk -v name="$archive_name" '$2 == name || $2 == ("*" name) { print $1; exit }' "$sums_path")"
    if [ -z "$expected" ]; then
        echo "Error: No SHA-256 entry for '$archive_name' found in SHA256SUMS.txt." >&2
        exit 1
    fi

    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "$archive_path" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
        actual="$(shasum -a 256 "$archive_path" | awk '{print $1}')"
    else
        echo "Error: Neither 'sha256sum' nor 'shasum' was found to verify archive integrity." >&2
        exit 1
    fi

    if [ "$actual" != "$expected" ]; then
        echo "Error: SHA-256 checksum mismatch for $archive_name!" >&2
        echo "  Expected: $expected" >&2
        echo "  Actual:   $actual" >&2
        exit 1
    fi
    echo "  [+] Verified SHA-256: $actual"
}

echo "==================================================================="
echo "          BashMenu-RS Pre-Built Binary Installer                   "
echo "==================================================================="

TARGET="$(detect_target)"
if [ -z "$VERSION" ]; then
    echo "==> Resolving latest release from github.com/$REPO..."
    VERSION="$(resolve_latest_tag)"
fi

echo "==> Target:  $TARGET"
echo "==> Version: $VERSION"

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/bashmenu-get.XXXXXX")"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT INT TERM

BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
SUMS_PATH="$TMP_DIR/SHA256SUMS.txt"

echo "==> Downloading SHA256SUMS.txt..."
download_file "$BASE_URL/SHA256SUMS.txt" "$SUMS_PATH"

ARCHIVE_NAME="bashmenu-rs-${VERSION}-${TARGET}.tar.gz"
# Graceful fallback to gnu if an older release only published aarch64-unknown-linux-gnu
if ! grep -q "$ARCHIVE_NAME" "$SUMS_PATH" && [ "$TARGET" = "aarch64-unknown-linux-musl" ]; then
    TARGET="aarch64-unknown-linux-gnu"
    ARCHIVE_NAME="bashmenu-rs-${VERSION}-${TARGET}.tar.gz"
    echo "==> Falling back to $TARGET for release $VERSION..."
fi

ARCHIVE_PATH="$TMP_DIR/$ARCHIVE_NAME"
echo "==> Downloading $ARCHIVE_NAME..."
download_file "$BASE_URL/$ARCHIVE_NAME" "$ARCHIVE_PATH"

echo "==> Verifying archive integrity..."
verify_sha256 "$ARCHIVE_PATH" "$ARCHIVE_NAME" "$SUMS_PATH"

echo "==> Extracting archive..."
tar -xzf "$ARCHIVE_PATH" -C "$TMP_DIR"

EXTRACT_DIR="$TMP_DIR/bashmenu-rs-${VERSION}-${TARGET}"
if [ ! -f "$EXTRACT_DIR/install.sh" ]; then
    echo "Error: Extracted release bundle is missing install.sh." >&2
    exit 1
fi

echo "==> Running bundle installer..."
# shellcheck disable=SC2086
sh "$EXTRACT_DIR/install.sh" $INSTALL_ARGS
