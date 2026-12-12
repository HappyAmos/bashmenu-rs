# BashMenu-RS Roadmap

This roadmap outlines planned improvements for BashMenu-RS. It builds on what
already exists in the workspace today—compiled Rust binaries, the `get.sh`
pre-built installer, `.deb` packages, `cargo-binstall` metadata, `/dev/fb0`
framebuffer rendering with `fontdue`, and the 16-family HTML layout engine—and
focuses on cleaner system integration, easier installs, and ongoing polish.

> Milestones below reflect current priorities and are not fixed release dates.
> Contributions and feedback are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).

---

## 1. XDG Base Directory Alignment

Today, `install.sh` places both user-editable configuration and static
reference files (`assets/` and `locales/`) inside `~/.config/bashmenu/`. Moving
to standard XDG Base Directory paths separates user settings from read-only
application data and prepares BashMenu-RS for clean OS package installs:

- **Application data (`$XDG_DATA_HOME/bashmenu`, default
  `~/.local/share/bashmenu`):** Move shipped read-only reference material
  (`assets/` documentation, sample demos, and bundled `locales/` catalogs) out
  of `~/.config/bashmenu/`.
- **System-wide package fallback (`/usr/share/bashmenu`):** Resolve shared
  `assets/` and `locales/` from `/usr/share/bashmenu` first or as a fallback
  for `.deb` and distro-packaged installations, while still honoring user
  overrides in `$XDG_DATA_HOME/bashmenu`.
- **User configuration (`$XDG_CONFIG_HOME/bashmenu`, default
  `~/.config/bashmenu`):** Keep `~/.config/bashmenu/` strictly for
  user-editable files (`bashmenu.yml`, `bashmenu.mnu`, `bashmenu.themes`,
  `shortcuts.yml`, `cheat.yml`, `layouts/`, `scripts/`, `templates/`,
  `notebooks/`, and personal overrides).
- **Disposable cache (`$XDG_CACHE_HOME/bashmenu`, default
  `~/.cache/bashmenu`):** Keep all temporary and disposable caches isolated in
  the cache directory.
- **Seamless migration:** Detect legacy `assets/` and `locales/` paths under
  `~/.config/bashmenu/` during upgrades so existing user menus and `{info:...}`
  links continue working without manual cleanup.

---

## 2. Pre-Built Binary & Packaging

BashMenu-RS already ships multi-platform release archives with
`SHA256SUMS.txt` verification via `get.sh` (preferring static `musl` builds on
Linux), Debian/Ubuntu `.deb` packages, and `cargo-binstall` metadata in
`crates/bashmenu-cli/Cargo.toml`. Next steps expand installation and updates
without requiring a Rust toolchain:

- **In-app pre-built binary self-updater:** Add a built-in update flow that
  fetches and verifies `SHA256SUMS.txt` and pre-built GitHub Release archives
  directly from `bashmenu`, replacing workflows that currently assume `git` and
  `cargo` are installed locally.
- **Windows `install.ps1` parity:** Provide a PowerShell bootstrap and
  installer script matching `get.sh` and `install.sh` for Windows `.zip`
  release bundles, handling checksum verification, `PATH` setup, and Windows
  config/data directories.
- **Additional package managers & distros:** Publish a Homebrew tap
  (`brew install`) for macOS and Linux, and expand Linux packaging beyond
  `.deb` (such as `.rpm`, Arch AUR, or Nix packages).

---

## 3. Ongoing Platform & TUI Polish

Alongside directory hygiene and packaging, work continues on hardware console
support, localization, and layout flexibility:

- **Linux `/dev/fb0` framebuffer refinements:** Improve font metrics, cell
  sizing, and fallback glyph coverage on top of the current `fontdue`
  TrueType/OpenType Nerd Font rasterizer (`settings.framebuffer_font`) and
  full-resolution pixel wallpaper compositor.
- **Community locales & translations:** Expand language coverage beyond the
  bundled translations using `ymlcheck -l` parity validation and improve
  Right-To-Left (RTL) spacing across modals and editors. See
  [TRANSLATIONS.md](TRANSLATIONS.md) to contribute a translation.
- **HTML layout ecosystem:** Add new templates across the 16 validated app and
  modal layout families (`defaults/layouts/*.html`), refine `data-slot` and
  `<object>` ergonomics, and strengthen `ymlcheck -H` authoring feedback. See
  [HTML Layouts Reference](assets/docs/layouts.md).
