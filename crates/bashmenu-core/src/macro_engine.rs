//! 6-tier macro placeholder interpolation engine for BashMenu.
//!
//! Evaluates placeholders in priority order:
//! 1. Environment variables: `{env:VAR_NAME}`
//! 2. Runtime & system builtins: `{home}`, `{dev_dir}`, `{defaults_dir}`, `{config_dir}`, `{scripts_dir}`, `{user}`, `{theme}`, etc.
//! 3. Configuration properties: `{user.<key>}`, `{settings.<key>}`, `{app.<key>}`
//! 4. CP437 ASCII codes: `{ascii:NNN}`
//! 5. Adaptive glyphs: `{nf:[char]:[hex]:[emoji]}`
//! 6. Context variables: `{window_width}`, `{screen_width}`, etc.

use crate::config::BashMenuConfig;
use crate::glyph::{parse_ascii_val, resolve_glyph};
use regex::{Captures, Regex};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Process-wide path resolution mode controlling default `{config_dir}`,
/// `{notebooks_dir}`, and isolation flags in [`MacroContext::new`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RuntimePathMode {
    /// Standard user configuration mode (`{home}/.config/bashmenu`).
    #[default]
    Standard,
    /// Repository isolation mode (`--repo`): `{dev_dir}` is `dev_dir`,
    /// `{config_dir}` and `{notebooks_dir}` resolve to `{dev_dir}/defaults`.
    Repo {
        /// Repository root directory (`{dev_dir}`).
        dev_dir: PathBuf,
    },
    /// Local directory isolation mode (`--local`): `{config_dir}` resolves to
    /// `config_dir` (e.g. current working directory), `{notebooks_dir}` to
    /// `{config_dir}/notebooks`, and `{command:...}` macros are disabled.
    Local {
        /// Local working directory used as `{config_dir}`.
        config_dir: PathBuf,
    },
    /// Unconfigured in-memory defaults mode (`--no-config`): no disk config is
    /// read or written, and the terminal window title displays `UNCONFIGURED - <cwd>`.
    NoConfig {
        /// Current working directory captured when `--no-config` was launched.
        cwd: PathBuf,
    },
}

fn runtime_path_mode_lock() -> &'static RwLock<RuntimePathMode> {
    static MODE: OnceLock<RwLock<RuntimePathMode>> = OnceLock::new();
    MODE.get_or_init(|| RwLock::new(RuntimePathMode::Standard))
}

#[cfg(test)]
pub(crate) static RUNTIME_MODE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Environment variable propagated to child processes when `--no-save` (`-N`)
/// is active so every tool in the suite honors read-only / no-save mode.
pub const ENV_NO_SAVE: &str = "BASHMENU_NO_SAVE";

/// Standard user-facing error message displayed when a save is blocked by
/// `--no-save` (`-N`) mode.
pub const NO_SAVE_ERROR_MSG: &str = "Saving is disabled (--no-save mode active).";

static NO_SAVE_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Enables or disables process-wide `--no-save` mode (in-memory atomic flag).
pub fn set_no_save_mode(enabled: bool) {
    NO_SAVE_MODE.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Initializes process-wide `--no-save` mode from a CLI `--no-save` (`-N`)
/// flag or inherited `BASHMENU_NO_SAVE` environment variable. When active,
/// exports `BASHMENU_NO_SAVE=1` so every spawned child app inherits it.
pub fn init_no_save_mode(cli_no_save: bool) -> bool {
    let active = cli_no_save || is_no_save_env_set();
    set_no_save_mode(active);
    if active {
        std::env::set_var(ENV_NO_SAVE, "1");
    }
    active
}

fn is_no_save_env_set() -> bool {
    std::env::var(ENV_NO_SAVE)
        .map(|v| {
            let t = v.trim();
            !t.is_empty()
                && !t.eq_ignore_ascii_case("0")
                && !t.eq_ignore_ascii_case("false")
                && !t.eq_ignore_ascii_case("off")
        })
        .unwrap_or(false)
}

/// Returns `true` when `--no-save` (`-N`) or `BASHMENU_NO_SAVE=1` is active.
pub fn is_no_save_mode() -> bool {
    NO_SAVE_MODE.load(std::sync::atomic::Ordering::Relaxed) || is_no_save_env_set()
}

/// Sets the process-wide [`RuntimePathMode`] inherited by [`MacroContext::new`].
pub fn set_runtime_path_mode(mode: RuntimePathMode) {
    if let Ok(mut guard) = runtime_path_mode_lock().write() {
        *guard = mode;
    }
}

/// Returns the active process-wide [`RuntimePathMode`].
pub fn get_runtime_path_mode() -> RuntimePathMode {
    runtime_path_mode_lock()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Initializes the process-wide [`RuntimePathMode`] from CLI `--local` / `--repo`
/// flags (with optional `BASHMENU_REPO_DIR` / `BASHMENU_LOCAL_DIR` environment
/// fallback when neither CLI flag is passed) and returns the active mode.
pub fn init_runtime_path_mode(local: bool, repo: bool) -> RuntimePathMode {
    let mode = if repo {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/"));
        let user_cfg = crate::config::get_user_config_dir();
        let dev_dir = resolve_dev_dir(&home, &user_cfg);
        RuntimePathMode::Repo { dev_dir }
    } else if local {
        let config_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        RuntimePathMode::Local { config_dir }
    } else if let Ok(rdir) = std::env::var("BASHMENU_REPO_DIR") {
        let trimmed = rdir.trim();
        if !trimmed.is_empty() {
            RuntimePathMode::Repo {
                dev_dir: PathBuf::from(trimmed),
            }
        } else {
            RuntimePathMode::Standard
        }
    } else if let Ok(ldir) = std::env::var("BASHMENU_LOCAL_DIR") {
        let trimmed = ldir.trim();
        if !trimmed.is_empty() {
            RuntimePathMode::Local {
                config_dir: PathBuf::from(trimmed),
            }
        } else {
            RuntimePathMode::Standard
        }
    } else if let Ok(ncdir) = std::env::var("BASHMENU_NO_CONFIG_DIR") {
        let trimmed = ncdir.trim();
        if !trimmed.is_empty() {
            RuntimePathMode::NoConfig {
                cwd: PathBuf::from(trimmed),
            }
        } else {
            RuntimePathMode::Standard
        }
    } else {
        RuntimePathMode::Standard
    };
    set_runtime_path_mode(mode.clone());
    mode
}

/// Appends `--repo` or `--local` (and matching environment variables) to a
/// companion suite [`std::process::Command`] according to the active
/// [`RuntimePathMode`].
pub fn apply_runtime_mode_args(cmd: &mut std::process::Command) {
    match get_runtime_path_mode() {
        RuntimePathMode::Repo { dev_dir } => {
            cmd.arg("--repo");
            cmd.env("BASHMENU_REPO_DIR", dev_dir);
            cmd.env_remove("BASHMENU_LOCAL_DIR");
            cmd.env_remove("BASHMENU_NO_CONFIG_DIR");
        }
        RuntimePathMode::Local { config_dir } => {
            cmd.arg("--local");
            cmd.env("BASHMENU_LOCAL_DIR", config_dir);
            cmd.env_remove("BASHMENU_REPO_DIR");
            cmd.env_remove("BASHMENU_NO_CONFIG_DIR");
        }
        RuntimePathMode::NoConfig { cwd } => {
            cmd.env("BASHMENU_NO_CONFIG_DIR", cwd);
            cmd.env_remove("BASHMENU_REPO_DIR");
            cmd.env_remove("BASHMENU_LOCAL_DIR");
        }
        RuntimePathMode::Standard => {}
    }
}

/// Runtime context passed into the macro interpolation engine
#[derive(Debug, Clone)]
pub struct MacroContext<'a> {
    /// Active application configuration
    pub config: &'a BashMenuConfig,
    /// Active configuration directory (`~/.config/bashmenu`, `{defaults_dir}` under `--repo`, or `<cwd>` under `--local`)
    pub config_dir: PathBuf,
    /// User home directory
    pub home_dir: PathBuf,
    /// Development/repository root directory where bashmenu-rs resides
    pub dev_dir: PathBuf,
    /// Full path to active bashmenu.yml file (if explicitly known)
    pub config_path: Option<PathBuf>,
    /// Full path to active bashmenu.mnu file (if explicitly known)
    pub menu_path: Option<PathBuf>,
    /// Full path to active bashmenu.themes file (if explicitly known)
    pub themes_path: Option<PathBuf>,
    /// Full path to active shortcuts.yml file (if explicitly known)
    pub shortcuts_path: Option<PathBuf>,
    /// Full path to active cheat.yml file (if explicitly known)
    pub cheat_path: Option<PathBuf>,
    /// Explicit terminal color mode label override (e.g. "truecolor", "256 color")
    pub color_mode: Option<String>,
    /// Explicit TTY mode label override (e.g. "virtual console (tty)", "pty")
    pub tty_mode: Option<String>,
    /// Active live HTML layout filename override (e.g. "menu.html", "menu-minimal.html")
    pub layout: Option<String>,
    /// Active live HTML note layout filename override (e.g. "note-layout.html")
    pub note_layout: Option<String>,
    /// Optional runtime override for `{nf:...}` adaptive glyph rendering (e.g.,
    /// forced `false` on a raw Linux virtual console) without mutating
    /// `config.settings.use_nerd_fonts`, so `{settings.use_nerd_fonts}` always
    /// reflects the saved configuration value.
    pub use_nerd_fonts: Option<bool>,
    /// Application release version from Cargo.toml workspace.package.version
    pub version: String,
    /// Whether running in repository isolation mode (`--repo`)
    pub repo_mode: bool,
    /// Whether running in local isolation mode (`--local`)
    pub local_mode: bool,
    /// Whether `{command:...}` / `{cmd:...}` shell macro evaluation is permitted
    pub allow_command_macros: bool,
    /// Terminal viewport width
    pub window_width: usize,
    /// Terminal viewport height
    pub window_height: usize,
    /// Full screen width
    pub screen_width: usize,
    /// Extra runtime variables
    pub extra_vars: HashMap<String, String>,
}

/// Returns the full canonical file location (or absolute path) for path.
pub fn full_file_location(path: &Path) -> String {
    let s = if let Ok(canon) = std::fs::canonicalize(path) {
        canon.to_string_lossy().to_string()
    } else if path.is_absolute() {
        path.to_string_lossy().to_string()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path).to_string_lossy().to_string()
    } else {
        path.to_string_lossy().to_string()
    };
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s
    }
}

struct MacroDevCacheEntry {
    home_dir: PathBuf,
    default_cfg_dir: PathBuf,
    dev_dir: PathBuf,
    version: String,
}

/// Process-wide cache for `(home_dir, default_cfg_dir) -> (dev_dir, version)` so
/// frequent [`MacroContext::new`] calls (e.g. during TUI frame rendering) perform
/// zero repeated filesystem walks or `Cargo.toml` reads.
static MACRO_DEV_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<MacroDevCacheEntry>>> =
    std::sync::OnceLock::new();

fn cached_dev_dir_and_version(home_dir: &Path, default_cfg_dir: &Path) -> (PathBuf, String) {
    let lock = MACRO_DEV_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(ref entry) = *guard {
            if entry.home_dir == home_dir && entry.default_cfg_dir == default_cfg_dir {
                return (entry.dev_dir.clone(), entry.version.clone());
            }
        }
    }
    let dev = resolve_dev_dir(home_dir, default_cfg_dir);
    let ver = resolve_workspace_version(&dev);
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(MacroDevCacheEntry {
            home_dir: home_dir.to_path_buf(),
            default_cfg_dir: default_cfg_dir.to_path_buf(),
            dev_dir: dev.clone(),
            version: ver.clone(),
        });
    }
    (dev, ver)
}

impl<'a> MacroContext<'a> {
    /// Creates a default context with detected environment paths, inheriting the
    /// active process-wide [`RuntimePathMode`] (`Standard`, `--repo`, or `--local`).
    pub fn new(config: &'a BashMenuConfig) -> Self {
        let home_dir = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/"));
        let default_cfg_dir = crate::config::get_user_config_dir();
        let (config_dir, dev_dir, version, repo_mode, local_mode, allow_command_macros) =
            match get_runtime_path_mode() {
                RuntimePathMode::Standard | RuntimePathMode::NoConfig { .. } => {
                    let (dev, ver) = cached_dev_dir_and_version(&home_dir, &default_cfg_dir);
                    (default_cfg_dir, dev, ver, false, false, true)
                }
                RuntimePathMode::Repo { dev_dir } => {
                    let defaults = dev_dir.join("defaults");
                    let ver = resolve_workspace_version(&dev_dir);
                    (defaults, dev_dir, ver, true, false, true)
                }
                RuntimePathMode::Local { config_dir } => {
                    let (dev, ver) = cached_dev_dir_and_version(&home_dir, &default_cfg_dir);
                    (config_dir, dev, ver, false, true, false)
                }
            };

        Self {
            config,
            config_dir,
            home_dir,
            dev_dir,
            config_path: None,
            menu_path: None,
            themes_path: None,
            shortcuts_path: None,
            cheat_path: None,
            color_mode: None,
            tty_mode: None,
            layout: None,
            note_layout: None,
            use_nerd_fonts: None,
            version,
            repo_mode,
            local_mode,
            allow_command_macros,
            window_width: 80,
            window_height: 24,
            screen_width: 80,
            extra_vars: HashMap::new(),
        }
    }

    /// Sets an explicit `home_dir` for the context. If `config_dir` still points
    /// at the previous default `{old_home}/.config/bashmenu`, it is updated to
    /// `{new_home}/.config/bashmenu` so `{config_dir}` and `{cache_dir}` inherit `{home}`.
    pub fn with_home_dir(mut self, dir: PathBuf) -> Self {
        let prev_default_cfg = self.home_dir.join(".config/bashmenu");
        if self.config_dir == prev_default_cfg {
            self.config_dir = dir.join(".config/bashmenu");
        }
        self.home_dir = dir;
        self
    }

    /// Sets an explicit `config_dir` for the context.
    pub fn with_config_dir(mut self, dir: PathBuf) -> Self {
        self.config_dir = dir;
        self
    }

    /// Sets an explicit `dev_dir` (repository root) for the context.
    pub fn with_dev_dir(mut self, dir: PathBuf) -> Self {
        self.dev_dir = dir;
        self
    }

    /// Sets whether the context is running in repository isolation mode (`--repo`).
    pub fn with_repo_mode(mut self, repo_mode: bool) -> Self {
        self.repo_mode = repo_mode;
        self
    }

    /// Sets whether the context is running in local isolation mode (`--local`).
    ///
    /// Disables `{command:...}` macro evaluation when `local_mode` is `true`
    /// to prevent passive command execution from untrusted directories.
    pub fn with_local_mode(mut self, local_mode: bool) -> Self {
        self.local_mode = local_mode;
        if local_mode {
            self.allow_command_macros = false;
        }
        self
    }

    /// Controls whether `{command:...}` / `{cmd:...}` shell macros are evaluated.
    pub fn with_allow_command_macros(mut self, allow: bool) -> Self {
        self.allow_command_macros = allow;
        self
    }

    /// Overrides whether `{nf:...}` adaptive glyphs render Nerd Font / emoji
    /// tiers without mutating `config.settings.use_nerd_fonts`.
    pub fn with_use_nerd_fonts(mut self, use_nerd: bool) -> Self {
        self.use_nerd_fonts = Some(use_nerd);
        self
    }

    /// Returns true if running in repository isolation mode (`--repo`).
    pub fn is_repo_mode(&self) -> bool {
        self.repo_mode
    }

    /// Returns true if running in local isolation mode (`--local`).
    pub fn is_local_mode(&self) -> bool {
        self.local_mode
    }

    /// Returns `{defaults_dir}` (`{dev_dir}/defaults`).
    pub fn defaults_dir(&self) -> PathBuf {
        self.dev_dir.join("defaults")
    }

    /// Returns the effective `{config_dir}`:
    /// - `{defaults_dir}` when `--repo` mode is active
    /// - `self.config_dir` otherwise (`~/.config/bashmenu`, or `<cwd>` under `--local`)
    pub fn effective_config_dir(&self) -> PathBuf {
        if self.repo_mode {
            self.defaults_dir()
        } else {
            self.config_dir.clone()
        }
    }

    /// Returns `{notebooks_dir}`:
    /// - `{config_dir}` (`{defaults_dir}`) when `--repo` mode is active
    /// - `{config_dir}/notebooks` otherwise (standard and `--local`)
    pub fn notebooks_dir(&self) -> PathBuf {
        let cfg_dir = self.effective_config_dir();
        if self.repo_mode {
            cfg_dir
        } else {
            cfg_dir.join("notebooks")
        }
    }

    /// Returns `{layouts_dir}` (`{config_dir}/layouts`).
    pub fn layouts_dir(&self) -> PathBuf {
        self.effective_config_dir().join("layouts")
    }

    /// Returns `{plugins_dir}` (`{config_dir}/plugins`).
    pub fn plugins_dir(&self) -> PathBuf {
        self.effective_config_dir().join("plugins")
    }

    /// Returns `{imh_dir}` (`{config_dir}/imh`).
    pub fn imh_dir(&self) -> PathBuf {
        self.effective_config_dir().join("imh")
    }

    /// Returns `{assets_dir}`:
    /// - `{dev_dir}/assets` when `--repo` mode is active (assets live at repo root)
    /// - `{config_dir}/assets` otherwise (standard and `--local`)
    pub fn assets_dir(&self) -> PathBuf {
        if self.repo_mode {
            self.dev_dir.join("assets")
        } else {
            self.effective_config_dir().join("assets")
        }
    }

    /// Returns `{shortcuts_file}` (`{config_dir}/shortcuts.yml`).
    pub fn shortcuts_file(&self) -> PathBuf {
        self.effective_config_dir().join("shortcuts.yml")
    }

    /// Returns the default `{cache_dir}` (`$XDG_CACHE_HOME/bashmenu` or `~/.cache/bashmenu`).
    pub fn default_cache_dir(&self) -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("bashmenu");
            }
        }
        self.home_dir.join(".cache/bashmenu")
    }

    /// Returns `{fonts_dir}`: the smartest existing user or system font storage
    /// directory on the current platform (`$XDG_DATA_HOME/fonts`,
    /// `~/.local/share/fonts`, `~/.fonts`, `/usr/local/share/fonts`,
    /// `/usr/share/fonts`, macOS `Library/Fonts`, or Windows `Fonts`).
    pub fn fonts_dir(&self) -> PathBuf {
        resolve_fonts_dir(&self.home_dir)
    }

    /// Sets an explicit application version for the context.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// Alias for `with_version`.
    pub fn with_app_version(self, version: impl Into<String>) -> Self {
        self.with_version(version)
    }

    /// Sets explicit file paths for environment inspection ({env}/{environment}).
    pub fn with_paths(
        mut self,
        config_path: PathBuf,
        menu_path: PathBuf,
        themes_path: PathBuf,
        shortcuts_path: PathBuf,
        cheat_path: PathBuf,
    ) -> Self {
        self.config_path = Some(config_path);
        self.menu_path = Some(menu_path);
        self.themes_path = Some(themes_path);
        self.shortcuts_path = Some(shortcuts_path);
        self.cheat_path = Some(cheat_path);
        self
    }

    /// Sets an explicit terminal color mode label for `{color_mode}`.
    pub fn with_color_mode(mut self, color_mode: impl Into<String>) -> Self {
        self.color_mode = Some(color_mode.into());
        self
    }

    /// Sets an explicit TTY mode label for `{tty_mode}`.
    pub fn with_tty_mode(mut self, tty_mode: impl Into<String>) -> Self {
        self.tty_mode = Some(tty_mode.into());
        self
    }

    /// Sets the active live HTML layout name for `{layout}` and `{layout_file}`.
    pub fn with_layout(mut self, layout: impl Into<String>) -> Self {
        self.layout = Some(layout.into());
        self
    }

    /// Resolves the active HTML layout stem without the `.html` extension
    /// (e.g. `"menu"`, `"menu-minimal"`).
    pub fn resolve_layout_name(&self) -> String {
        let raw = self
            .layout
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.config
                    .settings
                    .layout
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("menu");
        if raw.len() > 5 && raw[raw.len() - 5..].eq_ignore_ascii_case(".html") {
            raw[..raw.len() - 5].to_string()
        } else {
            raw.to_string()
        }
    }

    /// Resolves the full file path to the active HTML layout file
    /// (e.g. `~/.config/bashmenu/layouts/menu-minimal.html`).
    pub fn resolve_layout_path(&self) -> PathBuf {
        let filename = format!("{}.html", self.resolve_layout_name());
        self.effective_config_dir().join("layouts").join(&filename)
    }

    /// Sets the active live HTML note layout name for `{note_layout}` and `{note_layout_file}`.
    pub fn with_note_layout(mut self, layout: impl Into<String>) -> Self {
        self.note_layout = Some(layout.into());
        self
    }

    /// Resolves the active HTML note layout name (without `.html` extension),
    /// defaulting to `"note-layout"`.
    pub fn resolve_note_layout_name(&self) -> String {
        let raw = self
            .note_layout
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.config
                    .settings
                    .note_layout
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("note-layout");
        if raw.len() > 5 && raw[raw.len() - 5..].eq_ignore_ascii_case(".html") {
            raw[..raw.len() - 5].to_string()
        } else {
            raw.to_string()
        }
    }

    /// Resolves the full file path to the active HTML note layout file
    /// (e.g. `~/.config/bashmenu/layouts/note-layout.html`).
    pub fn resolve_note_layout_path(&self) -> PathBuf {
        let filename = format!("{}.html", self.resolve_note_layout_name());
        self.effective_config_dir().join("layouts").join(&filename)
    }

    /// Resolves the current path to bashmenu.yml.
    pub fn resolve_config_path(&self) -> PathBuf {
        self.config_path
            .clone()
            .unwrap_or_else(|| self.effective_config_dir().join("bashmenu.yml"))
    }

    /// Resolves the current path to bashmenu.mnu.
    pub fn resolve_menu_path(&self) -> PathBuf {
        self.menu_path
            .clone()
            .unwrap_or_else(|| self.effective_config_dir().join("bashmenu.mnu"))
    }

    /// Resolves the current path to bashmenu.themes.
    pub fn resolve_themes_path(&self) -> PathBuf {
        self.themes_path
            .clone()
            .unwrap_or_else(|| self.effective_config_dir().join("bashmenu.themes"))
    }

    /// Resolves the current path to shortcuts.yml.
    pub fn resolve_shortcuts_path(&self) -> PathBuf {
        self.shortcuts_path
            .clone()
            .unwrap_or_else(|| self.effective_config_dir().join("shortcuts.yml"))
    }

    /// Resolves the current path to cheat.yml.
    pub fn resolve_cheat_path(&self) -> PathBuf {
        self.cheat_path
            .clone()
            .unwrap_or_else(|| self.effective_config_dir().join("cheat.yml"))
    }

    /// Resolves the path to `assets/about.md` if present on disk, strictly
    /// respecting the active runtime mode (never consulting `dev_dir` unless
    /// `--repo` is active).
    pub fn resolve_about_md_path(&self) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if self.repo_mode {
            candidates.push(self.dev_dir.join("assets/about.md"));
        } else if self.local_mode {
            candidates.push(self.effective_config_dir().join("assets/about.md"));
        } else if matches!(get_runtime_path_mode(), RuntimePathMode::NoConfig { .. }) {
            return None;
        } else {
            candidates.push(self.effective_config_dir().join("assets/about.md"));
            candidates.push(PathBuf::from("/usr/local/share/bashmenu/assets/about.md"));
            candidates.push(PathBuf::from("/opt/bashmenu/assets/about.md"));
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    /// Loads `assets/about.md` (with compile-time fallback), extracts the YAML
    /// frontmatter `title`, and expands all macro placeholders in the Markdown body.
    /// Loads `assets/about.md` (with compile-time fallback), parses YAML
    /// frontmatter (`title`, `width`, `height`), and expands all macro
    /// placeholders in the title and Markdown body.
    pub fn render_env_about_full(&self) -> (MarkdownFrontmatter, String) {
        const DEFAULT_ABOUT_MD: &str = include_str!("../../../assets/about.md");
        let raw = self
            .resolve_about_md_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_else(|| DEFAULT_ABOUT_MD.to_string());

        let (mut fm, body) = parse_markdown_frontmatter_full(&raw);
        let empty_vars = std::collections::BTreeMap::new();
        let doc_vars = resolve_frontmatter_and_vars(&mut fm, body, &empty_vars, self);
        if fm.title.is_none() {
            fm.title = Some("Current Bashmenu Environment".to_string());
        }
        let rendered_body = interpolate_placeholders_with_doc_vars(body, self, &doc_vars);
        (fm, rendered_body)
    }

    /// Loads `assets/about.md` (with compile-time fallback), extracts the YAML
    /// frontmatter `title`, and expands all macro placeholders in the Markdown body.
    /// Returns `(title, rendered_body)`.
    pub fn render_env_about(&self) -> (String, String) {
        let (fm, body) = self.render_env_about_full();
        (
            fm.title
                .unwrap_or_else(|| "Current Bashmenu Environment".to_string()),
            body,
        )
    }

    /// Resolves an `{info:<path>}` file path expression (expanding placeholders
    /// and leading `~`) against `config_dir` (and `dev_dir` strictly when `--repo`
    /// is active).
    pub fn resolve_info_file_path(&self, path_expr: &str) -> PathBuf {
        let expanded_expr = interpolate_placeholders(path_expr.trim(), self);
        let candidate = expand_tilde_path(&expanded_expr, &self.home_dir);
        if candidate.is_absolute() {
            return candidate;
        }
        let in_cfg = self.effective_config_dir().join(&candidate);
        if in_cfg.is_file() {
            return in_cfg;
        }
        if self.repo_mode {
            let in_dev = self.dev_dir.join(&candidate);
            if in_dev.is_file() {
                return in_dev;
            }
        }
        in_cfg
    }

    /// Loads a user-specified Markdown file with optional YAML frontmatter
    /// (`title`, `width`, `height`), expands placeholders and `~` in `path_expr`,
    /// and interpolates placeholders in both the title and Markdown body.
    ///
    /// External `{command:...}` / `{cmd:...}` macros inside the document are
    /// blocked by default unless the caller explicitly appends `:allow-commands`
    /// to `path_expr` (e.g. `{info:/path/to/file.md:allow-commands}`) and
    /// `--local` mode is not active.
    pub fn render_info_file(
        &self,
        path_expr: &str,
    ) -> Result<(MarkdownFrontmatter, String), String> {
        self.render_info_file_with_vars(path_expr, &std::collections::BTreeMap::new())
    }

    /// Reads and renders an `{info:...}` Markdown/HTML file with optional caller
    /// `{var:<name>}` parameter overrides (merging frontmatter `vars:` < `<body data-*>` < `caller_vars`).
    pub fn render_info_file_with_vars(
        &self,
        path_expr: &str,
        caller_vars: &std::collections::BTreeMap<String, String>,
    ) -> Result<(MarkdownFrontmatter, String), String> {
        let (clean_path, macro_allow_commands) = split_info_macro_allow_commands(path_expr);
        let resolved = self.resolve_info_file_path(clean_path);

        let raw = std::fs::read_to_string(&resolved).map_err(|e| {
            format!(
                "Failed to read info markdown file '{}': {}",
                resolved.display(),
                e
            )
        })?;

        let (mut fm, body) = parse_markdown_frontmatter_full(&raw);
        let doc_ctx = self
            .clone()
            .with_allow_command_macros(self.allow_command_macros && macro_allow_commands);
        let doc_vars = resolve_frontmatter_and_vars(&mut fm, body, caller_vars, &doc_ctx);
        if fm.title.is_none() {
            let fallback_title = resolved
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Info")
                .to_string();
            fm.title = Some(fallback_title);
        }
        let cleaned_body = crate::interactive_md::strip_imh_body_wrapper_tags(body);
        let rendered_body =
            interpolate_placeholders_with_doc_vars(&cleaned_body, &doc_ctx, &doc_vars);
        Ok((fm, rendered_body))
    }

    /// Formats the `{env}` / `{environment}` environment overview table.
    pub fn format_env_info(&self) -> String {
        self.render_env_about().1
    }
}

/// Strips an optional trailing `:allow-commands` directive suffix from an
/// `{info:<path>}` / `{imh:<path>}` / `{imarkdown:<path>}` macro argument.
///
/// Returns `(clean_path, allow_commands)`.
pub fn split_info_macro_allow_commands(path_expr: &str) -> (&str, bool) {
    let trimmed = path_expr.trim();
    const SUFFIX: &str = ":allow-commands";
    if trimmed.len() >= SUFFIX.len() {
        let split_at = trimmed.len() - SUFFIX.len();
        if trimmed.is_char_boundary(split_at) && trimmed[split_at..].eq_ignore_ascii_case(SUFFIX) {
            return (trimmed[..split_at].trim_end(), true);
        }
    }
    (trimmed, false)
}

/// Parsed YAML frontmatter metadata from a Markdown popup definition file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownFrontmatter {
    /// Optional popup window title (`title:` in frontmatter)
    pub title: Option<String>,
    /// Optional popup window width in percent of terminal width (`width:` in frontmatter)
    pub width: Option<u16>,
    /// Optional popup window height in percent of terminal height (`height:` in frontmatter)
    pub height: Option<u16>,
    /// When true, `bashmenu-<lang>` fenced code blocks execute interactively
    pub interactive: bool,
    /// Optional auto-refresh interval in seconds (`refresh:` in frontmatter, >= 1)
    pub refresh: Option<u64>,
    /// Optional script block ID to execute on each auto-refresh tick
    /// (`refresh_action:` in frontmatter; defaults to the document's `{run:...}` block)
    pub refresh_action: Option<String>,
    /// Optional read-only document parameter defaults (`vars:` mapping in frontmatter)
    /// exposed via `{var:<name>}`, `BASHMENU_VAR_<UPPER_SNAKE>`, and `BASHMENU_VARS_JSON`.
    pub vars: std::collections::BTreeMap<String, String>,
}

/// Converts a scalar YAML/JSON value (string, number, bool, null) to a `String`.
fn yaml_scalar_to_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Null => Some(String::new()),
        _ => None,
    }
}

/// Parses a positive refresh interval in seconds from a string (`"5"`, `"5s"`).
fn parse_refresh_seconds_str(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    let cleaned = trimmed
        .strip_suffix('s')
        .or_else(|| trimmed.strip_suffix('S'))
        .unwrap_or(trimmed)
        .trim();
    cleaned.parse::<u64>().ok().filter(|&n| n > 0)
}

/// Returns `true` if a caller-supplied `refresh` override explicitly disables auto-refresh.
fn is_refresh_disabled_str(s: &str) -> bool {
    let t = s.trim();
    t.is_empty()
        || t == "0"
        || t.eq_ignore_ascii_case("0s")
        || t.eq_ignore_ascii_case("false")
        || t.eq_ignore_ascii_case("off")
        || t.eq_ignore_ascii_case("none")
}

/// Parses a positive refresh interval in seconds (`5`, `"5"`, `"5s"`).
/// Returns `None` for `0`, negative numbers, `false`, or invalid strings.
fn parse_refresh_seconds(val: &serde_json::Value) -> Option<u64> {
    if let Some(n) = val.as_u64() {
        return (n > 0).then_some(n);
    }
    if let Some(n) = val.as_i64() {
        return (n > 0).then_some(n as u64);
    }
    if let Some(s) = val.as_str() {
        return parse_refresh_seconds_str(s);
    }
    None
}

/// Parses a percentage value from a string (`"80"`, `"80%"`), clamped to `1..=100`.
fn parse_percent_str(s: &str) -> Option<u16> {
    let cleaned = s.trim().trim_end_matches('%').trim();
    cleaned
        .parse::<u16>()
        .ok()
        .filter(|&n| n > 0)
        .map(|n| n.clamp(1, 100))
}

/// Parses a percentage value (`80`, `"80"`, `"80%"`) from a YAML value, clamped to `1..=100`.
fn parse_percent_value(val: &serde_json::Value) -> Option<u16> {
    if let Some(n) = val.as_u64() {
        return (n >= 1).then_some(n.min(100) as u16);
    }
    if let Some(n) = val.as_i64() {
        return (n >= 1).then_some(n.min(100) as u16);
    }
    if let Some(s) = val.as_str() {
        return parse_percent_str(s);
    }
    None
}

/// Returns `true` if `raw_title` contains an unescaped `{var:title}` reference
/// (case-insensitive), indicating a template title such as `"Dash: {var:title}"`.
fn title_references_var_title(raw_title: &str) -> bool {
    let bytes = raw_title.as_bytes();
    let mut cursor = 0usize;
    while let Some(rel) = raw_title[cursor..].find("{var:") {
        let start = cursor + rel;
        if start > 0 && bytes[start - 1] == b'{' {
            cursor = start + 5;
            continue;
        }
        if let Some(end_rel) = raw_title[start + 5..].find('}') {
            let name = &raw_title[start + 5..start + 5 + end_rel];
            if crate::interactive_md::normalize_var_key(name) == "title" {
                return true;
            }
            cursor = start + 5 + end_rel + 1;
        } else {
            break;
        }
    }
    false
}

/// Resolves `[IMH]` / `{info:...}` frontmatter settings and `{var:<name>}` document
/// parameters in a single consistent pass:
///
/// 1. Merges `fm.vars < <body data-*> < caller_vars`.
/// 2. Applies valid overrides for `width`, `height`, `refresh`, `refresh_action`,
///    and `title` onto `fm` so the active window/timer stays in sync with `{var:...}`.
///    (`interactive` is always read-only from frontmatter and cannot be flipped by callers.)
/// 3. Resolves document-defined `fm.title` templates once without ever expanding
///    macros inside caller-supplied `--var title=...` values.
/// 4. Exposes all active frontmatter keys (`title`, `width`, `height`, `interactive`,
///    `refresh`, `refresh_action`) in the returned `doc_vars` map and stores it in
///    `fm.vars` for both Markdown `{var:...}` placeholders and script `BASHMENU_VAR_*`.
pub fn resolve_frontmatter_and_vars(
    fm: &mut MarkdownFrontmatter,
    body: &str,
    caller_vars: &std::collections::BTreeMap<String, String>,
    ctx: &MacroContext<'_>,
) -> std::collections::BTreeMap<String, String> {
    let body_vars = crate::interactive_md::extract_imh_body_vars(body);
    let mut doc_vars = crate::interactive_md::resolve_imh_vars(&fm.vars, &body_vars, caller_vars);

    // 1. width / height overrides
    if let Some(raw_w) = doc_vars.get("width").cloned() {
        if let Some(w) = parse_percent_str(&raw_w) {
            fm.width = Some(w);
        } else if fm.width.is_none() {
            doc_vars.remove("width");
        }
    }
    if let Some(w) = fm.width {
        doc_vars.insert("width".to_string(), w.to_string());
    }

    if let Some(raw_h) = doc_vars.get("height").cloned() {
        if let Some(h) = parse_percent_str(&raw_h) {
            fm.height = Some(h);
        } else if fm.height.is_none() {
            doc_vars.remove("height");
        }
    }
    if let Some(h) = fm.height {
        doc_vars.insert("height".to_string(), h.to_string());
    }

    // 2. refresh override (supports "10", "10s", or "0"/"false"/"off"/"none" to disable)
    if let Some(raw_r) = doc_vars.get("refresh").cloned() {
        if is_refresh_disabled_str(&raw_r) {
            fm.refresh = None;
            doc_vars.insert("refresh".to_string(), "0".to_string());
        } else if let Some(secs) = parse_refresh_seconds_str(&raw_r) {
            fm.refresh = Some(secs);
            doc_vars.insert("refresh".to_string(), secs.to_string());
        } else if let Some(secs) = fm.refresh {
            doc_vars.insert("refresh".to_string(), secs.to_string());
        } else {
            doc_vars.remove("refresh");
        }
    } else if let Some(secs) = fm.refresh {
        doc_vars.insert("refresh".to_string(), secs.to_string());
    }

    // 3. refresh_action override
    if let Some(raw_act) = doc_vars.get("refresh_action").cloned() {
        let cleaned = raw_act.trim().trim_start_matches('#').to_string();
        if cleaned.is_empty() {
            fm.refresh_action = None;
            doc_vars.remove("refresh_action");
        } else {
            fm.refresh_action = Some(cleaned.clone());
            doc_vars.insert("refresh_action".to_string(), cleaned);
        }
    } else if let Some(ref act) = fm.refresh_action {
        doc_vars.insert("refresh_action".to_string(), act.clone());
    }

    // 4. interactive is always read-only from frontmatter
    doc_vars.insert("interactive".to_string(), fm.interactive.to_string());

    // 5. title: resolve document-defined templates without expanding caller `--var title=...`
    if let Some(raw_title) = fm.title.clone() {
        if title_references_var_title(&raw_title) {
            let resolved = interpolate_placeholders_with_doc_vars(&raw_title, ctx, &doc_vars);
            fm.title = Some(resolved);
        } else if let Some(override_title) = doc_vars.get("title").cloned() {
            fm.title = Some(override_title);
        } else {
            let resolved = interpolate_placeholders_with_doc_vars(&raw_title, ctx, &doc_vars);
            fm.title = Some(resolved.clone());
            doc_vars.insert("title".to_string(), resolved);
        }
    } else if let Some(override_title) = doc_vars.get("title").cloned() {
        fm.title = Some(override_title);
    }

    fm.vars = doc_vars.clone();
    doc_vars
}

/// Parses optional YAML frontmatter (`--- ... ---`) at the top of a Markdown
/// document, returning `(MarkdownFrontmatter, remaining_markdown_body)`.
pub fn parse_markdown_frontmatter_full(raw: &str) -> (MarkdownFrontmatter, &str) {
    let mut trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if trimmed.starts_with("#!") {
        if let Some(nl) = trimmed.find('\n') {
            trimmed = &trimmed[nl + 1..];
        } else {
            return (MarkdownFrontmatter::default(), "");
        }
    }
    let Some(first_nl) = trimmed.find('\n') else {
        return (MarkdownFrontmatter::default(), trimmed);
    };
    if trimmed[..first_nl].trim_end() != "---" {
        return (MarkdownFrontmatter::default(), trimmed);
    }
    let after_open = &trimmed[first_nl + 1..];

    let mut offset = 0;
    for line in after_open.split_inclusive('\n') {
        let line_no_nl = line.trim_end_matches(['\r', '\n']);
        if line_no_nl.trim_end() == "---" {
            let yaml_block = &after_open[..offset];
            let body = &after_open[offset + line.len()..];
            let mut fm = MarkdownFrontmatter::default();
            if let Ok(val) = serde_saphyr::from_str::<serde_json::Value>(yaml_block) {
                fm.title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                fm.width = val.get("width").and_then(parse_percent_value);
                fm.height = val.get("height").and_then(parse_percent_value);
                fm.interactive = val
                    .get("interactive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                fm.refresh = val.get("refresh").and_then(parse_refresh_seconds);
                fm.refresh_action = val
                    .get("refresh_action")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().trim_start_matches('#').to_string())
                    .filter(|s| !s.is_empty());
                if let Some(vars_obj) = val.get("vars").and_then(|v| v.as_object()) {
                    for (k, v) in vars_obj {
                        let key = crate::interactive_md::normalize_var_key(k);
                        if !key.is_empty() {
                            if let Some(s) = yaml_scalar_to_string(v) {
                                fm.vars.insert(key, s);
                            }
                        }
                    }
                }
            }
            return (fm, body.trim_start_matches(['\r', '\n']));
        }
        offset += line.len();
    }

    (MarkdownFrontmatter::default(), trimmed)
}

/// Parses optional YAML frontmatter (`--- ... ---`) at the top of a Markdown
/// document, returning `(title, remaining_markdown_body)`.
pub fn parse_markdown_frontmatter(raw: &str) -> (Option<String>, &str) {
    let (fm, body) = parse_markdown_frontmatter_full(raw);
    (fm.title, body)
}

/// Finds the byte span `(start, end, inner_path)` of the first `{info:<path>}`
/// or `{imarkdown:<path>}` macro in `text`, supporting nested `{...}`
/// placeholders inside `<path>` and skipping double-brace escapes.
pub fn find_info_macro_span(text: &str) -> Option<(usize, usize, String)> {
    let mut best: Option<(usize, usize)> = None;
    for prefix in ["{info:", "{imarkdown:", "{imh:", "{ihtml:"] {
        let mut search = 0usize;
        while let Some(rel) = text[search..].find(prefix) {
            let start = search + rel;
            if start > 0 && text.as_bytes()[start - 1] == b'{' {
                search = start + prefix.len();
                continue;
            }
            if best.map(|(b, _)| start < b).unwrap_or(true) {
                best = Some((start, start + prefix.len()));
            }
            break;
        }
    }
    let (start, content_start) = best?;
    let mut depth = 1usize;
    for (rel_idx, ch) in text[content_start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let end = content_start + rel_idx + 1;
                    let inner = text[content_start..content_start + rel_idx]
                        .trim()
                        .to_string();
                    return Some((start, end, inner));
                }
            }
            _ => {}
        }
    }
    None
}

/// Extracts the inner path expression from the first `{info:<path>}` or
/// `{imarkdown:<path>}` macro in `text`.
pub fn extract_info_macro_path(text: &str) -> Option<String> {
    find_info_macro_span(text).map(|(_, _, p)| p)
}

/// Finds the byte span and inner path expression of the first unescaped
/// `{menu:<path>}` macro in `text` (case-insensitive `menu:`, supports nested
/// `{...}` placeholders and optional surrounding quotes).
pub fn find_menu_macro_span(text: &str) -> Option<(usize, usize, String)> {
    let lower = text.to_ascii_lowercase();
    let mut search = 0usize;
    let (start, content_start) = loop {
        let rel = lower[search..].find("{menu:")?;
        let s = search + rel;
        if s > 0 && text.as_bytes()[s - 1] == b'{' {
            search = s + "{menu:".len();
            continue;
        }
        break (s, s + "{menu:".len());
    };
    let mut depth = 1usize;
    for (rel_idx, ch) in text[content_start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let end = content_start + rel_idx + 1;
                    let raw = text[content_start..content_start + rel_idx].trim();
                    let inner = if (raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2)
                        || (raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2)
                    {
                        raw[1..raw.len() - 1].trim().to_string()
                    } else {
                        raw.to_string()
                    };
                    if inner.is_empty() {
                        return None;
                    }
                    return Some((start, end, inner));
                }
            }
            _ => {}
        }
    }
    None
}

/// Extracts the inner path expression from the first `{menu:<path>}` macro in `text`.
pub fn extract_menu_macro_path(text: &str) -> Option<String> {
    find_menu_macro_span(text).map(|(_, _, p)| p)
}

/// Evaluates the human-readable terminal color mode label from environment variables.
pub fn evaluate_color_mode(
    color_tier_override: Option<&str>,
    term: Option<&str>,
    colorterm: Option<&str>,
) -> &'static str {
    if let Some(tier) = color_tier_override {
        match tier.trim().to_ascii_lowercase().as_str() {
            "8" | "color8" | "basic" => return "3-bit (8 color)",
            "16" | "color16" => return "16 color",
            "256" | "color256" => return "256 color",
            "truecolor" | "24bit" | "rgb" => return "truecolor",
            _ => {}
        }
    }

    if let Some(t_raw) = term {
        let t = t_raw.trim().to_ascii_lowercase();
        if t == "linux" || t == "console" {
            return "3-bit (8 color)";
        }
        if t == "linux-16color" {
            return "16 color";
        }
    }

    if let Some(ct_raw) = colorterm {
        let ct = ct_raw.trim().to_ascii_lowercase();
        if ct == "truecolor" || ct == "24bit" {
            return "truecolor";
        }
    }

    if let Some(t_raw) = term {
        let t = t_raw.trim().to_ascii_lowercase();
        if t == "vt100" || t == "vt102" || t == "dumb" {
            return "3-bit (8 color)";
        }
        if t.contains("16color") {
            return "16 color";
        }
        if t.contains("kitty")
            || t.contains("alacritty")
            || t.contains("ghostty")
            || t.contains("foot")
            || t.contains("wezterm")
        {
            return "truecolor";
        }
        if t.contains("256color") {
            return "256 color";
        }
    }

    "truecolor"
}

/// Detects the active terminal color mode label for `{color_mode}`.
pub fn detect_color_mode() -> String {
    let override_var = std::env::var("BASHMENU_COLOR_TIER").ok();
    let term = std::env::var("TERM").ok();
    let colorterm = std::env::var("COLORTERM").ok();
    evaluate_color_mode(
        override_var.as_deref(),
        term.as_deref(),
        colorterm.as_deref(),
    )
    .to_string()
}

/// Evaluates the human-readable TTY mode label from TTY device path and environment variables.
pub fn evaluate_tty_mode(
    tty_path: Option<&str>,
    term: Option<&str>,
    xdg_session_type: Option<&str>,
    display: Option<&str>,
    wayland_display: Option<&str>,
    force_fb: bool,
) -> &'static str {
    if force_fb {
        return "virtual console (tty)";
    }

    if let Some(path) = tty_path {
        if path.starts_with("/dev/pts/") {
            return "pty";
        }
        if let Some(suffix) = path.strip_prefix("/dev/tty") {
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
                return "virtual console (tty)";
            }
            if suffix.starts_with('S') || suffix.starts_with("AMA") || suffix.starts_with("USB") {
                return "serial console (tty)";
            }
        }
        if path == "/dev/console" {
            return "system console";
        }
    }

    if let Some(st_raw) = xdg_session_type {
        let st = st_raw.trim().to_ascii_lowercase();
        if st == "x11" || st == "wayland" {
            return "pty";
        }
        if st == "tty" {
            return "virtual console (tty)";
        }
    }

    if display.map(|v| !v.trim().is_empty()).unwrap_or(false)
        || wayland_display
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    {
        return "pty";
    }

    if let Some(t_raw) = term {
        let t = t_raw.trim().to_ascii_lowercase();
        if t == "linux" || t == "console" || t.starts_with("linux-") {
            return "virtual console (tty)";
        }
        if !t.is_empty() {
            return "pty";
        }
    }

    "non-tty"
}

/// Detects the active TTY mode label for `{tty_mode}`.
pub fn detect_tty_mode() -> String {
    #[cfg(unix)]
    let tty_path: Option<String> = {
        let fd = if unsafe { libc::isatty(libc::STDIN_FILENO) } == 1 {
            Some(libc::STDIN_FILENO)
        } else if unsafe { libc::isatty(libc::STDOUT_FILENO) } == 1 {
            Some(libc::STDOUT_FILENO)
        } else {
            None
        };
        fd.and_then(|f| {
            let ptr = unsafe { libc::ttyname(f) };
            if ptr.is_null() {
                None
            } else {
                unsafe { std::ffi::CStr::from_ptr(ptr) }
                    .to_str()
                    .ok()
                    .map(|s| s.to_string())
            }
        })
    };
    #[cfg(not(unix))]
    let tty_path: Option<String> = None;

    let term = std::env::var("TERM").ok();
    let xdg = std::env::var("XDG_SESSION_TYPE").ok();
    let disp = std::env::var("DISPLAY").ok();
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let force_fb = std::env::var("BASHMENU_FORCE_FB").as_deref() == Ok("1");

    evaluate_tty_mode(
        tty_path.as_deref(),
        term.as_deref(),
        xdg.as_deref(),
        disp.as_deref(),
        wayland.as_deref(),
        force_fb,
    )
    .to_string()
}

/// Resolves `{fonts_dir}` to the most appropriate existing user or system font
/// directory for the current platform, preferring user-writable font directories
/// (such as `$XDG_DATA_HOME/fonts` or `~/.local/share/fonts` where Nerd Font
/// installers place fonts) before falling back to system font directories.
pub fn resolve_fonts_dir(home_dir: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let user_fonts = home_dir.join("Library/Fonts");
        if user_fonts.is_dir() {
            return user_fonts;
        }
        let sys_fonts = PathBuf::from("/Library/Fonts");
        if sys_fonts.is_dir() {
            return sys_fonts;
        }
        let os_fonts = PathBuf::from("/System/Library/Fonts");
        if os_fonts.is_dir() {
            return os_fonts;
        }
        user_fonts
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            if !local_app.trim().is_empty() {
                let user_fonts = PathBuf::from(local_app).join("Microsoft\\Windows\\Fonts");
                if user_fonts.is_dir() {
                    return user_fonts;
                }
            }
        }
        if let Ok(windir) = std::env::var("WINDIR") {
            if !windir.trim().is_empty() {
                let win_fonts = PathBuf::from(windir).join("Fonts");
                if win_fonts.is_dir() {
                    return win_fonts;
                }
            }
        }
        let _ = home_dir;
        PathBuf::from("C:\\Windows\\Fonts")
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
            let trimmed = xdg_data.trim();
            if !trimmed.is_empty() {
                let xdg_fonts = PathBuf::from(trimmed).join("fonts");
                if xdg_fonts.is_dir() {
                    return xdg_fonts;
                }
            }
        }
        let local_fonts = home_dir.join(".local/share/fonts");
        if local_fonts.is_dir() {
            return local_fonts;
        }
        let legacy_fonts = home_dir.join(".fonts");
        if legacy_fonts.is_dir() {
            return legacy_fonts;
        }
        let usr_local = PathBuf::from("/usr/local/share/fonts");
        if usr_local.is_dir()
            && std::fs::read_dir(&usr_local)
                .ok()
                .and_then(|mut it| it.next())
                .is_some()
        {
            return usr_local;
        }
        let usr_share = PathBuf::from("/usr/share/fonts");
        if usr_share.is_dir() {
            return usr_share;
        }
        local_fonts
    }
}

/// Extracts workspace.package.version from Cargo.toml if available,
/// falling back to the compile-time CARGO_PKG_VERSION.
pub fn resolve_workspace_version(dev_dir: &Path) -> String {
    // 1. Check dev_dir/Cargo.toml
    let cand = dev_dir.join("Cargo.toml");
    if let Some(ver) = parse_cargo_workspace_version(&cand) {
        return ver;
    }

    // 2. Check current working directory ancestors for root Cargo.toml
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let p = ancestor.join("Cargo.toml");
            if p.exists() {
                if let Some(ver) = parse_cargo_workspace_version(&p) {
                    return ver;
                }
            }
        }
    }

    // 3. Fallback to compile-time package version
    env!("CARGO_PKG_VERSION").to_string()
}

fn parse_cargo_workspace_version(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    let mut in_workspace_package = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_workspace_package = trimmed == "[workspace.package]";
        } else if in_workspace_package && trimmed.starts_with("version") {
            if let Some((_, val)) = trimmed.split_once('=') {
                let clean = val.trim().trim_matches(['"', '\'']);
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
        }
    }
    None
}

/// Resolves the repository / project github directory where bashmenu-rs resides on the PC.
///
/// Detection strategy (non-hardcoded):
/// 1. Environment variable override: `BASHMENU_DEV_DIR` or `DEV_DIR`.
/// 2. Current working directory or ancestors containing `.git` and (`crates/bashmenu-core` or `Cargo.toml`).
/// 3. Canonical symlinks in `~/.config/bashmenu` (e.g. `assets`, `scripts`, `bashmenu.md`) pointing into the repository root.
/// 4. `CARGO_MANIFEST_DIR` if running under tests / cargo build.
/// 5. Walk up from current executable path `std::env::current_exe()`.
/// 6. Common user development directories under `home_dir`: `github/bashmenu-rs`, `projects/bashmenu-rs`, etc.
/// 7. Top-level git directory via `git rev-parse --show-toplevel`.
/// 8. Fallback to `bashmenu_dir`.
pub fn resolve_dev_dir(home_dir: &Path, bashmenu_dir: &Path) -> PathBuf {
    // 1. Environment variable override
    if let Ok(val) = std::env::var("BASHMENU_DEV_DIR").or_else(|_| std::env::var("DEV_DIR")) {
        let p = PathBuf::from(val.trim());
        if p.exists() {
            return p;
        }
    }

    // 2. Current working directory and ancestors
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            if (ancestor.join(".git").exists() || ancestor.join(".git").is_file())
                && (ancestor.join("crates/bashmenu-core").exists()
                    || (ancestor.join("Cargo.toml").exists()
                        && (ancestor.join("defaults/bashmenu.mnu").exists()
                            || ancestor.join("bashmenu.mnu").exists())))
            {
                return ancestor.to_path_buf();
            }
        }
    }

    // 3. Check symlinks in bashmenu_dir (assets, scripts, bashmenu.md) pointing to the repo root
    for link_name in &["assets", "scripts", "bashmenu.md"] {
        let link_path = bashmenu_dir.join(link_name);
        if let Ok(target) = std::fs::read_link(&link_path) {
            let abs_target = if target.is_relative() {
                bashmenu_dir.join(&target)
            } else {
                target
            };
            if let Ok(canon) = abs_target.canonicalize() {
                if let Some(parent) = canon.parent() {
                    if parent.join(".git").exists() || parent.join("Cargo.toml").exists() {
                        return parent.to_path_buf();
                    }
                    if let Some(grandparent) = parent.parent() {
                        if grandparent.join(".git").exists()
                            || grandparent.join("Cargo.toml").exists()
                        {
                            return grandparent.to_path_buf();
                        }
                    }
                }
            }
        }
    }

    // 4. Check CARGO_MANIFEST_DIR (test harnesses and dev runs)
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let p = PathBuf::from(manifest_dir);
        for ancestor in p.ancestors() {
            if (ancestor.join(".git").exists() || ancestor.join(".git").is_file())
                && (ancestor.join("crates/bashmenu-core").exists()
                    || (ancestor.join("Cargo.toml").exists()
                        && (ancestor.join("defaults/bashmenu.mnu").exists()
                            || ancestor.join("bashmenu.mnu").exists())))
            {
                return ancestor.to_path_buf();
            }
        }
    }

    // 5. Check executable path ancestors
    if let Ok(exe) = std::env::current_exe() {
        if let Ok(canon) = exe.canonicalize() {
            for ancestor in canon.ancestors() {
                if (ancestor.join(".git").exists() || ancestor.join(".git").is_file())
                    && (ancestor.join("crates/bashmenu-core").exists()
                        || (ancestor.join("Cargo.toml").exists()
                            && (ancestor.join("defaults/bashmenu.mnu").exists()
                                || ancestor.join("bashmenu.mnu").exists())))
                {
                    return ancestor.to_path_buf();
                }
            }
        }
    }

    // 6. Common user development directories under home
    let common_subpaths = [
        "github/bashmenu-rs",
        "github/bashmenu",
        "src/bashmenu-rs",
        "projects/bashmenu-rs",
        "code/bashmenu-rs",
        "dev/bashmenu-rs",
        "git/bashmenu-rs",
        "Repositories/bashmenu-rs",
    ];
    for sub in &common_subpaths {
        let cand = home_dir.join(sub);
        if cand.is_dir() && (cand.join(".git").exists() || cand.join("Cargo.toml").exists()) {
            return cand;
        }
    }

    // 7. Fallback to git rev-parse if git CLI is present
    if let Ok(output) = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .stdin(std::process::Stdio::null())
        .output()
    {
        if output.status.success() {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !s.is_empty() {
                let p = PathBuf::from(s);
                if p.is_dir() {
                    return p;
                }
            }
        }
    }

    // 8. Fallback to bashmenu_dir
    bashmenu_dir.to_path_buf()
}

/// Formatted date and time representations for macro placeholder expansions.
struct LocalTimeStrings {
    /// Full date and 24-hour time (`YYYY-MM-DD HH:MM:SS`)
    date_time_24: String,
    /// Short date and 24-hour time (`YY-MM-DD HH:MM`)
    date_time_24_short: String,
    /// Full date and 12-hour time with AM/PM (`YYYY-MM-DD hh:mm:ss AM`)
    date_time_12: String,
    /// Short date and 12-hour time with AM/PM (`YY-MM-DD hh:mm AM`)
    date_time_12_short: String,
    /// Calendar date string (`YYYY-MM-DD`)
    date: String,
    /// 24-hour clock time (`HH:MM:SS`)
    time_24: String,
    /// Short 24-hour clock time (`HH:MM`)
    time_24_short: String,
    /// 12-hour clock time with AM/PM (`hh:mm:ss AM`)
    time_12: String,
    /// Short 12-hour clock time with AM/PM (`hh:mm AM`)
    time_12_short: String,
}

/// Cross-platform snapshot of the current local date and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalClockNow {
    /// Four-digit calendar year (e.g. `2026`).
    pub year: i32,
    /// Calendar month (`1..=12`).
    pub month: u32,
    /// Day of month (`1..=31`).
    pub day: u32,
    /// Day of week (`0` = Sunday .. `6` = Saturday).
    pub weekday: u32,
    /// Hour (`0..=23`).
    pub hour: u32,
    /// Minute (`0..=59`).
    pub minute: u32,
    /// Second (`0..=59`).
    pub second: u32,
}

impl LocalClockNow {
    /// Formats the time as `HH:MM:SS` or `HH:MM` (24h or 12h with AM/PM).
    pub fn format_time(&self, use_12h: bool, show_seconds: bool, blink_colon: bool) -> String {
        let sep = if blink_colon && self.second % 2 == 1 {
            ' '
        } else {
            ':'
        };
        if use_12h {
            let (h12, ampm) = match self.hour {
                0 => (12, "AM"),
                1..=11 => (self.hour, "AM"),
                12 => (12, "PM"),
                h => (h - 12, "PM"),
            };
            if show_seconds {
                format!(
                    "{:02}{}{:02}{}{:02} {}",
                    h12, sep, self.minute, sep, self.second, ampm
                )
            } else {
                format!("{:02}{}{:02} {}", h12, sep, self.minute, ampm)
            }
        } else if show_seconds {
            format!(
                "{:02}{}{:02}{}{:02}",
                self.hour, sep, self.minute, sep, self.second
            )
        } else {
            format!("{:02}{}{:02}", self.hour, sep, self.minute)
        }
    }

    /// Formats a clean human-readable date line (e.g. `"Tue, Dec 15, 2026"`).
    pub fn format_date_line(&self) -> String {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let dow = DAYS.get(self.weekday as usize).copied().unwrap_or("");
        let mon = MONTHS
            .get(self.month.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("");
        format!("{}, {} {:02}, {:04}", dow, mon, self.day, self.year)
    }

    /// Formats a compact date string (`"Dec 27"`) for narrow-pane fallbacks.
    pub fn format_short_date_line(&self) -> String {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mon = MONTHS
            .get(self.month.saturating_sub(1) as usize)
            .copied()
            .unwrap_or("");
        format!("{} {:02}", mon, self.day)
    }
}

/// Converts a Unix timestamp (seconds) plus a fixed UTC offset (seconds) into [`LocalClockNow`].
fn utc_secs_to_clock(unix_secs: i64, offset_secs: i32) -> LocalClockNow {
    let secs = unix_secs.saturating_add(offset_secs as i64);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let weekday = (days + 4).rem_euclid(7) as u32; // 1970-01-01 was Thursday (4)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    LocalClockNow {
        year: y as i32,
        month: m as u32,
        day: d as u32,
        weekday,
        hour: (rem / 3600) as u32,
        minute: ((rem % 3600) / 60) as u32,
        second: (rem % 60) as u32,
    }
}

/// Parses fixed UTC/GMT offsets (`UTC`, `GMT`, `Z`, `UTC+5`, `UTC-04:30`, `+05:30`, `-0500`, etc.)
/// into seconds east of UTC.
fn parse_fixed_tz_offset_secs(spec: &str) -> Option<i32> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if matches!(upper.as_str(), "UTC" | "GMT" | "Z") {
        return Some(0);
    }
    let rest = if let Some(r) = upper
        .strip_prefix("UTC")
        .or_else(|| upper.strip_prefix("GMT"))
    {
        r.trim()
    } else if trimmed.starts_with('+') || trimmed.starts_with('-') {
        trimmed
    } else {
        return None;
    };
    let (sign, digits) = if let Some(r) = rest.strip_prefix('+') {
        (1i32, r.trim())
    } else {
        let r = rest.strip_prefix('-')?;
        (-1i32, r.trim())
    };
    if digits.is_empty() {
        return None;
    }
    let (hh, mm): (i32, i32) = if let Some((h_str, m_str)) = digits.split_once(':') {
        if h_str.is_empty() || m_str.len() != 2 {
            return None;
        }
        (h_str.parse().ok()?, m_str.parse().ok()?)
    } else if digits.len() <= 2 {
        (digits.parse().ok()?, 0)
    } else if digits.len() == 4 {
        (digits[..2].parse().ok()?, digits[2..].parse().ok()?)
    } else {
        return None;
    };
    if !(0..=14).contains(&hh) || !(0..=59).contains(&mm) || (hh == 14 && mm > 0) {
        return None;
    }
    Some(sign * (hh * 3600 + mm * 60))
}

/// Validates and reads an IANA zoneinfo TZif file from `$TZDIR` or `/usr/share/zoneinfo`.
fn read_tzif_bytes(name: &str) -> Option<Vec<u8>> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '/'))
    {
        return None;
    }
    let base = std::env::var_os("TZDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/usr/share/zoneinfo"));
    let path = base.join(trimmed);
    let canon_base = std::fs::canonicalize(&base).ok()?;
    let canon_path = std::fs::canonicalize(&path).ok()?;
    if !canon_path.starts_with(&canon_base) {
        return None;
    }
    std::fs::read(&canon_path).ok()
}

/// Parses a TZif (RFC 8536) binary blob and returns the UTC offset (in seconds) at `unix_secs`.
fn parse_tzif_offset_at(data: &[u8], unix_secs: i64) -> Option<i32> {
    if data.len() < 44 || &data[0..4] != b"TZif" {
        return None;
    }
    let read_u32 = |off: usize| -> Option<usize> {
        let bytes: [u8; 4] = data.get(off..off + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes) as usize)
    };
    let version = data[4];
    let (hdr_off, is_64) = if matches!(version, b'2'..=b'4') {
        let ttisutcnt = read_u32(20)?;
        let ttisstdcnt = read_u32(24)?;
        let leapcnt = read_u32(28)?;
        let timecnt = read_u32(32)?;
        let typecnt = read_u32(36)?;
        let charcnt = read_u32(40)?;
        let v1_body =
            timecnt * 4 + timecnt + typecnt * 6 + charcnt + leapcnt * 8 + ttisstdcnt + ttisutcnt;
        let v2_off = 44usize.checked_add(v1_body)?;
        if data.get(v2_off..v2_off + 4)? != b"TZif" {
            return None;
        }
        (v2_off, true)
    } else {
        (0usize, false)
    };

    let timecnt = read_u32(hdr_off + 32)?;
    let typecnt = read_u32(hdr_off + 36)?;
    if typecnt == 0 {
        return None;
    }
    let body_off = hdr_off + 44;
    let time_size = if is_64 { 8 } else { 4 };
    let times_len = timecnt.checked_mul(time_size)?;
    let types_off = body_off.checked_add(times_len)?;
    let ttinfos_off = types_off.checked_add(timecnt)?;
    let ttinfos_len = typecnt.checked_mul(6)?;
    if data.len() < ttinfos_off.checked_add(ttinfos_len)? {
        return None;
    }

    let mut transitions = Vec::with_capacity(timecnt);
    for i in 0..timecnt {
        let off = body_off + i * time_size;
        let t = if is_64 {
            i64::from_be_bytes(data[off..off + 8].try_into().ok()?)
        } else {
            i32::from_be_bytes(data[off..off + 4].try_into().ok()?) as i64
        };
        transitions.push(t);
    }

    let mut utoffs = Vec::with_capacity(typecnt);
    for i in 0..typecnt {
        let off = ttinfos_off + i * 6;
        utoffs.push(i32::from_be_bytes(data[off..off + 4].try_into().ok()?));
    }

    if timecnt == 0 || unix_secs < transitions[0] {
        return utoffs.first().copied();
    }
    let idx = transitions
        .partition_point(|&t| t <= unix_secs)
        .saturating_sub(1);
    let type_idx = *data.get(types_off + idx)? as usize;
    utoffs.get(type_idx).copied()
}

/// Returns `true` if `tz` is `"auto"`, `"local"`, a valid fixed UTC offset,
/// or a valid IANA timezone file in `/usr/share/zoneinfo`.
pub fn is_valid_timezone(tz: &str) -> bool {
    let trimmed = tz.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("auto")
        || trimmed.eq_ignore_ascii_case("local")
    {
        return true;
    }
    if parse_fixed_tz_offset_secs(trimmed).is_some() {
        return true;
    }
    read_tzif_bytes(trimmed)
        .and_then(|bytes| parse_tzif_offset_at(&bytes, 0))
        .is_some()
}

/// Live display metadata for a resolved clock timezone (DST-aware).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimezoneDisplayInfo {
    /// Current UTC offset in seconds (e.g. `-18000` for `UTC-5`, `19800` for `UTC+5:30`).
    pub offset_secs: i32,
    /// Human-readable UTC offset tag (e.g. `"UTC"`, `"UTC-5"`, `"UTC+5:30"`).
    pub offset_label: String,
    /// Auto-derived place name (e.g. `"New York"` for `"America/New_York"`,
    /// `"Local"` for local time, or `""` for fixed offsets like `"UTC"` / `"UTC-5"`).
    pub place_name: String,
    /// `true` when an explicit non-local timezone was requested.
    pub is_explicit_tz: bool,
}

/// Formats a UTC offset in seconds as `"UTC"`, `"UTC±H"`, or `"UTC±H:MM"`.
pub fn format_utc_offset(offset_secs: i32) -> String {
    if offset_secs == 0 {
        return "UTC".to_string();
    }
    let sign = if offset_secs < 0 { '-' } else { '+' };
    let abs = offset_secs.unsigned_abs();
    let hours = abs / 3600;
    let mins = (abs % 3600) / 60;
    if mins == 0 {
        format!("UTC{sign}{hours}")
    } else {
        format!("UTC{sign}{hours}:{mins:02}")
    }
}

/// Returns the system's current local UTC offset in seconds (via `localtime_r`
/// on Unix, or `0` on non-Unix targets).
fn current_local_utc_offset_secs() -> i32 {
    #[cfg(unix)]
    {
        let now = unsafe { libc::time(std::ptr::null_mut()) };
        let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
        let tm_ptr = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()) };
        if !tm_ptr.is_null() {
            let tm = unsafe { tm.assume_init() };
            return tm.tm_gmtoff as i32;
        }
    }
    0
}

/// Resolves live DST-aware display metadata for a clock timezone specification.
pub fn resolve_timezone_display_info(tz: Option<&str>) -> TimezoneDisplayInfo {
    let Some(spec) = tz.map(str::trim).filter(|s| !s.is_empty()) else {
        let offset_secs = current_local_utc_offset_secs();
        return TimezoneDisplayInfo {
            offset_secs,
            offset_label: format_utc_offset(offset_secs),
            place_name: "Local".to_string(),
            is_explicit_tz: false,
        };
    };
    if spec.eq_ignore_ascii_case("auto") || spec.eq_ignore_ascii_case("local") {
        let offset_secs = current_local_utc_offset_secs();
        return TimezoneDisplayInfo {
            offset_secs,
            offset_label: format_utc_offset(offset_secs),
            place_name: "Local".to_string(),
            is_explicit_tz: false,
        };
    }
    if let Some(offset_secs) = parse_fixed_tz_offset_secs(spec) {
        return TimezoneDisplayInfo {
            offset_secs,
            offset_label: format_utc_offset(offset_secs),
            place_name: String::new(),
            is_explicit_tz: true,
        };
    }
    let unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Some(bytes) = read_tzif_bytes(spec) {
        if let Some(offset_secs) = parse_tzif_offset_at(&bytes, unix_secs) {
            let place_name = spec.rsplit('/').next().unwrap_or(spec).replace('_', " ");
            return TimezoneDisplayInfo {
                offset_secs,
                offset_label: format_utc_offset(offset_secs),
                place_name,
                is_explicit_tz: true,
            };
        }
    }
    let offset_secs = current_local_utc_offset_secs();
    TimezoneDisplayInfo {
        offset_secs,
        offset_label: format_utc_offset(offset_secs),
        place_name: "Local".to_string(),
        is_explicit_tz: false,
    }
}

/// Queries the current date/time in the requested timezone (`None` / `"auto"` / `"local"`
/// for system local time, fixed offsets like `"UTC"` / `"UTC-5"` / `"+05:30"`, or IANA
/// names like `"America/New_York"`). Falls back to [`current_local_clock`] if invalid.
pub fn current_clock_in_timezone(tz: Option<&str>) -> LocalClockNow {
    let Some(spec) = tz.map(str::trim).filter(|s| !s.is_empty()) else {
        return current_local_clock();
    };
    if spec.eq_ignore_ascii_case("auto") || spec.eq_ignore_ascii_case("local") {
        return current_local_clock();
    }
    let unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Some(offset_secs) = parse_fixed_tz_offset_secs(spec) {
        return utc_secs_to_clock(unix_secs, offset_secs);
    }
    if let Some(bytes) = read_tzif_bytes(spec) {
        if let Some(offset_secs) = parse_tzif_offset_at(&bytes, unix_secs) {
            return utc_secs_to_clock(unix_secs, offset_secs);
        }
    }
    current_local_clock()
}

/// Queries the current system local date and time (via `localtime_r` on Unix,
/// or UTC fallback on non-Unix targets).
pub fn current_local_clock() -> LocalClockNow {
    #[cfg(unix)]
    {
        let now = unsafe { libc::time(std::ptr::null_mut()) };
        let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
        let tm_ptr = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()) };
        if !tm_ptr.is_null() {
            let tm = unsafe { tm.assume_init() };
            return LocalClockNow {
                year: tm.tm_year + 1900,
                month: (tm.tm_mon + 1).clamp(1, 12) as u32,
                day: tm.tm_mday.clamp(1, 31) as u32,
                weekday: tm.tm_wday.clamp(0, 6) as u32,
                hour: tm.tm_hour.clamp(0, 23) as u32,
                minute: tm.tm_min.clamp(0, 59) as u32,
                second: tm.tm_sec.clamp(0, 59) as u32,
            };
        }
    }

    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_secs_to_clock(secs, 0)
}

/// Queries the system local time (via `localtime_r` on Unix, or UTC fallback on
/// non-Unix targets) and produces formatted date/time strings.
fn get_local_time_strings() -> LocalTimeStrings {
    #[cfg(unix)]
    let (year, month, day, hour, min, sec) = {
        let now = unsafe { libc::time(std::ptr::null_mut()) };
        let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
        let tm_ptr = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()) };
        if tm_ptr.is_null() {
            return LocalTimeStrings {
                date_time_24: String::new(),
                date_time_24_short: String::new(),
                date_time_12: String::new(),
                date_time_12_short: String::new(),
                date: String::new(),
                time_24: String::new(),
                time_24_short: String::new(),
                time_12: String::new(),
                time_12_short: String::new(),
            };
        }
        let tm = unsafe { tm.assume_init() };
        (
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec,
        )
    };

    #[cfg(not(unix))]
    let (year, month, day, hour, min, sec) = {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        (
            y as i32,
            m as i32,
            d as i32,
            (rem / 3600) as i32,
            ((rem % 3600) / 60) as i32,
            (rem % 60) as i32,
        )
    };

    {
        let hour12 = if hour == 0 {
            12
        } else if hour > 12 {
            hour - 12
        } else {
            hour
        };
        let ampm = if hour >= 12 { "PM" } else { "AM" };

        let date_time_24 = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            year, month, day, hour, min, sec
        );
        let date_time_24_short =
            format!("{:04}-{:02}-{:02} {:02}:{:02}", year, month, day, hour, min);
        let date_time_12 = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
            year, month, day, hour12, min, sec, ampm
        );
        let date_time_12_short = format!(
            "{:04}-{:02}-{:02} {:02}:{:02} {}",
            year, month, day, hour12, min, ampm
        );
        let date = format!("{:04}-{:02}-{:02}", year, month, day);
        let time_24 = format!("{:02}:{:02}:{:02}", hour, min, sec);
        let time_24_short = format!("{:02}:{:02}", hour, min);
        let time_12 = format!("{:02}:{:02}:{:02} {}", hour12, min, sec, ampm);
        let time_12_short = format!("{:02}:{:02} {}", hour12, min, ampm);

        LocalTimeStrings {
            date_time_24,
            date_time_24_short,
            date_time_12,
            date_time_12_short,
            date,
            time_24,
            time_24_short,
            time_12,
            time_12_short,
        }
    }
}

/// Discovers the user's login profile path (`~/.profile` or fallback `~/.bash_profile`).
fn resolve_profile_path(home_dir: &std::path::Path) -> PathBuf {
    let p = home_dir.join(".profile");
    if p.exists() {
        p
    } else {
        let bp = home_dir.join(".bash_profile");
        if bp.exists() {
            bp
        } else {
            p
        }
    }
}

/// Discovers the user's bash profile path (`~/.bash_profile` or fallback `~/.profile`).
fn resolve_bash_profile_path(home_dir: &std::path::Path) -> PathBuf {
    let bp = home_dir.join(".bash_profile");
    if bp.exists() {
        bp
    } else {
        let p = home_dir.join(".profile");
        if p.exists() {
            p
        } else {
            bp
        }
    }
}

/// Discovers the active shell startup configuration file based on `$SHELL` (zsh or bash).
fn resolve_shell_profile(home_dir: &std::path::Path) -> PathBuf {
    let shell = std::env::var("SHELL").unwrap_or_default();
    if shell.ends_with("zsh") {
        let zprof = home_dir.join(".zprofile");
        if zprof.exists() {
            return zprof;
        }
        let zshrc = home_dir.join(".zshrc");
        if zshrc.exists() {
            return zshrc;
        }
        zprof
    } else {
        let bp = home_dir.join(".bash_profile");
        if bp.exists() {
            return bp;
        }
        let brc = home_dir.join(".bashrc");
        if brc.exists() {
            return brc;
        }
        let prof = home_dir.join(".profile");
        if prof.exists() {
            return prof;
        }
        brc
    }
}

/// Queries the primary local IPv4 network address by creating a non-blocking UDP socket route probe.
fn get_primary_ip() -> String {
    use std::net::UdpSocket;
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("1.1.1.1:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Reads the current battery charge percentage from `/sys/class/power_supply/`.
fn get_battery_info() -> String {
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_bat = name.starts_with("BAT") || {
                let type_path = entry.path().join("type");
                std::fs::read_to_string(type_path)
                    .map(|t| t.to_lowercase().contains("battery"))
                    .unwrap_or(false)
            };
            if is_bat {
                let cap_path = entry.path().join("capacity");
                if let Ok(cap) = std::fs::read_to_string(cap_path) {
                    return format!("{}%", cap.trim());
                }
            }
        }
    }
    "N/A".to_string()
}

/// Reads the battery charging status (`Charging`, `Discharging`, `Full`) from `/sys/class/power_supply/`.
fn get_battery_status() -> String {
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_bat = name.starts_with("BAT") || {
                let type_path = entry.path().join("type");
                std::fs::read_to_string(type_path)
                    .map(|t| t.to_lowercase().contains("battery"))
                    .unwrap_or(false)
            };
            if is_bat {
                let stat_path = entry.path().join("status");
                if let Ok(stat) = std::fs::read_to_string(stat_path) {
                    return stat.trim().to_string();
                }
            }
        }
    }
    "N/A".to_string()
}

/// Resolves a dot-delimited configuration path (e.g. `"user.postal_code"` or `"settings.ping_target"`)
/// against the provided JSON Value representation of `BashMenuConfig`.
pub fn resolve_config_dot_path(config_val: &serde_json::Value, path: &str) -> Option<String> {
    // "{version}" is reserved exclusively for the application release version
    // sourced from root Cargo.toml workspace.package.version.
    // Disallow {app.version}, {bashmenu.version}, or config "version" through dot path.
    if path == "version" || path == "app.version" || path == "bashmenu.version" {
        return None;
    }

    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 2 && (parts[0] == "app" || parts[0] == "bashmenu") && parts[1] == "version" {
        return None;
    }

    // Try resolving directly (e.g. settings.ping_target or user.postal_code)
    if let Some(val) = lookup_value_path(config_val, &parts) {
        return Some(val);
    }

    // If path starts with "app" or "bashmenu", try stripping prefix
    if parts.len() > 1 && (parts[0] == "app" || parts[0] == "bashmenu") {
        if let Some(val) = lookup_value_path(config_val, &parts[1..]) {
            return Some(val);
        }
    }

    // Default fallbacks for standard configuration keys
    if path == "settings.locale" || path == "app.settings.locale" || path == "locale" {
        return Some("auto".to_string());
    }

    None
}

/// Recursively navigates nested JSON maps according to dot-separated property keys.
fn lookup_value_path(mut curr: &serde_json::Value, parts: &[&str]) -> Option<String> {
    for &part in parts {
        match curr {
            serde_json::Value::Object(map) => {
                curr = map.get(part)?;
            }
            _ => return None,
        }
    }

    match curr {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Null => None,
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            serde_json::to_string(curr).ok()
        }
    }
}

/// Regular expression matching adaptive nerd font directives `{nf:...}`.
static NF_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\{nf:[^}]*\}").unwrap());

/// Regular expression matching environment variable expansion `{env:VAR}`.
static ENV_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\{env:([a-zA-Z0-9_]+)\}").unwrap());

/// Regular expression matching dotted JSON path lookups `{path.to.key}`.
static DOT_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\{([a-zA-Z0-9_]+(?:\.[a-zA-Z0-9_]+)+)\}").unwrap());

/// Regular expression matching embedded bash command substitution
/// `{command:...}` and its `{cmd:...}` alias.
static COMMAND_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"\{(?:command|cmd):((?:[^{}]|\{[^{}]*\})+)\}").unwrap()
});

/// Regular expression matching executable presence checks `{installed:<name>}`.
static INSTALLED_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\{installed:((?:[^{}]|\{[^{}]*\})+)\}").unwrap());

/// Regular expression matching user/group membership checks
/// `{usergroup:user="<user>":group="<group>"}` (with optional `user=`).
static USERGROUP_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\{usergroup:((?:[^{}]|\{[^{}]*\})+)\}").unwrap());

/// Regular expression matching file picker macro directives `{file_picker:...}`.
static FILE_PICKER_MACRO_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"\{(file_picker(?:_new)?)(?::((?:[^{}]|\{[^{}]*\})+))?\}").unwrap()
});

/// Regular expression matching directory picker macro directives `{dir_picker:...}`.
static DIR_PICKER_MACRO_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"\{(dir_picker(?:_new)?)(?::((?:[^{}]|\{[^{}]*\})+))?\}").unwrap()
});

/// Regular expression matching combined file or directory picker macro directives.
static PICKER_MACRO_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"\{(file_picker(?:_new)?|dir_picker(?:_new)?)(?::((?:[^{}]|\{[^{}]*\})+))?\}")
        .unwrap()
});

/// Regular expression matching quoted preceding paths terminating in a directory slash.
static PRECEDING_QUOTED_DIR_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r#"["'`]([^"'`]+)/$"#).unwrap());

/// Regular expression matching unquoted preceding paths terminating in a directory slash.
static PRECEDING_UNQUOTED_DIR_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"(?:^|[\s=])(\S+)/$").unwrap());

/// Cache TTL duration in seconds for evaluated command substitutions (30s).
const CMD_CACHE_TTL_SECS: u64 = 30;

/// Cached command substitution entry: `(evaluated_at, trimmed_stdout, exit_success)`.
type CmdCacheEntry = (std::time::Instant, String, bool);

/// Global thread-safe cache mapping shell command strings to their evaluation
/// timestamp, trimmed stdout output, and process exit success (`exit 0`).
static CMD_CACHE: std::sync::LazyLock<std::sync::Mutex<HashMap<String, CmdCacheEntry>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// Clears the `{command:<cmd>}` substitution TTL cache so subsequent evaluations run fresh.
pub fn clear_command_cache() {
    if let Ok(mut cache) = CMD_CACHE.lock() {
        cache.clear();
    }
}

/// Executes a `{command:...}` macro string in bash with caching up to `CMD_CACHE_TTL_SECS`,
/// returning `(trimmed_stdout, exit_success)`.
fn eval_command_substitution_with_status(cmd_str: &str) -> (String, bool) {
    let trimmed = cmd_str.trim();
    if trimmed.is_empty() {
        return (String::new(), false);
    }
    if let Ok(cache) = CMD_CACHE.lock() {
        if let Some((ts, cached_out, cached_ok)) = cache.get(trimmed) {
            if ts.elapsed() < std::time::Duration::from_secs(CMD_CACHE_TTL_SECS) {
                return (cached_out.clone(), *cached_ok);
            }
        }
    }
    let (output, success) = std::process::Command::new("/bin/bash")
        .arg("-c")
        .arg(trimmed)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .map(|out| {
            (
                String::from_utf8_lossy(&out.stdout).trim().to_string(),
                out.status.success(),
            )
        })
        .unwrap_or_else(|| (String::new(), false));
    if let Ok(mut cache) = CMD_CACHE.lock() {
        cache.insert(
            trimmed.to_string(),
            (std::time::Instant::now(), output.clone(), success),
        );
    }
    (output, success)
}

/// Executes a `{command:...}` macro string in bash with caching up to `CMD_CACHE_TTL_SECS`.
fn eval_command_substitution(cmd_str: &str) -> String {
    eval_command_substitution_with_status(cmd_str).0
}

/// Checks whether `path` refers to a regular file with execute permissions
/// (on Unix) or an existing regular file (on non-Unix).
fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Live, uncached native check for `{installed:<name>}`.
///
/// Mirrors POSIX `command -v` for external executables without spawning a shell:
/// - If `raw_target` contains a path separator, checks that exact path directly.
/// - Otherwise checks `<dir>/<name>` across `PATH` (stopping at the first hit).
fn is_program_installed(raw_target: &str, home_dir: &Path) -> bool {
    let trimmed = raw_target.trim();
    if trimmed.is_empty() {
        return false;
    }
    let target = if let Some((qval, rem)) = parse_quoted_value(trimmed) {
        if rem.trim().is_empty() {
            qval
        } else {
            trimmed.to_string()
        }
    } else {
        trimmed.to_string()
    };
    let target = target.trim();
    if target.is_empty() {
        return false;
    }

    #[cfg(windows)]
    let has_path_sep = target.contains('/') || target.contains('\\') || target.contains(':');
    #[cfg(not(windows))]
    let has_path_sep = target.contains('/');

    if has_path_sep {
        let path = expand_tilde_path(target, home_dir);
        return is_executable_file(&path);
    }

    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };

    #[cfg(windows)]
    let pathext: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(target);
        if is_executable_file(&candidate) {
            return true;
        }
        #[cfg(windows)]
        if candidate.extension().is_none() {
            for ext in &pathext {
                let with_ext = dir.join(format!("{target}{ext}"));
                if is_executable_file(&with_ext) {
                    return true;
                }
            }
        }
    }

    false
}

/// Parses colon-separated `user=...` and `group=...` parameters inside
/// `{usergroup:...}`.
fn parse_usergroup_args(inner: &str) -> (Option<String>, Option<String>) {
    let mut user: Option<String> = None;
    let mut group: Option<String> = None;
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            rest = stripped.trim_start();
            continue;
        }
        if rest.is_empty() {
            break;
        }

        let matched_key = if let Some(after) = rest.strip_prefix("user") {
            let after_ws = after.trim_start();
            after_ws.strip_prefix('=').map(|tail| ("user", tail))
        } else if let Some(after) = rest.strip_prefix("group") {
            let after_ws = after.trim_start();
            after_ws.strip_prefix('=').map(|tail| ("group", tail))
        } else {
            None
        };

        if let Some((key, after_eq)) = matched_key {
            let val_start = after_eq.trim_start();
            let (val, next_rest) = if let Some((qval, rem)) = parse_quoted_value(val_start) {
                (qval, rem)
            } else {
                let split_at = val_start.find(':').unwrap_or(val_start.len());
                (
                    val_start[..split_at].trim().to_string(),
                    &val_start[split_at..],
                )
            };
            match key {
                "user" => user = Some(val),
                "group" => group = Some(val),
                _ => {}
            }
            rest = next_rest.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        } else {
            // Skip unrecognized segment up to next ':'
            if let Some(colon) = rest.find(':') {
                rest = &rest[colon + 1..];
            } else {
                break;
            }
        }
    }

    (user, group)
}

#[cfg(unix)]
fn current_unix_username() -> Option<String> {
    if let Ok(u) = std::env::var("USER") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let uid = unsafe { libc::geteuid() };
    let mut buf_len = 1024usize;
    loop {
        let mut buf = vec![0u8; buf_len];
        let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = unsafe {
            libc::getpwuid_r(
                uid,
                pwd.as_mut_ptr(),
                buf.as_mut_ptr().cast::<libc::c_char>(),
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE && buf_len < 1024 * 1024 {
            buf_len *= 2;
            continue;
        }
        if rc != 0 || result.is_null() {
            return None;
        }
        let pwd = unsafe { pwd.assume_init() };
        if pwd.pw_name.is_null() {
            return None;
        }
        let name = unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) }
            .to_string_lossy()
            .into_owned();
        return if name.is_empty() { None } else { Some(name) };
    }
}

/// Live, uncached native check for `{usergroup:user="<user>":group="<group>"}`.
///
/// Checks both the user's primary group (`pw_gid == gr_gid`) and supplementary
/// group membership (`gr_mem`) via thread-safe POSIX `getpwnam_r` / `getgrnam_r`.
#[cfg(unix)]
fn is_user_in_group(username: Option<&str>, groupname: &str) -> bool {
    let group_trimmed = groupname.trim();
    if group_trimmed.is_empty() {
        return false;
    }

    let resolved_user = match username.map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => u.to_string(),
        None => match current_unix_username() {
            Some(u) => u,
            None => return false,
        },
    };

    let Ok(c_user) = std::ffi::CString::new(resolved_user.as_str()) else {
        return false;
    };
    let Ok(c_group) = std::ffi::CString::new(group_trimmed) else {
        return false;
    };

    // 1. Look up user's primary GID via getpwnam_r
    let pw_gid = {
        let mut buf_len = 1024usize;
        loop {
            let mut buf = vec![0u8; buf_len];
            let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
            let mut result: *mut libc::passwd = std::ptr::null_mut();
            let rc = unsafe {
                libc::getpwnam_r(
                    c_user.as_ptr(),
                    pwd.as_mut_ptr(),
                    buf.as_mut_ptr().cast::<libc::c_char>(),
                    buf.len(),
                    &mut result,
                )
            };
            if rc == libc::ERANGE && buf_len < 1024 * 1024 {
                buf_len *= 2;
                continue;
            }
            if rc != 0 || result.is_null() {
                return false;
            }
            let pwd = unsafe { pwd.assume_init() };
            break pwd.pw_gid;
        }
    };

    // 2. Look up group via getgrnam_r and check primary GID + supplementary members
    let mut buf_len = 1024usize;
    loop {
        let mut buf = vec![0u8; buf_len];
        let mut grp = std::mem::MaybeUninit::<libc::group>::uninit();
        let mut result: *mut libc::group = std::ptr::null_mut();
        let rc = unsafe {
            libc::getgrnam_r(
                c_group.as_ptr(),
                grp.as_mut_ptr(),
                buf.as_mut_ptr().cast::<libc::c_char>(),
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE && buf_len < 1024 * 1024 {
            buf_len *= 2;
            continue;
        }
        if rc != 0 || result.is_null() {
            return false;
        }
        let grp = unsafe { grp.assume_init() };
        if grp.gr_gid == pw_gid {
            return true;
        }
        if !grp.gr_mem.is_null() {
            let mut ptr = grp.gr_mem;
            while unsafe { !(*ptr).is_null() } {
                let member = unsafe { std::ffi::CStr::from_ptr(*ptr) };
                if member.to_bytes() == resolved_user.as_bytes() {
                    return true;
                }
                ptr = unsafe { ptr.add(1) };
            }
        }
        return false;
    }
}

#[cfg(not(unix))]
fn is_user_in_group(_username: Option<&str>, _groupname: &str) -> bool {
    false
}

/// Parsed specification for a `{file_picker...}` or `{dir_picker...}` interactive macro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerSpec {
    /// True if this is a directory picker (`dir_picker` / `dir_picker_new`)
    pub is_dir: bool,
    /// True if creation of new files/folders (`'n'`) is allowed
    pub is_new: bool,
    /// Optional path modifier (`stem`, `name`, `base`, `dir`, `ext`, `parent`)
    pub modifier: Option<String>,
    /// Resolved starting directory for the picker modal
    pub start_dir: PathBuf,
}

/// Expands leading `~` or `~/` to the specified home directory path.
fn expand_tilde_path(raw: &str, home_dir: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        home_dir.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir.join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}

/// Escapes `value` as a single POSIX shell argument using single quotes.
///
/// Embedded single quotes are replaced with `'\''`, preventing command
/// substitution (`$(...)`, backticks), variable expansion, word splitting,
/// and globbing when passed to `/bin/bash -c`.
pub fn posix_shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// POSIX shell quoting state at a byte offset within a command template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellQuoteState {
    Unquoted,
    SingleQuoted,
    DoubleQuoted,
}

/// Determines the active POSIX shell quote state at `token_start` in `template`.
fn shell_quote_state_at(template: &str, token_start: usize) -> ShellQuoteState {
    let prefix = &template[..token_start.min(template.len())];
    let mut state = ShellQuoteState::Unquoted;
    let mut chars = prefix.chars();
    while let Some(ch) = chars.next() {
        match state {
            ShellQuoteState::Unquoted => match ch {
                '\\' => {
                    let _ = chars.next();
                }
                '\'' => state = ShellQuoteState::SingleQuoted,
                '"' => state = ShellQuoteState::DoubleQuoted,
                _ => {}
            },
            ShellQuoteState::SingleQuoted => {
                if ch == '\'' {
                    state = ShellQuoteState::Unquoted;
                }
            }
            ShellQuoteState::DoubleQuoted => match ch {
                '\\' => {
                    let _ = chars.next();
                }
                '"' => state = ShellQuoteState::Unquoted,
                _ => {}
            },
        }
    }
    state
}

/// Escapes `value` safely for POSIX shell substitution at `token_start`.
///
/// Preserves the surrounding quote state after the token:
/// - Unquoted: `'value'`
/// - Inside `'...'`: escapes internal `'` as `'\''`
/// - Inside `"..."`: closes `"`, emits `'value'`, and reopens `"`
pub fn shell_quote_for_context(template: &str, token_start: usize, value: &str) -> String {
    match shell_quote_state_at(template, token_start) {
        ShellQuoteState::Unquoted => posix_shell_quote(value),
        ShellQuoteState::SingleQuoted => value.replace('\'', "'\\''"),
        ShellQuoteState::DoubleQuoted => format!("\"{}\"", posix_shell_quote(value)),
    }
}

/// Parses a picker macro type and optional colon-delimited specification into
/// `(is_new, is_raw, modifier, start_dir_string)`.
fn parse_picker_macro_flags(
    macro_type: &str,
    spec: Option<&str>,
    ctx: Option<&MacroContext>,
) -> (bool, bool, Option<String>, Option<String>) {
    let mut is_new = macro_type.ends_with("_new");
    let mut is_raw = false;
    let mut modifier = None;
    let mut start_dir = None;

    if let Some(raw_spec) = spec {
        let resolved_spec = if let Some(c) = ctx {
            if raw_spec.contains('{') {
                interpolate_placeholders(raw_spec, c)
            } else {
                raw_spec.to_string()
            }
        } else {
            raw_spec.to_string()
        };

        let mut tokens: Vec<&str> = resolved_spec.split(':').collect();
        if let Some(pos) = tokens.iter().position(|&t| t == "new") {
            is_new = true;
            tokens.remove(pos);
        }
        if let Some(pos) = tokens.iter().position(|&t| t == "raw") {
            is_raw = true;
            tokens.remove(pos);
        }

        if let Some(&last) = tokens.last() {
            if matches!(last, "stem" | "name" | "base" | "dir" | "ext" | "parent") {
                modifier = Some(last.to_string());
                tokens.pop();
            }
        }

        if !tokens.is_empty() {
            if tokens[0] == "path" {
                tokens.remove(0);
            }
            if !tokens.is_empty() {
                start_dir = Some(tokens.join(":"));
            }
        }
    }

    (is_new, is_raw, modifier, start_dir)
}

/// Parses a picker macro type and optional colon-delimited specification into
/// `(is_new, modifier, start_dir_string)`.
pub fn parse_picker_macro(
    macro_type: &str,
    spec: Option<&str>,
    ctx: Option<&MacroContext>,
) -> (bool, Option<String>, Option<String>) {
    let (is_new, _, modifier, start_dir) = parse_picker_macro_flags(macro_type, spec, ctx);
    (is_new, modifier, start_dir)
}

/// Extracts the first `{file_picker...}` or `{dir_picker...}` specification from an action string.
pub fn extract_picker_spec(
    action_str: &str,
    ctx: &MacroContext,
    default_start_dir: Option<&str>,
) -> Option<PickerSpec> {
    let m = PICKER_MACRO_RE.captures(action_str)?;
    let full_match = m.get(0)?;
    let macro_type = m.get(1)?.as_str();
    let spec_opt = m.get(2).map(|s| s.as_str());
    let is_dir = macro_type.starts_with("dir_picker");
    let (is_new, modifier, parsed_start) = parse_picker_macro(macro_type, spec_opt, Some(ctx));

    let start_dir_str = if let Some(sd) = parsed_start {
        if sd.contains('{') {
            interpolate_placeholders(&sd, ctx)
        } else {
            sd
        }
    } else {
        let preceding = &action_str[..full_match.start()];
        let resolved_prec = if preceding.contains('{') {
            interpolate_placeholders(preceding, ctx)
        } else {
            preceding.to_string()
        };
        let cand_opt = PRECEDING_QUOTED_DIR_RE
            .captures(&resolved_prec)
            .or_else(|| PRECEDING_UNQUOTED_DIR_RE.captures(&resolved_prec))
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string());

        if let Some(cand) = cand_opt {
            let expanded = expand_tilde_path(&cand, &ctx.home_dir);
            if expanded.is_dir() || default_start_dir.is_none() {
                cand
            } else {
                let def = default_start_dir.unwrap_or("~");
                interpolate_placeholders(def, ctx)
            }
        } else {
            let def = default_start_dir.unwrap_or("~");
            interpolate_placeholders(def, ctx)
        }
    };

    Some(PickerSpec {
        is_dir,
        is_new,
        modifier,
        start_dir: expand_tilde_path(&start_dir_str, &ctx.home_dir),
    })
}

/// Substitutes `{file_picker...}` macros and their modifiers (`:stem`, `:name`,
/// `:base`, `:dir`, `:ext`, `:path:`, `:raw`) with the chosen file path.
///
/// Substitutions are POSIX shell-quoted by default unless `:raw` is specified.
pub fn apply_file_picker_macros(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
) -> String {
    apply_file_picker_macros_inner(template_str, chosen_path, ctx, true)
}

/// Substitutes `{file_picker...}` macros without POSIX shell quoting.
///
/// Use for non-shell targets such as editor file paths passed directly via
/// `Command::arg`.
pub fn apply_file_picker_macros_raw(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
) -> String {
    apply_file_picker_macros_inner(template_str, chosen_path, ctx, false)
}

fn apply_file_picker_macros_inner(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
    shell_quote: bool,
) -> String {
    if !template_str.contains("{file_picker") {
        return template_str.to_string();
    }
    let fpath = chosen_path.to_string_lossy().to_string();
    let p_name = chosen_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let p_base = chosen_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let p_dir = chosen_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let p_stem = if p_dir.is_empty() || p_dir == "." {
        p_base.clone()
    } else {
        chosen_path
            .parent()
            .unwrap()
            .join(&p_base)
            .to_string_lossy()
            .to_string()
    };
    let p_ext = chosen_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    let mut res = template_str.to_string();
    let mut search_from = 0usize;

    // Avoid duplicating a preceding directory prefix when the macro has no modifier
    if let Some(caps) = FILE_PICKER_MACRO_RE.captures(&res) {
        if let (Some(full), Some(m_type)) = (caps.get(0), caps.get(1)) {
            let (_, is_raw, modifier, _) =
                parse_picker_macro_flags(m_type.as_str(), caps.get(2).map(|m| m.as_str()), ctx);
            if modifier.is_none() {
                let preceding = &res[..full.start()];
                let dir_cap = PRECEDING_QUOTED_DIR_RE
                    .captures(preceding)
                    .or_else(|| PRECEDING_UNQUOTED_DIR_RE.captures(preceding));
                if let Some(dc) = dir_cap {
                    if let Some(dir_match) = dc.get(1) {
                        let cand = dir_match.as_str();
                        let cand_resolved = match ctx {
                            Some(c) if cand.contains('{') => interpolate_placeholders(cand, c),
                            _ => cand.to_string(),
                        };
                        let home_fallback = PathBuf::from("/");
                        let home_ref = ctx.map(|c| c.home_dir.as_path()).unwrap_or(&home_fallback);
                        let cand_path = expand_tilde_path(&cand_resolved, home_ref);
                        let cand_clean = cand_path
                            .to_string_lossy()
                            .trim_end_matches('/')
                            .to_string();
                        let parent_clean = p_dir.trim_end_matches('/').to_string();
                        if (!cand_clean.is_empty() && cand_clean == parent_clean)
                            || cand_path.is_dir()
                        {
                            let replacement = if shell_quote && !is_raw {
                                shell_quote_for_context(&res, dir_match.start(), &fpath)
                            } else {
                                fpath.clone()
                            };
                            let start = dir_match.start();
                            let end = full.end();
                            res.replace_range(start..end, &replacement);
                            search_from = start + replacement.len();
                        }
                    }
                }
            }
        }
    }

    while let Some(caps) = FILE_PICKER_MACRO_RE.captures(&res[search_from..]) {
        let full = caps.get(0).unwrap();
        let start = search_from + full.start();
        let end = search_from + full.end();
        let m_type = caps[1].to_string();
        let spec_opt = caps.get(2).map(|m| m.as_str().to_string());
        let (_, is_raw, modifier, _) = parse_picker_macro_flags(&m_type, spec_opt.as_deref(), ctx);
        let raw_val = match modifier.as_deref() {
            Some("stem") => &p_stem,
            Some("name") => &p_name,
            Some("base") => &p_base,
            Some("dir") => &p_dir,
            Some("ext") => &p_ext,
            _ => &fpath,
        };
        let replacement = if shell_quote && !is_raw {
            shell_quote_for_context(&res, start, raw_val)
        } else {
            raw_val.clone()
        };
        res.replace_range(start..end, &replacement);
        search_from = start + replacement.len();
    }

    res
}

/// Substitutes `{dir_picker...}` macros and their modifiers (`:name`, `:dir`,
/// `:parent`, `:path:`, `:raw`) with the chosen directory path.
///
/// Substitutions are POSIX shell-quoted by default unless `:raw` is specified.
pub fn apply_dir_picker_macros(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
) -> String {
    apply_dir_picker_macros_inner(template_str, chosen_path, ctx, true)
}

/// Substitutes `{dir_picker...}` macros without POSIX shell quoting.
///
/// Use for non-shell targets such as editor file paths passed directly via
/// `Command::arg`.
pub fn apply_dir_picker_macros_raw(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
) -> String {
    apply_dir_picker_macros_inner(template_str, chosen_path, ctx, false)
}

fn apply_dir_picker_macros_inner(
    template_str: &str,
    chosen_path: &Path,
    ctx: Option<&MacroContext>,
    shell_quote: bool,
) -> String {
    if !template_str.contains("{dir_picker") {
        return template_str.to_string();
    }
    let dpath = chosen_path.to_string_lossy().to_string();
    let p_name = chosen_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let p_dir = chosen_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut res = template_str.to_string();
    let mut search_from = 0usize;

    if let Some(caps) = DIR_PICKER_MACRO_RE.captures(&res) {
        if let (Some(full), Some(m_type)) = (caps.get(0), caps.get(1)) {
            let (_, is_raw, modifier, _) =
                parse_picker_macro_flags(m_type.as_str(), caps.get(2).map(|m| m.as_str()), ctx);
            if modifier.is_none() {
                let preceding = &res[..full.start()];
                let dir_cap = PRECEDING_QUOTED_DIR_RE
                    .captures(preceding)
                    .or_else(|| PRECEDING_UNQUOTED_DIR_RE.captures(preceding));
                if let Some(dc) = dir_cap {
                    if let Some(dir_match) = dc.get(1) {
                        let cand = dir_match.as_str();
                        let cand_resolved = match ctx {
                            Some(c) if cand.contains('{') => interpolate_placeholders(cand, c),
                            _ => cand.to_string(),
                        };
                        let home_fallback = PathBuf::from("/");
                        let home_ref = ctx.map(|c| c.home_dir.as_path()).unwrap_or(&home_fallback);
                        let cand_path = expand_tilde_path(&cand_resolved, home_ref);
                        let cand_clean = cand_path
                            .to_string_lossy()
                            .trim_end_matches('/')
                            .to_string();
                        let parent_clean = p_dir.trim_end_matches('/').to_string();
                        if (!cand_clean.is_empty() && cand_clean == parent_clean)
                            || cand_path.is_dir()
                        {
                            let replacement = if shell_quote && !is_raw {
                                shell_quote_for_context(&res, dir_match.start(), &dpath)
                            } else {
                                dpath.clone()
                            };
                            let start = dir_match.start();
                            let end = full.end();
                            res.replace_range(start..end, &replacement);
                            search_from = start + replacement.len();
                        }
                    }
                }
            }
        }
    }

    while let Some(caps) = DIR_PICKER_MACRO_RE.captures(&res[search_from..]) {
        let full = caps.get(0).unwrap();
        let start = search_from + full.start();
        let end = search_from + full.end();
        let m_type = caps[1].to_string();
        let spec_opt = caps.get(2).map(|m| m.as_str().to_string());
        let (_, is_raw, modifier, _) = parse_picker_macro_flags(&m_type, spec_opt.as_deref(), ctx);
        let raw_val = match modifier.as_deref() {
            Some("name") => &p_name,
            Some("dir") | Some("parent") => &p_dir,
            _ => &dpath,
        };
        let replacement = if shell_quote && !is_raw {
            shell_quote_for_context(&res, start, raw_val)
        } else {
            raw_val.clone()
        };
        res.replace_range(start..end, &replacement);
        search_from = start + replacement.len();
    }

    res
}

/// Which modular date/time picker modal a `.mnu` macro requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateTimePickerKind {
    /// `{date_picker...}`
    Date,
    /// `{time_picker...}`
    Time,
    /// `{datetime_picker...}`
    DateTime,
}

/// Parsed specification for `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTimePickerSpec {
    /// Picker variant to open.
    pub kind: DateTimePickerKind,
    /// When `true`, open time spinner in 24-hour mode (defaults to `false` = 12h AM/PM).
    pub use_24h: bool,
    /// When `true`, include seconds column (defaults to `false`).
    pub show_seconds: bool,
    /// When `true`, start calendar weeks on Monday (defaults to `false` = Sunday).
    pub monday_first: bool,
    /// When `true`, fill leading/trailing empty calendar slots with dimmed prev/next-month dates (defaults to `true`).
    pub show_adjacent_days: bool,
    /// When `true`, skip POSIX shell quoting during substitution.
    pub is_raw: bool,
}

/// Regular expression matching `{date_picker...}`, `{time_picker...}`, and `{datetime_picker...}`.
static DATETIME_PICKER_MACRO_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r"\{(date_picker|time_picker|datetime_picker)(?::([^{}]*))?\}").unwrap()
});

/// Returns `true` when the `{` at byte index `brace_pos` is escaped by an odd number
/// of immediately preceding `{` characters (e.g. `{{date_picker}}`).
fn is_escaped_open_brace(text: &str, brace_pos: usize) -> bool {
    let preceding = text[..brace_pos]
        .bytes()
        .rev()
        .take_while(|&b| b == b'{')
        .count();
    preceding % 2 == 1
}

/// Parses optional colon-delimited flags (`:24h`, `:12h`, `:seconds`/`:sec`, `:mon`/`:sun`, `:adjacent`/`:no-adjacent`, `:raw`)
/// from a date/time picker macro specification.
fn parse_datetime_picker_flags(kind: DateTimePickerKind, spec: Option<&str>) -> DateTimePickerSpec {
    let mut out = DateTimePickerSpec {
        kind,
        use_24h: false,
        show_seconds: false,
        monday_first: false,
        show_adjacent_days: true,
        is_raw: false,
    };
    if let Some(raw) = spec {
        for tok in raw.split(':').map(str::trim).filter(|s| !s.is_empty()) {
            match tok.to_ascii_lowercase().as_str() {
                "24h" | "24" => out.use_24h = true,
                "12h" | "12" => out.use_24h = false,
                "seconds" | "sec" | "s" => out.show_seconds = true,
                "mon" | "monday" => out.monday_first = true,
                "sun" | "sunday" => out.monday_first = false,
                "adjacent" | "adj" => out.show_adjacent_days = true,
                "no-adjacent" | "no-adj" | "noadjacent" | "noadj" => out.show_adjacent_days = false,
                "raw" => out.is_raw = true,
                _ => {}
            }
        }
    }
    out
}

/// Extracts the first unescaped `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}`
/// directive from an action string (skipping double-brace `{{...}}` literals).
pub fn extract_datetime_picker_spec(action_str: &str) -> Option<DateTimePickerSpec> {
    let mut search_from = 0usize;
    while let Some(caps) = DATETIME_PICKER_MACRO_RE.captures(&action_str[search_from..]) {
        let full = caps.get(0)?;
        let abs_start = search_from + full.start();
        if is_escaped_open_brace(action_str, abs_start) {
            search_from += full.end();
            continue;
        }
        let kind = match caps.get(1)?.as_str() {
            "date_picker" => DateTimePickerKind::Date,
            "time_picker" => DateTimePickerKind::Time,
            "datetime_picker" => DateTimePickerKind::DateTime,
            _ => return None,
        };
        return Some(parse_datetime_picker_flags(
            kind,
            caps.get(2).map(|m| m.as_str()),
        ));
    }
    None
}

/// Substitutes `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}` macros
/// of `kind` with POSIX shell quoting (unless `:raw` is set on the macro).
pub fn apply_datetime_picker_macros(
    template_str: &str,
    kind: DateTimePickerKind,
    chosen: &str,
) -> String {
    apply_datetime_picker_macros_inner(template_str, kind, chosen, true)
}

/// Substitutes `{date_picker...}`, `{time_picker...}`, or `{datetime_picker...}` macros
/// of `kind` without POSIX shell quoting.
pub fn apply_datetime_picker_macros_raw(
    template_str: &str,
    kind: DateTimePickerKind,
    chosen: &str,
) -> String {
    apply_datetime_picker_macros_inner(template_str, kind, chosen, false)
}

/// Core substitution pass for date/time picker macros, skipping double-brace escaped literals.
fn apply_datetime_picker_macros_inner(
    template_str: &str,
    kind: DateTimePickerKind,
    chosen: &str,
    shell_quote: bool,
) -> String {
    let target_name = match kind {
        DateTimePickerKind::Date => "date_picker",
        DateTimePickerKind::Time => "time_picker",
        DateTimePickerKind::DateTime => "datetime_picker",
    };
    if !template_str.contains(target_name) {
        return template_str.to_string();
    }

    let mut res = template_str.to_string();
    let mut search_from = 0usize;
    while let Some(caps) = DATETIME_PICKER_MACRO_RE.captures(&res[search_from..]) {
        let full = caps.get(0).unwrap();
        let start = search_from + full.start();
        let end = search_from + full.end();
        if is_escaped_open_brace(&res, start) {
            search_from = end;
            continue;
        }
        let m_type = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if m_type != target_name {
            search_from = end;
            continue;
        }
        let spec = parse_datetime_picker_flags(kind, caps.get(2).map(|m| m.as_str()));
        let replacement = if shell_quote && !spec.is_raw {
            shell_quote_for_context(&res, start, chosen)
        } else {
            chosen.to_string()
        };
        res.replace_range(start..end, &replacement);
        search_from = start + replacement.len();
    }
    res
}
/// Regular expression matching toast macro directives `{toast:[duration:]"message"}`.
static TOAST_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(r#"\{toast:\s*(?:(\d+(?:\.\d+)?)\s*:\s*)?(?:"([^"]*)"|'([^']*)'|([^}]+))\s*\}"#)
        .unwrap()
});

/// Toast notification severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ToastSeverity {
    /// Informational message badge (blue/accent block)
    #[default]
    Information,
    /// Warning message badge (yellow block)
    Warning,
    /// Error message badge (red block)
    Error,
}

/// A parsed toast notification resulting from `{toast:...}` macro evaluation or programmatic dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastNotification {
    /// Body text displayed inside the notification box
    pub message: String,
    /// Optional bold title header
    pub title: Option<String>,
    /// Visual severity level
    pub severity: ToastSeverity,
    /// Lifetime of the toast in seconds before automatic dismissal
    pub timeout_secs: f64,
}

impl ToastNotification {
    /// Constructs a new toast notification with `Information` severity.
    pub fn new(message: impl Into<String>, title: Option<String>, timeout_secs: f64) -> Self {
        Self {
            message: message.into(),
            title,
            severity: ToastSeverity::Information,
            timeout_secs,
        }
    }
}

/// Extracts `{toast:SECONDS:"MESSAGE"}` tokens, interpolates nested placeholders inside
/// the message text, and returns the cleaned string along with the extracted toast notifications.
pub fn extract_toasts(text: &str, ctx: &MacroContext) -> (String, Vec<ToastNotification>) {
    if !text.contains("{toast:") {
        return (text.to_string(), Vec::new());
    }

    let mut notifications = Vec::new();
    let cleaned = TOAST_RE.replace_all(text, |caps: &Captures| {
        let timeout = caps
            .get(1)
            .and_then(|m| m.as_str().parse::<f64>().ok())
            .unwrap_or_else(|| ctx.config.settings.toast_timeout.unwrap_or(2.0));

        let raw_msg = caps
            .get(2)
            .or_else(|| caps.get(3))
            .or_else(|| caps.get(4))
            .map(|m| m.as_str())
            .unwrap_or("")
            .trim();

        let interp_msg = if raw_msg.contains('{') {
            interpolate_placeholders(raw_msg, ctx)
        } else {
            raw_msg.to_string()
        };

        notifications.push(ToastNotification {
            message: interp_msg,
            title: None,
            severity: ToastSeverity::Information,
            timeout_secs: timeout,
        });

        ""
    });

    (cleaned.into_owned(), notifications)
}

/// Parsed payload of an interactive `{message:...}` macro.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageMacroData {
    /// Optional modal header title (`title="..."`). `None` means no title badge.
    pub title: Option<String>,
    /// Message body text (`text="..."` or shorthand `{message:"..."}`).
    pub text: String,
}

/// Parsed fields from an inline `{message:...}` or `{param:...}` macro body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InlineMacroFields {
    pub title: Option<String>,
    pub text: Option<String>,
    pub default_value: Option<String>,
    pub masked: bool,
    pub raw: bool,
}

/// Scans a macro span starting at `start` (pointing at `{`) to its matching
/// closing `}`, respecting `"..."`, `'...'`, `` `...` `` quotes (with backslash
/// escapes) and nested `{...}` placeholders.
pub(crate) fn scan_balanced_macro_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut chars = text[start..].char_indices();

    while let Some((off, ch)) = chars.next() {
        if let Some(q) = in_quote {
            if ch == '\\' {
                let _ = chars.next();
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(start + off + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses a single quoted (`"..."`, `'...'`, `` `...` ``) value starting at
/// `s[0]`, returning `(unescaped_value, remaining_slice_after_closing_quote)`.
fn parse_quoted_value(s: &str) -> Option<(String, &str)> {
    let mut chars = s.char_indices();
    let (_, delim) = chars.next()?;
    if !matches!(delim, '"' | '\'' | '`') {
        return None;
    }
    let mut out = String::new();
    while let Some((off, ch)) = chars.next() {
        if ch == '\\' {
            if let Some((_, next_ch)) = chars.next() {
                match next_ch {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    c if c == delim => out.push(c),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push('\\');
            }
            continue;
        }
        if ch == delim {
            return Some((out, &s[off + ch.len_utf8()..]));
        }
        out.push(ch);
    }
    None
}

/// Splits the inner argument list of `{concat: ...}` on unquoted, top-level
/// (`brace_depth == 0`) `:` separators, unquoting quoted literals while
/// preserving whitespace inside quotes.
fn split_concat_args(inner: &str) -> Vec<(String, bool)> {
    let mut args = Vec::new();
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            // Empty argument before `:`
            args.push((String::new(), false));
            rest = stripped;
            continue;
        }

        if matches!(rest.as_bytes().first(), Some(b'"' | b'\'' | b'`')) {
            if let Some((qval, tail)) = parse_quoted_value(rest) {
                args.push((qval, true));
                let after_ws = tail.trim_start();
                if let Some(stripped) = after_ws.strip_prefix(':') {
                    rest = stripped;
                    if rest.trim().is_empty() {
                        args.push((String::new(), false));
                        break;
                    }
                    continue;
                } else {
                    rest = after_ws;
                    continue;
                }
            }
        }

        let mut depth = 0usize;
        let mut in_quote: Option<char> = None;
        let mut escaped = false;
        let mut split_at = rest.len();
        for (idx, ch) in rest.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' && in_quote.is_some() {
                escaped = true;
                continue;
            }
            if let Some(q) = in_quote {
                if ch == q {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' | '`' => in_quote = Some(ch),
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                ':' if depth == 0 => {
                    split_at = idx;
                    break;
                }
                _ => {}
            }
        }
        let seg = rest[..split_at].trim();
        args.push((seg.to_string(), false));
        if split_at < rest.len() {
            rest = &rest[split_at + 1..];
            if rest.trim().is_empty() {
                args.push((String::new(), false));
                break;
            }
        } else {
            break;
        }
    }

    args
}

/// Expands all unescaped `{concat: <s1>: <s2>[: ...]}` string concatenation
/// directives, including arbitrarily nested `{concat:...}` expressions.
pub fn expand_concat_macros(text: &str) -> String {
    expand_concat_internal(text, 0)
}

fn expand_concat_internal(text: &str, depth: usize) -> String {
    if depth >= 16 || !text.contains("{concat:") {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut cursor = 0usize;

    while let Some(rel) = text[cursor..].find("{concat:") {
        let start = cursor + rel;
        if start > 0 && bytes[start - 1] == b'{' {
            out.push_str(&text[cursor..start + 8]);
            cursor = start + 8;
            continue;
        }
        if let Some(end) = scan_balanced_macro_end(text, start) {
            out.push_str(&text[cursor..start]);
            let inner = &text[start + 8..end - 1];
            for (arg, was_quoted) in split_concat_args(inner) {
                if !was_quoted && arg.contains("{concat:") {
                    out.push_str(&expand_concat_internal(&arg, depth + 1));
                } else {
                    out.push_str(&arg);
                }
            }
            cursor = end;
        } else {
            out.push_str(&text[cursor..start + 8]);
            cursor = start + 8;
        }
    }

    out.push_str(&text[cursor..]);
    out
}

/// Checks if `rest` starts with a recognized inline macro key/flag token.
fn starts_with_macro_key(rest: &str) -> bool {
    let trimmed = rest.trim_start();
    for key in ["title", "text", "prompt", "default", "masked", "raw"] {
        if let Some(after) = trimmed.strip_prefix(key) {
            let after_ws = after.trim_start();
            if after_ws.is_empty() || after_ws.starts_with('=') || after_ws.starts_with(':') {
                return true;
            }
        }
    }
    false
}

/// Reads an unquoted value up to the next `:` that precedes another recognized
/// macro key/flag (preserving nested `{...}` and trailing colons such as
/// `prompt=Enter Host or IP:`).
fn parse_unquoted_value(s: &str) -> (String, &str) {
    let mut depth = 0usize;
    for (off, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                let after_colon = &s[off + 1..];
                if starts_with_macro_key(after_colon) {
                    let val = s[..off].trim().replace("\\n", "\n");
                    return (val, &s[off..]);
                }
            }
            _ => {}
        }
    }
    (s.trim().replace("\\n", "\n"), "")
}

/// Parses colon-separated `key = value` pairs and flags inside `{message:...}`
/// or `{param:...}` / `{prompt:...}` payloads.
///
/// Supports optional spaces around `:` and `=`, quoted values (`"`, `'`, `` ` ``),
/// shorthand positional text (`{message:"TEXT"}` / `{param:"TEXT"}`), and
/// legacy flags (`masked`, `masked=true`, `raw`, `raw=true`).
pub(crate) fn parse_inline_macro_fields(inner: &str) -> InlineMacroFields {
    let mut fields = InlineMacroFields::default();
    let mut rest = inner.trim();

    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(':') {
            rest = stripped.trim_start();
            continue;
        }
        if rest.is_empty() {
            break;
        }

        // Check if this segment begins with a recognized key/flag
        let mut matched_key: Option<(&str, &str)> = None;
        for key in ["title", "text", "prompt", "default", "masked", "raw"] {
            if let Some(after) = rest.strip_prefix(key) {
                let after_ws = after.trim_start();
                if after_ws.is_empty() || after_ws.starts_with('=') || after_ws.starts_with(':') {
                    matched_key = Some((key, after_ws));
                    break;
                }
            }
        }

        if let Some((key, after_key)) = matched_key {
            if let Some(after_eq) = after_key.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                let (val, next_rest) = if let Some((qval, rem)) = parse_quoted_value(val_start) {
                    (qval, rem)
                } else {
                    parse_unquoted_value(val_start)
                };
                match key {
                    "title" => fields.title = Some(val),
                    "text" | "prompt" => fields.text = Some(val),
                    "default" => fields.default_value = Some(val),
                    "masked" => {
                        fields.masked = !val.eq_ignore_ascii_case("false") && val != "0";
                    }
                    "raw" => {
                        fields.raw = !val.eq_ignore_ascii_case("false") && val != "0";
                    }
                    _ => {}
                }
                rest = next_rest.trim_start();
                if let Some(stripped) = rest.strip_prefix(':') {
                    rest = stripped;
                }
            } else {
                // Standalone boolean flag (`:masked`, `:raw`)
                match key {
                    "masked" => fields.masked = true,
                    "raw" => fields.raw = true,
                    _ => {}
                }
                rest = after_key.trim_start();
                if let Some(stripped) = rest.strip_prefix(':') {
                    rest = stripped;
                }
            }
        } else if let Some((qval, rem)) = parse_quoted_value(rest) {
            // Positional quoted shorthand: {message:"TEXT"} or {param:"TEXT"}
            fields.text = Some(qval);
            rest = rem.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        } else {
            // Positional unquoted fallback
            let (uval, rem) = parse_unquoted_value(rest);
            if !uval.is_empty() {
                fields.text = Some(uval);
            }
            rest = rem.trim_start();
            if let Some(stripped) = rest.strip_prefix(':') {
                rest = stripped;
            }
        }
    }

    fields
}

/// Finds the byte bounds and parsed [`MessageMacroData`] of the first
/// `{message:...}` macro in `text`, skipping double-brace escaped
/// `{{message:...}}` sequences.
///
/// Supports `{message:"TEXT"}` (no title) and
/// `{message:title="Title":text="Body"}` with `"`, `'`, or `` ` `` quotes and
/// optional whitespace around `:` and `=`.
pub fn find_message_macro_span(text: &str) -> Option<(usize, usize, MessageMacroData)> {
    const PREFIX: &str = "{message:";
    let bytes = text.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = text[search_from..].find(PREFIX) {
        let start = search_from + rel;
        // Skip double-brace escaped `{{message:...}}`
        if start > 0 && bytes[start - 1] == b'{' {
            search_from = start + PREFIX.len();
            continue;
        }
        if let Some(end) = scan_balanced_macro_end(text, start) {
            let inner = &text[start + PREFIX.len()..end - 1];
            let parsed = parse_inline_macro_fields(inner);
            let title = parsed.title.filter(|t| !t.is_empty());
            let body = parsed.text.unwrap_or_default();
            return Some((start, end, MessageMacroData { title, text: body }));
        }
        search_from = start + PREFIX.len();
    }

    None
}

/// Extracts the first `{message:...}` macro from `text`, interpolates nested
/// placeholders inside its title and body using `ctx`, and returns
/// `(remaining_text, MessageMacroData)`.
pub fn extract_first_message_macro(
    text: &str,
    ctx: &MacroContext,
) -> Option<(String, MessageMacroData)> {
    let (start, end, mut data) = find_message_macro_span(text)?;
    if let Some(ref t) = data.title {
        if t.contains('{') {
            data.title = Some(interpolate_placeholders(t, ctx));
        }
    }
    if data.text.contains('{') {
        data.text = interpolate_placeholders(&data.text, ctx);
    }
    let mut remaining = String::with_capacity(text.len());
    remaining.push_str(&text[..start]);
    remaining.push_str(&text[end..]);
    Some((remaining.trim().to_string(), data))
}

/// Recursively interpolates macro placeholders within a text string.
///
/// # Supported Directives
/// Internal sentinel used to preserve escaped `{{` during macro interpolation.
const ESCAPED_LBRACE_SENTINEL: &str = "\u{FDD0}";

/// Internal sentinel used to preserve escaped `}}` during macro interpolation.
const ESCAPED_RBRACE_SENTINEL: &str = "\u{FDD1}";

/// Masks doubled curly braces (`{{` / `}}`) with internal sentinels so literal
/// braces survive macro interpolation passes untouched, while preserving nested
/// single-brace macros such as `{command:echo {home}}` and `{info:{config_dir}/info.md}`.
fn mask_escaped_braces(text: &str) -> String {
    if !text.contains("{{") && !text.contains("}}") {
        return text.to_string();
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum BraceKind {
        Single,
        Escaped,
    }

    let chars: Vec<char> = text.chars().collect();
    let mut stack: Vec<BraceKind> = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '{' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                stack.push(BraceKind::Escaped);
                out.push_str(ESCAPED_LBRACE_SENTINEL);
                i += 2;
                continue;
            }
            stack.push(BraceKind::Single);
            out.push('{');
            i += 1;
            continue;
        }
        if chars[i] == '}' {
            if matches!(stack.last(), Some(BraceKind::Single)) {
                stack.pop();
                out.push('}');
                i += 1;
                continue;
            }
            if i + 1 < chars.len() && chars[i + 1] == '}' {
                if matches!(stack.last(), Some(BraceKind::Escaped)) {
                    stack.pop();
                }
                out.push_str(ESCAPED_RBRACE_SENTINEL);
                i += 2;
                continue;
            }
            out.push('}');
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Restores masked double-brace sentinels back into single literal `{` and `}`.
fn unmask_escaped_braces(text: &str) -> String {
    if text.contains(ESCAPED_LBRACE_SENTINEL) || text.contains(ESCAPED_RBRACE_SENTINEL) {
        text.replace(ESCAPED_LBRACE_SENTINEL, "{")
            .replace(ESCAPED_RBRACE_SENTINEL, "}")
    } else {
        text.to_string()
    }
}

/// Interpolates all dynamic placeholders in `text` using the provided [`MacroContext`].
///
/// # Supported Tiers
/// - Escaped literal braces: `{{` → `{`, `}}` → `}` (e.g. `{{user}}` → `{user}`)
/// - Environment variables: `{env:VAR_NAME}`
/// - Adaptive glyphs: `{nf:[char]:[nerd_hex]:[emoji]}`
/// - ASCII byte translations: `{ascii:NNN}`
/// - Builtin system paths: `{home}`, `{config_dir}`, `{dev_dir}`, `{scripts_dir}`, `{notebooks_dir}`, `{shortcuts_file}`, etc.
/// - System stats & badges: `{time_24}`, `{date}`, `{user}`, `{host}`, `{localip}`, `{battery}`
/// - Dot-notation config paths: `{user.<key>}`, `{settings.<key>}`, `{app.theme}`
/// - Command substitutions: `{command:<cmd>}` / `{cmd:<cmd>}` (30s cache)
///
/// # Recursion & Depth
/// Supports nested placeholders (e.g. `{command:echo {user.name}}`) up to a maximum
/// depth of 3 iterations to prevent infinite loops.
pub fn interpolate_placeholders(text: &str, ctx: &MacroContext) -> String {
    if text.is_empty() || (!text.contains('{') && !text.contains('}')) {
        return text.to_string();
    }
    let masked = mask_escaped_braces(text);
    let resolved = interpolate_internal(&masked, ctx, 0);
    unmask_escaped_braces(&resolved)
}

/// Interpolates trusted BashMenu placeholders via `ctx` AND expands read-only
/// `[IMH]` `{var:<name>}` parameters from `doc_vars` in a single brace-escape
/// lifecycle:
/// - `{{var:...}}` stays masked during `{var:...}` substitution and unmasks to
///   literal `{var:...}` at the end.
/// - Caller-supplied `doc_vars` values are inserted *after* `interpolate_internal`,
///   so they can never trigger `{command:...}` macro execution.
pub fn interpolate_placeholders_with_doc_vars(
    text: &str,
    ctx: &MacroContext,
    doc_vars: &std::collections::BTreeMap<String, String>,
) -> String {
    if text.is_empty() || (!text.contains('{') && !text.contains('}')) {
        return text.to_string();
    }
    let masked = mask_escaped_braces(text);
    let resolved = interpolate_internal(&masked, ctx, 0);
    let with_vars = crate::interactive_md::substitute_var_placeholders(&resolved, doc_vars);
    unmask_escaped_braces(&with_vars)
}

/// Parsed trailing `:if-true-text="..."` and `:if-false-text="..."` modifiers
/// attached to a boolean-returning placeholder expression.
#[derive(Debug, Default, PartialEq, Eq)]
struct ConditionalTextModifiers {
    if_true_text: Option<String>,
    if_false_text: Option<String>,
}

/// Checks whether `s` (immediately after a `:`) starts with `if-true-text=`
/// or `if-false-text=` (allowing optional whitespace around `=`).
fn match_conditional_text_key(s: &str) -> Option<(&'static str, &str)> {
    let trimmed = s.trim_start();
    for key in ["if-true-text", "if-false-text"] {
        if let Some(after) = trimmed.strip_prefix(key) {
            if let Some(after_eq) = after.trim_start().strip_prefix('=') {
                return Some((key, after_eq));
            }
        }
    }
    None
}

/// Parses `tail` (starting at a `:`) as one or more colon-separated
/// `if-true-text=<val>` / `if-false-text=<val>` directives consuming the
/// entire slice. Returns `None` if any unrecognized trailing text remains.
fn parse_conditional_text_suffix(mut tail: &str) -> Option<ConditionalTextModifiers> {
    let mut mods = ConditionalTextModifiers::default();
    let mut parsed_any = false;

    while !tail.is_empty() {
        tail = tail.trim_start();
        if tail.is_empty() {
            break;
        }
        let after_colon = tail.strip_prefix(':')?;
        let (key, after_eq) = match_conditional_text_key(after_colon)?;
        let val_start = after_eq.trim_start();

        let (val, next_tail) = if let Some((qval, rem)) = parse_quoted_value(val_start) {
            (qval, rem)
        } else {
            let mut brace_depth = 0usize;
            let mut split_at = val_start.len();
            for (idx, ch) in val_start.char_indices() {
                match ch {
                    '{' => brace_depth += 1,
                    '}' => brace_depth = brace_depth.saturating_sub(1),
                    ':' if brace_depth == 0
                        && match_conditional_text_key(&val_start[idx + 1..]).is_some() =>
                    {
                        split_at = idx;
                        break;
                    }
                    _ => {}
                }
            }
            let raw_val = val_start[..split_at].trim().replace("\\n", "\n");
            (raw_val, &val_start[split_at..])
        };

        match key {
            "if-true-text" => mods.if_true_text = Some(val),
            "if-false-text" => mods.if_false_text = Some(val),
            _ => {}
        }
        parsed_any = true;
        tail = next_tail;
    }

    if parsed_any {
        Some(mods)
    } else {
        None
    }
}

/// Splits a placeholder's inner expression into `(base_inner, modifiers)` when
/// it ends with one or more `:if-true-text=...` / `:if-false-text=...`
/// parameters outside quotes and nested braces.
fn split_conditional_text_modifiers(inner: &str) -> Option<(&str, ConditionalTextModifiers)> {
    let mut brace_depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;

    for (idx, ch) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            ':' if brace_depth == 0 => {
                if let Some(mods) = parse_conditional_text_suffix(&inner[idx..]) {
                    let base = inner[..idx].trim_end();
                    if !base.is_empty() {
                        return Some((base, mods));
                    }
                }
            }
            _ => {}
        }
    }

    None
}

/// Interprets a placeholder's evaluated string as a boolean when it matches
/// `true`/`false`, `yes`/`no` (case-insensitive), or `1`/`0`.
fn parse_boolean_result(val: &str) -> Option<bool> {
    let trimmed = val.trim();
    if trimmed.eq_ignore_ascii_case("true") || trimmed.eq_ignore_ascii_case("yes") || trimmed == "1"
    {
        Some(true)
    } else if trimmed.eq_ignore_ascii_case("false")
        || trimmed.eq_ignore_ascii_case("no")
        || trimmed == "0"
    {
        Some(false)
    } else {
        None
    }
}

/// Evaluates placeholders that carry trailing `:if-true-text="..."` and/or
/// `:if-false-text="..."` parameters.
///
/// The underlying placeholder is evaluated first; if its output is boolean
/// (`true`/`false`, `yes`/`no`, `1`/`0`), the matching conditional text is
/// substituted (expanding nested placeholders inside only the chosen branch).
/// If the matching branch was omitted, the original boolean output is preserved.
fn expand_conditional_text_macros(text: &str, ctx: &MacroContext, depth: usize) -> String {
    if depth >= 4 || (!text.contains("if-true-text") && !text.contains("if-false-text")) {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;

    while let Some(rel) = text[cursor..].find('{') {
        let start = cursor + rel;
        let Some(end) = scan_balanced_macro_end(text, start) else {
            out.push_str(&text[cursor..start + 1]);
            cursor = start + 1;
            continue;
        };

        let inner = &text[start + 1..end - 1];
        let Some((base_inner, mods)) = split_conditional_text_modifiers(inner) else {
            // This outer span does not carry top-level conditional modifiers,
            // but an inner nested placeholder (e.g. inside `{concat:...}`) might.
            out.push_str(&text[cursor..start + 1]);
            cursor = start + 1;
            continue;
        };

        out.push_str(&text[cursor..start]);

        let (evaluated, bool_result) = if let Some(raw_cmd) = base_inner
            .strip_prefix("command:")
            .or_else(|| base_inner.strip_prefix("cmd:"))
        {
            if !ctx.allow_command_macros {
                // Keep blocked `{command:...}` intact without executing it.
                out.push_str(&text[start..end]);
                cursor = end;
                continue;
            }
            let resolved_cmd = if raw_cmd.contains('{') && depth < 3 {
                interpolate_internal(raw_cmd, ctx, depth + 1)
            } else {
                raw_cmd.to_string()
            };
            let unmasked_cmd = unmask_escaped_braces(&resolved_cmd);
            let (stdout, exit_ok) = eval_command_substitution_with_status(&unmasked_cmd);
            let parsed = parse_boolean_result(&stdout).or(Some(exit_ok));
            (stdout, parsed)
        } else {
            let base_macro = format!("{{{}}}", base_inner);
            let evaluated = interpolate_internal(&base_macro, ctx, depth + 1);
            if evaluated == base_macro {
                // Base placeholder did not resolve (e.g. unknown placeholder).
                out.push_str(&text[start..end]);
                cursor = end;
                continue;
            }
            let parsed = parse_boolean_result(&evaluated);
            (evaluated, parsed)
        };

        let replacement = match bool_result {
            Some(true) => match mods.if_true_text {
                Some(t) => {
                    if t.contains('{') && depth < 3 {
                        interpolate_internal(&t, ctx, depth + 1)
                    } else {
                        t
                    }
                }
                None => evaluated,
            },
            Some(false) => match mods.if_false_text {
                Some(f) => {
                    if f.contains('{') && depth < 3 {
                        interpolate_internal(&f, ctx, depth + 1)
                    } else {
                        f
                    }
                }
                None => evaluated,
            },
            None => evaluated,
        };
        out.push_str(&replacement);

        cursor = end;
    }

    out.push_str(&text[cursor..]);
    out
}

/// Internal recursive helper for macro interpolation with recursion depth limit protection.
fn interpolate_internal(text: &str, ctx: &MacroContext, depth: usize) -> String {
    // Short-circuit: if string is empty or contains no curly braces, nothing to interpolate
    if text.is_empty() || !text.contains('{') {
        return text.to_string();
    }

    // Step 0. Toast tokens: strip so they do not leak into visible labels/titles
    let mut res = if text.contains("{toast:") {
        TOAST_RE.replace_all(text, "").to_string()
    } else {
        text.to_string()
    };

    // Step 0.5. Conditional boolean text modifiers: :if-true-text="..." / :if-false-text="..."
    if res.contains("if-true-text") || res.contains("if-false-text") {
        res = expand_conditional_text_macros(&res, ctx, depth);
    }

    // Step 1. CP437 ASCII codes: {ascii:NNN}
    res = parse_ascii_val(&res);

    // Step 2. Adaptive glyph: {nf:...} (prefers Nerd Font glyph if use_nerd_fonts is enabled)
    if res.contains("{nf:") {
        let use_nerd = ctx
            .use_nerd_fonts
            .unwrap_or_else(|| ctx.config.settings.use_nerd_fonts.unwrap_or(true));
        res = NF_RE
            .replace_all(&res, |caps: &Captures| resolve_glyph(&caps[0], use_nerd))
            .to_string();
    }

    // Step 3. Environment variables: {env:VAR_NAME}
    if res.contains("{env:") {
        res = ENV_RE
            .replace_all(&res, |caps: &Captures| {
                std::env::var(&caps[1]).unwrap_or_default()
            })
            .to_string();
    }

    // Step 4. Runtime & System Builtins (computed lazily only if referenced)
    let mut direct_map: HashMap<&str, String> = HashMap::new();

    if res.contains("{home}") {
        direct_map.insert("{home}", ctx.home_dir.to_string_lossy().to_string());
    }
    if res.contains("{dev_dir}") || res.contains("{dev}") {
        let dev_str = ctx.dev_dir.to_string_lossy().to_string();
        direct_map.insert("{dev_dir}", dev_str.clone());
        direct_map.insert("{dev}", dev_str);
    }
    if res.contains("{defaults_dir}") || res.contains("{defaults}") {
        let defaults_str = ctx.defaults_dir().to_string_lossy().to_string();
        direct_map.insert("{defaults_dir}", defaults_str.clone());
        direct_map.insert("{defaults}", defaults_str);
    }
    if res.contains("{config_dir}") || res.contains("{config}") {
        let cfg_dir = ctx.effective_config_dir().to_string_lossy().to_string();
        direct_map.insert("{config_dir}", cfg_dir.clone());
        direct_map.insert("{config}", cfg_dir);
    }
    if res.contains("{scripts_dir}") || res.contains("{scripts}") {
        let scripts_dir = ctx
            .config
            .settings
            .scripts_dir
            .clone()
            .unwrap_or_else(|| format!("{}/scripts", ctx.effective_config_dir().display()));
        direct_map.insert("{scripts_dir}", scripts_dir.clone());
        direct_map.insert("{scripts}", scripts_dir);
    }
    if res.contains("{templates_dir}") || res.contains("{templates}") {
        let templates_dir = ctx
            .config
            .settings
            .templates_dir
            .clone()
            .unwrap_or_else(|| format!("{}/templates", ctx.effective_config_dir().display()));
        direct_map.insert("{templates_dir}", templates_dir.clone());
        direct_map.insert("{templates}", templates_dir);
    }
    if res.contains("{layouts_dir}") || res.contains("{layouts}") {
        let layouts_dir = ctx.layouts_dir().to_string_lossy().to_string();
        direct_map.insert("{layouts_dir}", layouts_dir.clone());
        direct_map.insert("{layouts}", layouts_dir);
    }
    if res.contains("{plugins_dir}") || res.contains("{plugins}") {
        let plugins_dir = ctx.plugins_dir().to_string_lossy().to_string();
        direct_map.insert("{plugins_dir}", plugins_dir.clone());
        direct_map.insert("{plugins}", plugins_dir);
    }
    if res.contains("{imh_dir}") || res.contains("{imh}") {
        let imh_dir = ctx.imh_dir().to_string_lossy().to_string();
        direct_map.insert("{imh_dir}", imh_dir.clone());
        direct_map.insert("{imh}", imh_dir);
    }
    if res.contains("{assets_dir}") || res.contains("{assets}") {
        let assets_dir = ctx.assets_dir().to_string_lossy().to_string();
        direct_map.insert("{assets_dir}", assets_dir.clone());
        direct_map.insert("{assets}", assets_dir);
    }
    if res.contains("{cache_dir}") || res.contains("{cache}") {
        let cache_dir = ctx
            .config
            .settings
            .cache_dir
            .clone()
            .unwrap_or_else(|| ctx.default_cache_dir().to_string_lossy().to_string());
        direct_map.insert("{cache_dir}", cache_dir.clone());
        direct_map.insert("{cache}", cache_dir);
    }
    if res.contains("{notebooks_dir}") || res.contains("{notebooks}") {
        let notebooks_dir = ctx.notebooks_dir().to_string_lossy().to_string();
        direct_map.insert("{notebooks_dir}", notebooks_dir.clone());
        direct_map.insert("{notebooks}", notebooks_dir);
    }
    if res.contains("{shortcuts_file}") || res.contains("{shortcuts}") {
        let shortcuts_file = ctx.shortcuts_file().to_string_lossy().to_string();
        direct_map.insert("{shortcuts_file}", shortcuts_file.clone());
        direct_map.insert("{shortcuts}", shortcuts_file);
    }
    if res.contains("{fonts_dir}") || res.contains("{fonts}") {
        let fonts_dir = ctx.fonts_dir().to_string_lossy().to_string();
        direct_map.insert("{fonts_dir}", fonts_dir.clone());
        direct_map.insert("{fonts}", fonts_dir);
    }

    // Shell profiles and editor configs (guarded to avoid disk stats per frame)
    if res.contains("{bashrc}") {
        direct_map.insert(
            "{bashrc}",
            ctx.home_dir.join(".bashrc").to_string_lossy().to_string(),
        );
    }
    if res.contains("{bash_aliases}") {
        direct_map.insert(
            "{bash_aliases}",
            ctx.home_dir
                .join(".bash_aliases")
                .to_string_lossy()
                .to_string(),
        );
    }
    if res.contains("{zshrc}") {
        direct_map.insert(
            "{zshrc}",
            ctx.home_dir.join(".zshrc").to_string_lossy().to_string(),
        );
    }
    if res.contains("{profile}") {
        direct_map.insert(
            "{profile}",
            resolve_profile_path(&ctx.home_dir)
                .to_string_lossy()
                .to_string(),
        );
    }
    if res.contains("{bash_profile}") {
        direct_map.insert(
            "{bash_profile}",
            resolve_bash_profile_path(&ctx.home_dir)
                .to_string_lossy()
                .to_string(),
        );
    }
    if res.contains("{zprofile}") {
        direct_map.insert(
            "{zprofile}",
            ctx.home_dir.join(".zprofile").to_string_lossy().to_string(),
        );
    }
    if res.contains("{shell_profile}") {
        direct_map.insert(
            "{shell_profile}",
            resolve_shell_profile(&ctx.home_dir)
                .to_string_lossy()
                .to_string(),
        );
    }
    if res.contains("{vimrc}") {
        direct_map.insert(
            "{vimrc}",
            ctx.home_dir.join(".vimrc").to_string_lossy().to_string(),
        );
    }
    if res.contains("{nanorc}") {
        direct_map.insert(
            "{nanorc}",
            ctx.home_dir.join(".nanorc").to_string_lossy().to_string(),
        );
    }

    // Cross-Platform Environment
    if res.contains("{prefix}") {
        let prefix = std::env::var("PREFIX").unwrap_or_else(|_| "/usr".to_string());
        direct_map.insert("{prefix}", prefix);
    }
    if res.contains("{termux_properties}") {
        direct_map.insert(
            "{termux_properties}",
            ctx.home_dir
                .join(".termux/termux.properties")
                .to_string_lossy()
                .to_string(),
        );
    }
    if res.contains("{termux_storage}") {
        direct_map.insert(
            "{termux_storage}",
            ctx.home_dir.join("storage").to_string_lossy().to_string(),
        );
    }
    if res.contains("{powershell_profile}") {
        let powershell_profile = std::env::var("PROFILE").unwrap_or_else(|_| {
            ctx.home_dir
                .join("Documents/PowerShell/Microsoft.PowerShell_profile.ps1")
                .to_string_lossy()
                .to_string()
        });
        direct_map.insert("{powershell_profile}", powershell_profile);
    }
    if res.contains("{appdata}") {
        direct_map.insert("{appdata}", std::env::var("APPDATA").unwrap_or_default());
    }
    if res.contains("{userprofile}") {
        let userprofile = std::env::var("USERPROFILE")
            .unwrap_or_else(|_| ctx.home_dir.to_string_lossy().to_string());
        direct_map.insert("{userprofile}", userprofile);
    }

    // Divider
    if res.contains("{divider}") {
        let div_len = ctx.window_width.max(10);
        direct_map.insert("{divider}", "─".repeat(div_len));
    }

    if res.contains("{user}") || res.contains("{username}") {
        let user_name = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        direct_map.insert("{user}", user_name.clone());
        direct_map.insert("{username}", user_name);
    }
    if res.contains("{host}") || res.contains("{hostname}") {
        let host_name = std::env::var("HOSTNAME").unwrap_or_else(|_| "localhost".to_string());
        direct_map.insert("{host}", host_name.clone());
        direct_map.insert("{hostname}", host_name);
    }
    if res.contains("{user-mode}") {
        #[cfg(unix)]
        let is_root = unsafe { libc::geteuid() } == 0;
        #[cfg(not(unix))]
        let is_root = false;
        let user_mode = if is_root { "Root" } else { "User" };
        direct_map.insert("{user-mode}", user_mode.to_string());
    }
    if res.contains("{version}") {
        direct_map.insert("{version}", ctx.version.clone());
    }
    if res.contains("{build}") {
        direct_map.insert("{build}", crate::BUILD_INFO.to_string());
    }
    if res.contains("{env}") || res.contains("{environment}") {
        let env_info = ctx.format_env_info();
        direct_map.insert("{env}", env_info.clone());
        direct_map.insert("{environment}", env_info);
    }
    if res.contains("{bashmenu_yml}") {
        direct_map.insert(
            "{bashmenu_yml}",
            full_file_location(&ctx.resolve_config_path()),
        );
    }
    if res.contains("{bashmenu_mnu}") {
        direct_map.insert(
            "{bashmenu_mnu}",
            full_file_location(&ctx.resolve_menu_path()),
        );
    }
    if res.contains("{bashmenu_themes}") {
        direct_map.insert(
            "{bashmenu_themes}",
            full_file_location(&ctx.resolve_themes_path()),
        );
    }
    if res.contains("{shortcuts_yml}") {
        direct_map.insert(
            "{shortcuts_yml}",
            full_file_location(&ctx.resolve_shortcuts_path()),
        );
    }
    if res.contains("{cheat_yml}") {
        direct_map.insert("{cheat_yml}", full_file_location(&ctx.resolve_cheat_path()));
    }
    if res.contains("{color_mode}") {
        let cm = ctx.color_mode.clone().unwrap_or_else(detect_color_mode);
        direct_map.insert("{color_mode}", cm);
    }
    if res.contains("{tty_mode}") {
        let tm = ctx.tty_mode.clone().unwrap_or_else(detect_tty_mode);
        direct_map.insert("{tty_mode}", tm);
    }
    if res.contains("{theme}") || res.contains("{app.theme}") {
        direct_map.insert("{theme}", ctx.config.theme.clone());
        direct_map.insert("{app.theme}", ctx.config.theme.clone());
    }
    if res.contains("{layout}") {
        direct_map.insert("{layout}", ctx.resolve_layout_name());
    }
    if res.contains("{layout_file}") {
        direct_map.insert(
            "{layout_file}",
            full_file_location(&ctx.resolve_layout_path()),
        );
    }
    if res.contains("{note_layout}") {
        direct_map.insert("{note_layout}", ctx.resolve_note_layout_name());
    }
    if res.contains("{note_layout_file}") {
        direct_map.insert(
            "{note_layout_file}",
            full_file_location(&ctx.resolve_note_layout_path()),
        );
    }
    if res.contains("{locale}") {
        direct_map.insert("{locale}", crate::current_locale());
    }

    if res.contains("{window_width}") {
        direct_map.insert("{window_width}", ctx.window_width.to_string());
    }
    if res.contains("{window_height}") {
        direct_map.insert("{window_height}", ctx.window_height.to_string());
    }
    if res.contains("{screen_width}") {
        direct_map.insert("{screen_width}", ctx.screen_width.to_string());
    }

    if res.contains("{date") || res.contains("{time") {
        let times = get_local_time_strings();
        direct_map.insert("{date_time_24}", times.date_time_24);
        direct_map.insert("{date_time_24_short}", times.date_time_24_short);
        direct_map.insert("{date_time_12}", times.date_time_12);
        direct_map.insert("{date_time_12_short}", times.date_time_12_short);
        direct_map.insert("{date}", times.date);
        direct_map.insert("{time_24}", times.time_24);
        direct_map.insert("{time_24_short}", times.time_24_short);
        direct_map.insert("{time_12}", times.time_12);
        direct_map.insert("{time_12_short}", times.time_12_short);
    }
    if res.contains("{utc_seconds}") {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        direct_map.insert("{utc_seconds}", now.to_string());
    }

    if res.contains("{localip}") {
        direct_map.insert("{localip}", get_primary_ip());
    }
    if res.contains("{battery}") {
        direct_map.insert("{battery}", get_battery_info());
    }
    if res.contains("{battery_stat}") || res.contains("{battery_status}") {
        let stat = get_battery_status();
        direct_map.insert("{battery_stat}", stat.clone());
        direct_map.insert("{battery_status}", stat);
    }

    for (k, v) in direct_map {
        if res.contains(k) {
            res = res.replace(k, &v);
        }
    }

    // 5. Extra variables from context
    for (k, v) in &ctx.extra_vars {
        let placeholder = format!("{{{}}}", k);
        if res.contains(&placeholder) {
            res = res.replace(&placeholder, v);
        }
    }

    // 6. Dot notation properties: {user.<key>}, {settings.<key>}, {app.<key>}, etc.
    if res.contains('.') && res.contains('{') {
        let config_val = serde_json::to_value(ctx.config).unwrap_or(serde_json::Value::Null);

        res = DOT_RE
            .replace_all(&res, |caps: &Captures| {
                let path = &caps[1];
                if let Some(val) = resolve_config_dot_path(&config_val, path) {
                    val
                } else {
                    caps[0].to_string()
                }
            })
            .to_string();
    }

    // 6.25. Live native system checks: {installed:<name>} and {usergroup:...}
    if res.contains("{installed:") {
        res = INSTALLED_RE
            .replace_all(&res, |caps: &Captures| {
                let raw_target = &caps[1];
                let resolved_target = if raw_target.contains('{') && depth < 3 {
                    interpolate_internal(raw_target, ctx, depth + 1)
                } else {
                    raw_target.to_string()
                };
                if is_program_installed(&resolved_target, &ctx.home_dir) {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            })
            .to_string();
    }

    if res.contains("{usergroup:") {
        res = USERGROUP_RE
            .replace_all(&res, |caps: &Captures| {
                let raw_args = &caps[1];
                let resolved_args = if raw_args.contains('{') && depth < 3 {
                    interpolate_internal(raw_args, ctx, depth + 1)
                } else {
                    raw_args.to_string()
                };
                let (user_opt, group_opt) = parse_usergroup_args(&resolved_args);
                let is_member = group_opt
                    .as_deref()
                    .map(|g| is_user_in_group(user_opt.as_deref(), g))
                    .unwrap_or(false);
                if is_member {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            })
            .to_string();
    }

    // 6.5. Info markdown file macro: {info:<path>}
    if res.contains("{info:") {
        let mut guard = 0usize;
        while guard < 16 {
            let Some((start, end, path_expr)) = find_info_macro_span(&res) else {
                break;
            };
            let replacement = match ctx.render_info_file(&path_expr) {
                Ok((_, body)) => body,
                Err(err) => format!("[info error: {}]", err),
            };
            res.replace_range(start..end, &replacement);
            guard += 1;
        }
    }

    // 7. Command substitution: {command:<cmd>} / {cmd:<cmd>} with 30s TTL caching
    if ctx.allow_command_macros && (res.contains("{command:") || res.contains("{cmd:")) {
        res = COMMAND_RE
            .replace_all(&res, |caps: &Captures| {
                let raw_cmd = &caps[1];
                let resolved_cmd = if raw_cmd.contains('{') && depth < 3 {
                    interpolate_internal(raw_cmd, ctx, depth + 1)
                } else {
                    raw_cmd.to_string()
                };
                let unmasked_cmd = unmask_escaped_braces(&resolved_cmd);
                eval_command_substitution(&unmasked_cmd)
            })
            .to_string();
    }

    // 8. String concatenation: {concat: <s1>: <s2>[: ...]}
    if res.contains("{concat:") {
        res = expand_concat_macros(&res);
    }

    // Recursive resolution (up to depth 3) if placeholders remain
    if res.contains('{') && depth < 3 {
        res = interpolate_internal(&res, ctx, depth + 1);
    }

    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_interpolation_hierarchy() {
        let mut config = BashMenuConfig {
            theme: "cyberpunk".to_string(),
            ..Default::default()
        };
        config.user.insert(
            "postal_code".to_string(),
            serde_json::Value::String("49079".to_string()),
        );

        let _mode_lock = RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut ctx = MacroContext::new(&config);
        ctx.config_dir = PathBuf::from("/opt/bashmenu");
        ctx.home_dir = PathBuf::from("/home/user");

        // Environment variable
        std::env::set_var("BM_TEST_ENV", "Antigravity");
        assert_eq!(
            interpolate_placeholders("Hello {env:BM_TEST_ENV}", &ctx),
            "Hello Antigravity"
        );

        // Runtime builtins
        assert_eq!(
            interpolate_placeholders("Path: {config_dir}/bin", &ctx),
            "Path: /opt/bashmenu/bin"
        );
        assert_eq!(
            interpolate_placeholders("Path: {config}/bin", &ctx),
            "Path: /opt/bashmenu/bin"
        );
        assert_eq!(
            interpolate_placeholders("Active: {theme}", &ctx),
            "Active: cyberpunk"
        );

        // Dot variables: user.<key>
        assert_eq!(
            interpolate_placeholders("Zip: {user.postal_code}", &ctx),
            "Zip: 49079"
        );

        // CP437 ASCII macro
        assert_eq!(
            interpolate_placeholders("Border: {ascii:196}", &ctx),
            "Border: ─"
        );

        // Nested macro resolution: {scripts_dir} -> {config_dir}/scripts -> /opt/bashmenu/scripts
        assert_eq!(
            interpolate_placeholders("Run: {scripts_dir}/tool.sh", &ctx),
            "Run: /opt/bashmenu/scripts/tool.sh"
        );
    }

    #[test]
    fn test_location_placeholder_inheritance_standard_repo_and_local() {
        let _mode_lock = RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut config = BashMenuConfig::default();
        config.settings.scripts_dir = Some("{config_dir}/scripts".to_string());
        config.settings.templates_dir = Some("{config_dir}/templates".to_string());
        config.settings.cache_dir = Some("{home}/.cache/bashmenu".to_string());

        // 1. Standard mode: config_dir and cache_dir both inherit from {home}
        let std_ctx = MacroContext::new(&config)
            .with_dev_dir(PathBuf::from("/repo/bashmenu-rs"))
            .with_home_dir(PathBuf::from("/home/u"));
        assert_eq!(
            interpolate_placeholders("{dev_dir}|{dev}", &std_ctx),
            "/repo/bashmenu-rs|/repo/bashmenu-rs"
        );
        assert_eq!(
            interpolate_placeholders("{defaults_dir}|{defaults}", &std_ctx),
            "/repo/bashmenu-rs/defaults|/repo/bashmenu-rs/defaults"
        );
        assert_eq!(
            interpolate_placeholders("{config_dir}|{config}", &std_ctx),
            "/home/u/.config/bashmenu|/home/u/.config/bashmenu"
        );
        assert_eq!(
            interpolate_placeholders("{scripts_dir}|{scripts}", &std_ctx),
            "/home/u/.config/bashmenu/scripts|/home/u/.config/bashmenu/scripts"
        );
        assert_eq!(
            interpolate_placeholders("{templates_dir}|{templates}", &std_ctx),
            "/home/u/.config/bashmenu/templates|/home/u/.config/bashmenu/templates"
        );
        assert_eq!(
            interpolate_placeholders("{layouts_dir}|{layouts}", &std_ctx),
            "/home/u/.config/bashmenu/layouts|/home/u/.config/bashmenu/layouts"
        );
        assert_eq!(
            interpolate_placeholders("{plugins_dir}|{plugins}", &std_ctx),
            "/home/u/.config/bashmenu/plugins|/home/u/.config/bashmenu/plugins"
        );
        assert_eq!(
            interpolate_placeholders("{imh_dir}|{imh}", &std_ctx),
            "/home/u/.config/bashmenu/imh|/home/u/.config/bashmenu/imh"
        );
        assert_eq!(
            interpolate_placeholders("{assets_dir}|{assets}", &std_ctx),
            "/home/u/.config/bashmenu/assets|/home/u/.config/bashmenu/assets"
        );
        assert_eq!(
            interpolate_placeholders("{cache_dir}|{cache}", &std_ctx),
            "/home/u/.cache/bashmenu|/home/u/.cache/bashmenu"
        );
        assert_eq!(
            interpolate_placeholders("{notebooks_dir}|{notebooks}", &std_ctx),
            "/home/u/.config/bashmenu/notebooks|/home/u/.config/bashmenu/notebooks"
        );
        assert_eq!(
            interpolate_placeholders("{shortcuts_file}|{shortcuts}", &std_ctx),
            "/home/u/.config/bashmenu/shortcuts.yml|/home/u/.config/bashmenu/shortcuts.yml"
        );
        assert_eq!(
            interpolate_placeholders("{bashmenu_dir}", &std_ctx),
            "{bashmenu_dir}"
        );

        // 2. --repo mode: config_dir -> {defaults_dir}, notebooks_dir -> {config_dir} ({defaults_dir})
        let mut repo_ctx = MacroContext::new(&config)
            .with_dev_dir(PathBuf::from("/repo/bashmenu-rs"))
            .with_config_dir(PathBuf::from("/home/u/.config/bashmenu"))
            .with_repo_mode(true);
        repo_ctx.home_dir = PathBuf::from("/home/u");
        assert_eq!(
            interpolate_placeholders("{dev_dir}", &repo_ctx),
            "/repo/bashmenu-rs"
        );
        assert_eq!(
            interpolate_placeholders("{defaults_dir}", &repo_ctx),
            "/repo/bashmenu-rs/defaults"
        );
        assert_eq!(
            interpolate_placeholders("{config_dir}", &repo_ctx),
            "/repo/bashmenu-rs/defaults"
        );
        assert_eq!(
            interpolate_placeholders("{scripts_dir}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/scripts"
        );
        assert_eq!(
            interpolate_placeholders("{templates_dir}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/templates"
        );
        assert_eq!(
            interpolate_placeholders("{layouts_dir}|{layouts}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/layouts|/repo/bashmenu-rs/defaults/layouts"
        );
        assert_eq!(
            interpolate_placeholders("{plugins_dir}|{plugins}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/plugins|/repo/bashmenu-rs/defaults/plugins"
        );
        assert_eq!(
            interpolate_placeholders("{imh_dir}|{imh}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/imh|/repo/bashmenu-rs/defaults/imh"
        );
        assert_eq!(
            interpolate_placeholders("{assets_dir}|{assets}", &repo_ctx),
            "/repo/bashmenu-rs/assets|/repo/bashmenu-rs/assets"
        );
        assert_eq!(
            interpolate_placeholders("{notebooks_dir}", &repo_ctx),
            "/repo/bashmenu-rs/defaults"
        );
        assert_eq!(
            interpolate_placeholders("{shortcuts_file}", &repo_ctx),
            "/repo/bashmenu-rs/defaults/shortcuts.yml"
        );
        assert_eq!(
            interpolate_placeholders("{cache_dir}", &repo_ctx),
            "/home/u/.cache/bashmenu"
        );

        // 3. --local mode: dev_dir & defaults_dir stay repo, config_dir -> custom folder
        let mut local_ctx = MacroContext::new(&config)
            .with_dev_dir(PathBuf::from("/repo/bashmenu-rs"))
            .with_config_dir(PathBuf::from("/home/u/custom/folder"))
            .with_local_mode(true);
        local_ctx.home_dir = PathBuf::from("/home/u");
        assert_eq!(
            interpolate_placeholders("{dev_dir}", &local_ctx),
            "/repo/bashmenu-rs"
        );
        assert_eq!(
            interpolate_placeholders("{defaults_dir}", &local_ctx),
            "/repo/bashmenu-rs/defaults"
        );
        assert_eq!(
            interpolate_placeholders("{config_dir}", &local_ctx),
            "/home/u/custom/folder"
        );
        assert_eq!(
            interpolate_placeholders("{scripts_dir}", &local_ctx),
            "/home/u/custom/folder/scripts"
        );
        assert_eq!(
            interpolate_placeholders("{templates_dir}", &local_ctx),
            "/home/u/custom/folder/templates"
        );
        assert_eq!(
            interpolate_placeholders("{layouts_dir}|{layouts}", &local_ctx),
            "/home/u/custom/folder/layouts|/home/u/custom/folder/layouts"
        );
        assert_eq!(
            interpolate_placeholders("{plugins_dir}|{plugins}", &local_ctx),
            "/home/u/custom/folder/plugins|/home/u/custom/folder/plugins"
        );
        assert_eq!(
            interpolate_placeholders("{imh_dir}|{imh}", &local_ctx),
            "/home/u/custom/folder/imh|/home/u/custom/folder/imh"
        );
        assert_eq!(
            interpolate_placeholders("{assets_dir}|{assets}", &local_ctx),
            "/home/u/custom/folder/assets|/home/u/custom/folder/assets"
        );
        assert_eq!(
            interpolate_placeholders("{notebooks_dir}", &local_ctx),
            "/home/u/custom/folder/notebooks"
        );
        assert_eq!(
            interpolate_placeholders("{shortcuts_file}", &local_ctx),
            "/home/u/custom/folder/shortcuts.yml"
        );
        assert_eq!(
            interpolate_placeholders("{cache_dir}", &local_ctx),
            "/home/u/.cache/bashmenu"
        );
    }

    #[test]
    fn test_toast_extraction_and_interpolation() {
        let config = BashMenuConfig {
            theme: "dracula".to_string(),
            ..Default::default()
        };
        let ctx = MacroContext::new(&config);

        let input = r#"{toast:2:"Hello, world. Using theme: {theme}"}"#;
        let (cleaned, toasts) = extract_toasts(input, &ctx);
        assert_eq!(cleaned, "");
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].timeout_secs, 2.0);
        assert_eq!(toasts[0].message, "Hello, world. Using theme: dracula");

        // Toast with surrounding command
        let input2 = r#"echo 'before' {toast:1.5:'Saved!'} && echo 'after'"#;
        let (cleaned2, toasts2) = extract_toasts(input2, &ctx);
        assert_eq!(cleaned2, "echo 'before'  && echo 'after'");
        assert_eq!(toasts2.len(), 1);
        assert_eq!(toasts2[0].timeout_secs, 1.5);
        assert_eq!(toasts2[0].message, "Saved!");

        // General interpolation strips {toast:...} so it does not leak into visible text
        assert_eq!(
            interpolate_placeholders(r#"Status: {toast:2:"popup"}Ready"#, &ctx),
            "Status: Ready"
        );
    }

    #[test]
    fn test_parse_markdown_frontmatter_with_shebang() {
        let raw = "\
#!/usr/bin/env -S bashmenu --imarkdown
---
title: Standalone Wizard
width: 90%
height: 80%
interactive: true
---
# Hello
Body text
";
        let (fm, body) = parse_markdown_frontmatter_full(raw);
        assert_eq!(fm.title.as_deref(), Some("Standalone Wizard"));
        assert_eq!(fm.width, Some(90));
        assert_eq!(fm.height, Some(80));
        assert!(fm.interactive);
        assert!(body.starts_with("# Hello"));
        assert!(!body.contains("#!/usr/bin/env"));

        // Shebang without frontmatter still strips the shebang line
        let no_fm = "#!/usr/bin/env -S bashmenu --imarkdown\n# Plain Doc\n";
        let (fm2, body2) = parse_markdown_frontmatter_full(no_fm);
        assert_eq!(fm2.title, None);
        assert_eq!(body2, "# Plain Doc\n");
    }

    #[test]
    fn test_concat_macro_basic_nested_and_with_placeholders() {
        let config = BashMenuConfig::default();
        let _mode_lock = RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut ctx = MacroContext::new(&config);
        ctx.extra_vars
            .insert("os".to_string(), "Ubuntu".to_string());

        // Basic 2-arg concat
        assert_eq!(
            interpolate_placeholders(r#"{concat: "wel": "come"}"#, &ctx),
            "welcome"
        );

        // Nested concat with live {id:...} preserved for interactive Markdown
        let nested =
            interpolate_placeholders(r#"{concat: {concat: "on a ": {id:os}}: " machine!"}"#, &ctx);
        assert_eq!(nested, "on a {id:os} machine!");

        // Then resolved via substitute_id_placeholders (even when value contains `:`)
        let vars = HashMap::from([("os".to_string(), "Ubuntu: 24.04".to_string())]);
        assert_eq!(
            crate::substitute_id_placeholders(&nested, &vars),
            "on a Ubuntu: 24.04 machine!"
        );
        // Also works directly in substitute_id_placeholders without prior interpolate_placeholders
        assert_eq!(
            crate::substitute_id_placeholders(
                r#"{concat: {concat: "on a ": {id:os}}: " machine!"}"#,
                &vars
            ),
            "on a Ubuntu: 24.04 machine!"
        );

        // Mixed with standard placeholders + quoted colons/braces + 3+ args
        assert_eq!(
            interpolate_placeholders(r#"{concat: "OS: ": {os}: " [ok]"}"#, &ctx),
            "OS: Ubuntu [ok]"
        );
        assert_eq!(
            interpolate_placeholders(r#"{concat: "a:b": "c}d"}"#, &ctx),
            "a:bc}d"
        );

        // Double-brace escaping preserves literal {concat:...}
        assert_eq!(
            interpolate_placeholders(r#"{{concat: "wel": "come"}}"#, &ctx),
            r#"{concat: "wel": "come"}"#
        );
    }

    #[test]
    fn test_conditional_text_command_exit_code_fallback() {
        let config = BashMenuConfig::default();
        let _mode_lock = RUNTIME_MODE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear_command_cache();

        let mut ctx = MacroContext::new(&config);
        ctx.allow_command_macros = true;

        // Non-boolean stdout with exit 0 -> true
        assert_eq!(
            interpolate_placeholders(
                r#"{command:printf '/usr/bin/bm':if-true-text="Yep":if-false-text="Nope"}"#,
                &ctx
            ),
            "Yep"
        );
        // Non-boolean stdout with non-zero exit -> false
        assert_eq!(
            interpolate_placeholders(
                r#"{command:printf 'not found' && exit 1:if-true-text="Yep":if-false-text="Nope"}"#,
                &ctx
            ),
            "Nope"
        );
        // Silent success (exit 0) -> true; silent failure (exit 1) -> false
        assert_eq!(
            interpolate_placeholders(
                r#"{command:test 1 -eq 1:if-true-text="OK":if-false-text="FAIL"}"#,
                &ctx
            ),
            "OK"
        );
        assert_eq!(
            interpolate_placeholders(
                r#"{command:test 1 -eq 2:if-true-text="OK":if-false-text="FAIL"}"#,
                &ctx
            ),
            "FAIL"
        );
        // Explicit boolean stdout still takes precedence over exit code 0
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo false:if-true-text="Yes":if-false-text="No"}"#,
                &ctx
            ),
            "No"
        );
        // Omitting the matching modifier preserves original stdout
        assert_eq!(
            interpolate_placeholders(
                r#"{command:printf '/usr/bin/bm':if-false-text="Missing"}"#,
                &ctx
            ),
            "/usr/bin/bm"
        );
        // Blocked when allow_command_macros is false
        ctx.allow_command_macros = false;
        let blocked = r#"{command:test 1 -eq 1:if-true-text="OK"}"#;
        assert_eq!(interpolate_placeholders(blocked, &ctx), blocked);
    }

    #[test]
    fn clock_timezone_parsing_and_validation() {
        assert_eq!(parse_fixed_tz_offset_secs("UTC"), Some(0));
        assert_eq!(parse_fixed_tz_offset_secs("GMT"), Some(0));
        assert_eq!(parse_fixed_tz_offset_secs("Z"), Some(0));
        assert_eq!(parse_fixed_tz_offset_secs("UTC+5"), Some(5 * 3600));
        assert_eq!(parse_fixed_tz_offset_secs("UTC-4"), Some(-4 * 3600));
        assert_eq!(
            parse_fixed_tz_offset_secs("UTC+05:30"),
            Some(5 * 3600 + 30 * 60)
        );
        assert_eq!(parse_fixed_tz_offset_secs("-0500"), Some(-5 * 3600));
        assert_eq!(parse_fixed_tz_offset_secs("UTC+99"), None);

        assert!(is_valid_timezone("local"));
        assert!(is_valid_timezone("auto"));
        assert!(is_valid_timezone("UTC-5"));
        assert!(!is_valid_timezone("../etc/passwd"));
        assert!(!is_valid_timezone("/etc/passwd"));
        assert!(!is_valid_timezone("Mars/Olympus_Mons"));

        let c_utc = utc_secs_to_clock(0, 0);
        assert_eq!(
            (c_utc.year, c_utc.month, c_utc.day, c_utc.hour),
            (1970, 1, 1, 0)
        );
        let c_plus = utc_secs_to_clock(0, 5 * 3600 + 30 * 60);
        assert_eq!((c_plus.hour, c_plus.minute), (5, 30));
    }

    #[test]
    fn frontmatter_parses_refresh_and_refresh_action() {
        let (fm1, body1) = parse_markdown_frontmatter_full(
            "#!/usr/bin/env -S bashmenu --imh\n---\ntitle: Dash\ninteractive: true\nrefresh: 5\nrefresh_action: \"#refresh_all\"\n---\nBody\n",
        );
        assert_eq!(fm1.refresh, Some(5));
        assert_eq!(fm1.refresh_action.as_deref(), Some("refresh_all"));
        assert_eq!(body1, "Body\n");

        let (fm2, _) = parse_markdown_frontmatter_full("---\nrefresh: \"10s\"\n---\nBody\n");
        assert_eq!(fm2.refresh, Some(10));
        assert_eq!(fm2.refresh_action, None);

        let (fm3, _) = parse_markdown_frontmatter_full("---\nrefresh: 0\n---\nBody\n");
        assert_eq!(fm3.refresh, None);

        let (fm4, _) = parse_markdown_frontmatter_full("---\nrefresh: false\n---\nBody\n");
        assert_eq!(fm4.refresh, None);

        let (fm5, _) = parse_markdown_frontmatter_full("---\nrefresh: \"5ss\"\n---\nBody\n");
        assert_eq!(fm5.refresh, None);
    }

    #[test]
    fn resolve_frontmatter_exposes_all_keys_and_honors_caller_overrides() {
        let cfg = crate::BashMenuConfig::default();
        let ctx = MacroContext::new(&cfg);

        // 1. All 6 top-level frontmatter keys are automatically exposed as `{var:...}`
        let raw = r#"---
title: "Rollout Monitor ({var:refresh}s)"
width: 78%
height: 85%
interactive: true
refresh: 30
refresh_action: refresh_actions
---
# {var:title}
Size: {var:width}x{var:height} | Interactive: {var:interactive} | Refresh: {var:refresh}s ({var:refresh_action})
"#;
        let (mut fm, body) = parse_markdown_frontmatter_full(raw);
        let empty = std::collections::BTreeMap::new();
        let doc_vars = resolve_frontmatter_and_vars(&mut fm, body, &empty, &ctx);
        assert_eq!(fm.title.as_deref(), Some("Rollout Monitor (30s)"));
        assert_eq!(fm.width, Some(78));
        assert_eq!(fm.height, Some(85));
        assert!(fm.interactive);
        assert_eq!(fm.refresh, Some(30));
        assert_eq!(fm.refresh_action.as_deref(), Some("refresh_actions"));
        assert_eq!(
            doc_vars.get("title").map(String::as_str),
            Some("Rollout Monitor (30s)")
        );
        assert_eq!(doc_vars.get("width").map(String::as_str), Some("78"));
        assert_eq!(doc_vars.get("height").map(String::as_str), Some("85"));
        assert_eq!(
            doc_vars.get("interactive").map(String::as_str),
            Some("true")
        );
        assert_eq!(doc_vars.get("refresh").map(String::as_str), Some("30"));
        assert_eq!(
            doc_vars.get("refresh_action").map(String::as_str),
            Some("refresh_actions")
        );

        let rendered = interpolate_placeholders_with_doc_vars(body, &ctx, &doc_vars);
        assert!(rendered.contains("# Rollout Monitor (30s)"));
        assert!(
            rendered.contains("Size: 78x85 | Interactive: true | Refresh: 30s (refresh_actions)")
        );

        // 2. Caller `--var` overrides update both `fm` and `doc_vars`, while `interactive`
        //    remains read-only and caller `title` is never macro-expanded.
        let raw_static = r#"---
title: "Original"
width: 70%
height: 80%
interactive: false
refresh: 30
refresh_action: old_action
---
Body: {var:title} | {var:width}x{var:height} | {var:refresh}s | {var:refresh_action} | {var:interactive}
"#;
        let (mut fm2, body2) = parse_markdown_frontmatter_full(raw_static);
        let mut caller = std::collections::BTreeMap::new();
        caller.insert(
            "title".to_string(),
            "Custom {command:echo PWNED}".to_string(),
        );
        caller.insert("width".to_string(), "95%".to_string());
        caller.insert("height".to_string(), "90".to_string());
        caller.insert("refresh".to_string(), "10s".to_string());
        caller.insert("refresh-action".to_string(), "#new_action".to_string());
        caller.insert("interactive".to_string(), "true".to_string());

        let doc_vars2 = resolve_frontmatter_and_vars(&mut fm2, body2, &caller, &ctx);
        assert_eq!(fm2.title.as_deref(), Some("Custom {command:echo PWNED}"));
        assert_eq!(fm2.width, Some(95));
        assert_eq!(fm2.height, Some(90));
        assert_eq!(fm2.refresh, Some(10));
        assert_eq!(fm2.refresh_action.as_deref(), Some("new_action"));
        assert!(!fm2.interactive, "caller must not flip interactive to true");
        assert_eq!(
            doc_vars2.get("interactive").map(String::as_str),
            Some("false")
        );
        assert_eq!(doc_vars2.get("refresh").map(String::as_str), Some("10"));
        assert_eq!(doc_vars2.get("width").map(String::as_str), Some("95"));

        // 3. `--var refresh=0` disables auto-refresh and exposes `"0"`; invalid values preserve existing `fm.refresh`.
        let (mut fm3, body3) =
            parse_markdown_frontmatter_full("---\nrefresh: 30\n---\n{var:refresh}\n");
        let mut disable = std::collections::BTreeMap::new();
        disable.insert("refresh".to_string(), "0".to_string());
        let doc_vars3 = resolve_frontmatter_and_vars(&mut fm3, body3, &disable, &ctx);
        assert_eq!(fm3.refresh, None);
        assert_eq!(doc_vars3.get("refresh").map(String::as_str), Some("0"));

        let (mut fm4, body4) =
            parse_markdown_frontmatter_full("---\nrefresh: 30\n---\n{var:refresh}\n");
        let mut bogus = std::collections::BTreeMap::new();
        bogus.insert("refresh".to_string(), "banana".to_string());
        let doc_vars4 = resolve_frontmatter_and_vars(&mut fm4, body4, &bogus, &ctx);
        assert_eq!(fm4.refresh, Some(30));
        assert_eq!(doc_vars4.get("refresh").map(String::as_str), Some("30"));
    }

    #[test]
    fn test_datetime_picker_macros_extract_and_substitute() {
        let s1 = extract_datetime_picker_spec("echo {date_picker:mon}").unwrap();
        assert_eq!(s1.kind, DateTimePickerKind::Date);
        assert!(s1.monday_first);
        assert!(s1.show_adjacent_days);
        assert!(!s1.use_24h);

        let s1_noadj = extract_datetime_picker_spec("echo {date_picker:NO-ADJACENT}").unwrap();
        assert_eq!(s1_noadj.kind, DateTimePickerKind::Date);
        assert!(!s1_noadj.show_adjacent_days);

        let s1_noadj2 = extract_datetime_picker_spec("echo {date_picker:noadj}").unwrap();
        assert!(!s1_noadj2.show_adjacent_days);

        let s1_adj =
            extract_datetime_picker_spec("echo {datetime_picker:no-adj:adjacent}").unwrap();
        assert_eq!(s1_adj.kind, DateTimePickerKind::DateTime);
        assert!(s1_adj.show_adjacent_days);

        assert_eq!(
            apply_datetime_picker_macros(
                "echo {date_picker:no-adjacent}",
                DateTimePickerKind::Date,
                "2026-12-28"
            ),
            "echo '2026-12-28'"
        );

        let s2 = extract_datetime_picker_spec("echo {time_picker:24h:seconds}").unwrap();
        assert_eq!(s2.kind, DateTimePickerKind::Time);
        assert!(s2.use_24h);
        assert!(s2.show_seconds);

        let s3 = extract_datetime_picker_spec("echo {datetime_picker:raw}").unwrap();
        assert_eq!(s3.kind, DateTimePickerKind::DateTime);
        assert!(s3.is_raw);
        assert!(!s3.use_24h);

        // Shell-quoted by default (protects space in "01:30 PM"), unquoted with :raw
        assert_eq!(
            apply_datetime_picker_macros(
                "at {time_picker} && echo {date_picker}",
                DateTimePickerKind::Time,
                "01:30 PM"
            ),
            "at '01:30 PM' && echo {date_picker}"
        );
        assert_eq!(
            apply_datetime_picker_macros(
                "echo {datetime_picker:raw}",
                DateTimePickerKind::DateTime,
                "2026-12-28 01:30 PM"
            ),
            "echo 2026-12-28 01:30 PM"
        );

        // Escaped double braces must be ignored as literal text
        assert_eq!(extract_datetime_picker_spec("echo {{date_picker}}"), None);
        assert_eq!(
            apply_datetime_picker_macros(
                "echo {{date_picker}} {date_picker}",
                DateTimePickerKind::Date,
                "2026-12-28"
            ),
            "echo {{date_picker}} '2026-12-28'"
        );
    }
}
