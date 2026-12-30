//! Plugin execution engine, background caching, and table/list layout formatter.
//!
//! # Overview
//! The BashMenu plugin subsystem allows dynamic output from external scripts and shell commands
//! (e.g. system load, weather forecasts, memory usage, git status) to be embedded directly into
//! the main menu interface above the bottom status gutter.
//!
//! # Architecture & Non-Blocking Design
//! - Thread-Safe Asynchronous Fetching: `trigger_refresh()` runs external commands in detached
//!   background worker threads with a 5-second execution timeout. The main TUI event loop is never blocked.
//! - Non-Blocking Notifications: On output arrival, an `mpsc::Sender<()>` channel signals the TUI
//!   event loop to trigger an immediate frame redraw without polling.
//! - Caching: Outputs are cached with timestamps in an `Arc<RwLock<HashMap<String, PluginCacheEntry>>>`.
//! - Output Sanitization: Strips ANSI escape sequences, null bytes, and normalizes tabs to 4 spaces.
//! - Multi-Column Table Layout: Supports tabular (2-col, 4-col) or list layouts, column span rules,
//!   and automated visual width clamping.
//! - Menu Priority Invariant: When the terminal viewport height is constrained, plugin rows are
//!   automatically truncated or dropped first so menu navigation options remain 100% visible.

use crate::config::BashMenuConfig;
use crate::macro_engine::{interpolate_placeholders, MacroContext};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

/// Default sleep interval for plugin refresh (300 seconds).
fn default_sleep() -> u64 {
    300
}

/// Plugin script invocation discovered from an HTML plugin fragment (`<object type="plugin" />`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlPluginCommand {
    /// Raw script command inside `{plugin:...}` (also used as the cache key).
    pub script: String,
    /// Refresh interval in seconds (from `refresh="..."` or theme override; defaults to 300).
    pub refresh_secs: u64,
    /// Canonical directory of the resolved plugin bundle (used to expand `{plugin_dir}` safely).
    pub plugin_dir: Option<PathBuf>,
    /// Resolved `data-*` plugin variables (`theme override > <object> > <div>`),
    /// keyed by lowercase variable name without the `data-` prefix (e.g. `"limit"` -> `"4"`).
    pub vars: BTreeMap<String, String>,
}

/// Definition of an individual plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginDef {
    /// Command or script to execute
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,

    /// Refresh interval in seconds (0 = run on every cycle)
    #[serde(default = "default_sleep")]
    pub sleep: u64,

    /// Text or `{divider}` prepended before plugin lines
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pretext: Option<String>,

    /// Text or `{divider}` appended after plugin lines
    #[serde(skip_serializing_if = "Option::is_none")]
    pub posttext: Option<String>,

    /// Whether this plugin spans the full row in a table layout
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standalone: Option<bool>,

    /// Column span specification (e.g. "full", 1, 2)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<serde_json::Value>,
}

impl Default for PluginDef {
    /// Creates a default plugin definition with 300-second sleep interval.
    fn default() -> Self {
        Self {
            script: None,
            sleep: default_sleep(),
            pretext: None,
            posttext: None,
            standalone: None,
            span: None,
        }
    }
}

/// Layout configuration for the plugins section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginLayout {
    /// Layout type: "table" or "list"
    pub layout_type: String,
    /// Width specification (e.g. "100%")
    pub width: String,
    /// Maximum entries/columns per row in a table layout
    pub entries: usize,
    /// Optional table headers
    pub headers: Vec<String>,
    /// Divider configuration: "true", "screen", "window", etc.
    pub divider: Option<String>,
}

impl Default for PluginLayout {
    /// Creates a default plugin layout configured for 2-entry list mode.
    fn default() -> Self {
        Self {
            layout_type: "list".to_string(),
            width: "100%".to_string(),
            entries: 2,
            headers: Vec::new(),
            divider: None,
        }
    }
}

/// Normalized plugin configuration extracted from `settings.plugins`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PluginConfig {
    /// Active layout mode (table, list, multi-column)
    pub layout: PluginLayout,
    /// Mapping of plugin names to their definition blocks
    pub plugins: HashMap<String, PluginDef>,
    /// Order of plugin names as defined in configuration
    pub order: Vec<String>,
}

/// Cache entry for a plugin's stdout lines.
#[derive(Debug, Clone)]
pub struct PluginCacheEntry {
    /// Timestamp when this plugin output was fetched
    pub fetched_at: Instant,
    /// Sanitized stdout lines returned by the plugin script
    pub lines: Vec<String>,
    /// Resolved `data-*` variables used when this entry was fetched (for immediate invalidation on change)
    pub vars: BTreeMap<String, String>,
}

/// A formatted display row ready for TUI rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDisplayRow {
    /// Formatted row text with column spacing
    pub text: String,
    /// Whether this row represents a visual horizontal divider line
    pub is_divider: bool,
}

/// Thread-safe plugin execution engine and background runner.
#[derive(Clone)]
pub struct PluginEngine {
    /// In-memory cache of sanitized stdout output lines per plugin
    cache: Arc<RwLock<HashMap<String, PluginCacheEntry>>>,
    /// Set of plugin names currently executing in background worker threads
    in_flight: Arc<Mutex<HashSet<String>>>,
    /// Optional MPSC sender notifying UI when new plugin output arrives
    update_sender: Option<mpsc::Sender<String>>,
}

impl Default for PluginEngine {
    /// Creates a new default plugin engine instance.
    fn default() -> Self {
        Self::new()
    }
}

impl PluginEngine {
    /// Create a new plugin engine.
    pub fn new() -> Self {
        Self {
            cache: Arc::new(RwLock::new(HashMap::new())),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            update_sender: None,
        }
    }

    /// Attach an MPSC notification sender that receives plugin names when updated.
    pub fn with_sender(mut self, sender: mpsc::Sender<String>) -> Self {
        self.update_sender = Some(sender);
        self
    }

    /// Clear all cached outputs.
    pub fn clear_cache(&self) {
        if let Ok(mut c) = self.cache.write() {
            c.clear();
        }
    }

    /// Retrieve cached output lines for a plugin if available.
    pub fn get_cached(&self, name: &str) -> Option<Vec<String>> {
        self.cache.read().ok()?.get(name).map(|e| e.lines.clone())
    }

    /// Manually store cache lines for testing or initial state.
    pub fn set_cached(&self, name: &str, lines: Vec<String>) {
        if let Ok(mut c) = self.cache.write() {
            c.insert(
                name.to_string(),
                PluginCacheEntry {
                    fetched_at: Instant::now(),
                    lines,
                    vars: BTreeMap::new(),
                },
            );
        }
    }

    /// Check if a plugin is currently executing in a background thread.
    pub fn is_in_flight(&self, name: &str) -> bool {
        self.in_flight
            .lock()
            .map(|set| set.contains(name))
            .unwrap_or(false)
    }

    /// Returns `true` if any plugin command is currently executing in the background.
    pub fn has_any_in_flight(&self) -> bool {
        self.in_flight
            .lock()
            .map(|set| !set.is_empty())
            .unwrap_or(false)
    }

    /// Returns a snapshot of all plugin keys currently executing in the background.
    pub fn in_flight_keys(&self) -> HashSet<String> {
        self.in_flight
            .lock()
            .map(|set| set.clone())
            .unwrap_or_default()
    }

    /// Parse `settings.plugins` from `BashMenuConfig` into structured `PluginConfig`.
    pub fn parse_plugins(config: &BashMenuConfig) -> PluginConfig {
        let mut result = PluginConfig::default();
        let plugins_val = match &config.settings.plugins {
            Some(val) => val,
            None => return result,
        };

        let map = match plugins_val.as_object() {
            Some(m) => m,
            None => return result,
        };

        // Extract layout fields if present
        if let Some(t) = map.get("type") {
            if let Some(s) = t.as_str() {
                result.layout.layout_type = s.to_string();
            }
        }
        if let Some(w) = map.get("width") {
            if let Some(s) = w.as_str() {
                result.layout.width = s.to_string();
            }
        }
        if let Some(e) = map.get("entries") {
            if let Some(n) = e.as_u64() {
                result.layout.entries = n.max(1) as usize;
            }
        } else if let Some(e) = map.get("columns") {
            if let Some(n) = e.as_u64() {
                result.layout.entries = n.max(1) as usize;
            }
        }
        if let Some(d) = map.get("divider") {
            if let Some(b) = d.as_bool() {
                if b {
                    result.layout.divider = Some("true".to_string());
                }
            } else if let Some(s) = d.as_str() {
                result.layout.divider = Some(s.to_string());
            }
        }
        if let Some(h) = map.get("headers") {
            if let Some(seq) = h.as_array() {
                result.layout.headers = seq
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }

        // Check if layout was defined as nested dictionary `layout: { ... }`
        if let Some(nested_layout) = map.get("layout") {
            if let Some(nl_map) = nested_layout.as_object() {
                if let Some(t) = nl_map.get("type") {
                    if let Some(s) = t.as_str() {
                        result.layout.layout_type = s.to_string();
                    }
                }
                if let Some(w) = nl_map.get("width") {
                    if let Some(s) = w.as_str() {
                        result.layout.width = s.to_string();
                    }
                }
                if let Some(e) = nl_map.get("entries") {
                    if let Some(n) = e.as_u64() {
                        result.layout.entries = n.max(1) as usize;
                    }
                }
                if let Some(d) = nl_map.get("divider") {
                    if let Some(b) = d.as_bool() {
                        if b {
                            result.layout.divider = Some("true".to_string());
                        }
                    } else if let Some(s) = d.as_str() {
                        result.layout.divider = Some(s.to_string());
                    }
                }
                if let Some(h) = nl_map.get("headers") {
                    if let Some(seq) = h.as_array() {
                        result.layout.headers = seq
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                    }
                }
            }
        }

        // Iterate through entries and extract plugins
        let reserved_keys = [
            "type",
            "width",
            "entries",
            "columns",
            "headers",
            "divider",
            "top_divider",
            "pretext",
            "posttext",
            "layout",
            "_layout",
            "rows",
        ];

        for (k, v) in map {
            let key_str = k.as_str();
            if reserved_keys.contains(&key_str) {
                continue;
            }
            if let Ok(plugin_def) = serde_json::from_value::<PluginDef>(v.clone()) {
                result.order.push(key_str.to_string());
                result.plugins.insert(key_str.to_string(), plugin_def);
            }
        }

        result
    }

    /// Sanitize raw subprocess output lines:
    /// - Strips null bytes `\x00`
    /// - Expands tabs `\t` to 4 spaces
    /// - Removes variation selectors `\u{fe0f}` and `\u{fe0e}`
    /// - Strips trailing carriage returns
    pub fn sanitize_lines(raw: &str) -> Vec<String> {
        raw.lines()
            .map(|l| {
                l.replace('\0', "")
                    .replace('\t', "    ")
                    .replace(['\u{fe0f}', '\u{fe0e}'], "")
                    .trim_end_matches('\r')
                    .to_string()
            })
            .filter(|l| !l.trim().is_empty())
            .collect()
    }

    /// Synchronously execute a script with a 5-second timeout and return sanitized lines.
    pub fn fetch_plugin_sync(
        script_cmd: &str,
        scripts_dir: Option<&Path>,
        avail_cols: usize,
    ) -> Vec<String> {
        Self::fetch_plugin_sync_with_vars(script_cmd, scripts_dir, avail_cols, &BTreeMap::new())
    }

    /// Exports resolved `data-*` plugin variables as `BASHMENU_PLUGIN_<UPPER_SNAKE>` env vars.
    fn apply_plugin_var_envs(cmd: &mut Command, vars: &BTreeMap<String, String>) {
        for (raw_key, val) in vars {
            let env_suffix: String = raw_key
                .trim()
                .chars()
                .map(|c| {
                    if c == '-' {
                        '_'
                    } else {
                        c.to_ascii_uppercase()
                    }
                })
                .collect();
            if !env_suffix.is_empty()
                && env_suffix
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                cmd.env(format!("BASHMENU_PLUGIN_{env_suffix}"), val);
            }
        }
    }

    /// Synchronously execute a script with optional `BASHMENU_PLUGIN_*` environment variables.
    fn fetch_plugin_sync_with_vars(
        script_cmd: &str,
        scripts_dir: Option<&Path>,
        avail_cols: usize,
        vars: &BTreeMap<String, String>,
    ) -> Vec<String> {
        let trimmed = script_cmd.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // Check if script is an existing file or relative to scripts_dir
        let script_path = PathBuf::from(trimmed);
        let exec_path = if script_path.is_file() {
            Some(script_path)
        } else if let Some(dir) = scripts_dir {
            let candidate = dir.join(trimmed);
            if candidate.is_file() {
                Some(candidate)
            } else {
                None
            }
        } else {
            None
        };

        let mut cmd = if let Some(file) = exec_path {
            let mut c = Command::new(file);
            c.env("COLUMNS", avail_cols.to_string());
            c
        } else {
            let mut c = Command::new("bash");
            c.arg("-c").arg(trimmed);
            c.env("COLUMNS", avail_cols.to_string());
            c
        };
        Self::apply_plugin_var_envs(&mut cmd, vars);

        Self::run_plugin_command(cmd)
    }

    fn run_plugin_command(mut cmd: Command) -> Vec<String> {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(_) => return Vec::new(),
        };

        // Run process wait in a background thread with 5-second timeout
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = child.wait_with_output();
            let _ = tx.send(res);
        });

        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(output)) if output.status.success() => {
                let stdout_str = String::from_utf8_lossy(&output.stdout);
                Self::sanitize_lines(&stdout_str)
            }
            _ => Vec::new(),
        }
    }

    /// Strips a leading `{plugin_dir}` or `{plugin_dir:<name>}` token if followed by `/`.
    fn strip_leading_plugin_dir_prefix(s: &str) -> Option<&str> {
        if let Some(rest) = s.strip_prefix("{plugin_dir}/") {
            return Some(rest);
        }
        if let Some(after_open) = s.strip_prefix("{plugin_dir:") {
            if let Some(close) = after_open.find('}') {
                let tail = &after_open[close + 1..];
                if let Some(rest) = tail.strip_prefix('/') {
                    return Some(rest);
                }
            }
        }
        None
    }

    /// Replaces all `{plugin_dir}` and `{plugin_dir:<name>}` tokens in `input` with `replacement`.
    fn replace_plugin_dir_tokens(input: &str, replacement: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut rest = input;
        while let Some(idx) = rest.find("{plugin_dir") {
            out.push_str(&rest[..idx]);
            let after = &rest[idx + "{plugin_dir".len()..];
            if let Some(tail) = after.strip_prefix('}') {
                out.push_str(replacement);
                rest = tail;
            } else if let Some(after_colon) = after.strip_prefix(':') {
                if let Some(close) = after_colon.find('}') {
                    out.push_str(replacement);
                    rest = &after_colon[close + 1..];
                } else {
                    out.push_str("{plugin_dir");
                    rest = after;
                }
            } else {
                out.push_str("{plugin_dir");
                rest = after;
            }
        }
        out.push_str(rest);
        out
    }

    /// Replaces `{var:<name>}` placeholders in `input` with POSIX shell-quoted values
    /// from `vars` (defaulting to `''` when unset), preventing shell injection.
    fn replace_var_tokens(input: &str, vars: &BTreeMap<String, String>) -> String {
        let mut out = String::with_capacity(input.len());
        let mut rest = input;
        while let Some(idx) = rest.find("{var:") {
            out.push_str(&rest[..idx]);
            let after = &rest[idx + "{var:".len()..];
            if let Some(close) = after.find('}') {
                let key = after[..close].trim().to_ascii_lowercase();
                let val = vars.get(&key).map(String::as_str).unwrap_or("");
                out.push_str(&crate::macro_engine::posix_shell_quote(val));
                rest = &after[close + 1..];
            } else {
                out.push_str("{var:");
                rest = after;
            }
        }
        out.push_str(rest);
        out
    }

    /// Resolves an HTML `{plugin:...}` command safely against `plugin_dir`, `ctx`, and `vars`
    /// without exposing raw unquoted `plugin_dir` paths or variable values to shell expansion.
    fn resolve_html_plugin_exec(
        raw_script: &str,
        plugin_dir: Option<&Path>,
        ctx: &MacroContext,
        vars: &BTreeMap<String, String>,
    ) -> (Option<PathBuf>, String) {
        let trimmed = raw_script.trim();
        if let Some(dir) = plugin_dir {
            let quoted_dir = crate::macro_engine::posix_shell_quote(&dir.to_string_lossy());
            if let Some(after_slash) = Self::strip_leading_plugin_dir_prefix(trimmed) {
                let (rel_exe, rest_args) = match after_slash.find(char::is_whitespace) {
                    Some(ws) => (&after_slash[..ws], after_slash[ws..].trim_start()),
                    None => (after_slash, ""),
                };
                if !rel_exe.is_empty() {
                    let exe_path = dir.join(rel_exe);
                    if rest_args.is_empty() {
                        if exe_path.is_file() {
                            return (Some(exe_path), String::new());
                        }
                        let quoted_exe =
                            crate::macro_engine::posix_shell_quote(&exe_path.to_string_lossy());
                        return (None, quoted_exe);
                    }
                    let interpolated_args = interpolate_placeholders(rest_args, ctx);
                    let expanded_args =
                        Self::replace_plugin_dir_tokens(&interpolated_args, &quoted_dir);
                    let var_expanded_args = Self::replace_var_tokens(&expanded_args, vars);
                    let quoted_exe =
                        crate::macro_engine::posix_shell_quote(&exe_path.to_string_lossy());
                    return (None, format!("{quoted_exe} {var_expanded_args}"));
                }
            }
            let interpolated = interpolate_placeholders(trimmed, ctx);
            let expanded = Self::replace_plugin_dir_tokens(&interpolated, &quoted_dir);
            return (None, Self::replace_var_tokens(&expanded, vars));
        }
        let interpolated = interpolate_placeholders(trimmed, ctx);
        (None, Self::replace_var_tokens(&interpolated, vars))
    }

    /// Trigger background update for plugins configured in `BashMenuConfig`.
    ///
    /// If `force` is true or if elapsed time > `plugin.sleep`, a background
    /// thread is spawned to run the command and update cache.
    pub fn trigger_refresh(&self, config: &BashMenuConfig, force: bool) {
        let ctx = MacroContext::new(config);
        self.trigger_refresh_with_ctx(config, &ctx, force);
    }

    /// Trigger background update for plugins using an explicit [`MacroContext`]
    /// so `--repo` and `--local` modes resolve `{config_dir}/scripts` accurately.
    pub fn trigger_refresh_with_ctx(
        &self,
        config: &BashMenuConfig,
        ctx: &MacroContext,
        force: bool,
    ) {
        let parsed = Self::parse_plugins(config);
        let now = Instant::now();
        let scripts_dir_str = config
            .settings
            .scripts_dir
            .as_deref()
            .unwrap_or("{config_dir}/scripts");
        let expanded_scripts_dir = interpolate_placeholders(scripts_dir_str, ctx);
        let scripts_dir = PathBuf::from(expanded_scripts_dir);

        for (name, plugin) in parsed.plugins {
            let script_raw = match &plugin.script {
                Some(s) if !s.trim().is_empty() => s,
                _ => continue,
            };

            let script_cmd = interpolate_placeholders(script_raw, ctx);

            // Check cache validity
            let needs_fetch = if force {
                true
            } else if let Ok(c) = self.cache.read() {
                if let Some(entry) = c.get(&name) {
                    if plugin.sleep == 0 {
                        true
                    } else {
                        now.duration_since(entry.fetched_at).as_secs() >= plugin.sleep
                    }
                } else {
                    true
                }
            } else {
                true
            };

            if !needs_fetch {
                continue;
            }

            // Check if already in flight
            {
                let mut flight = match self.in_flight.lock() {
                    Ok(f) => f,
                    Err(_) => continue,
                };
                if flight.contains(&name) {
                    continue;
                }
                flight.insert(name.clone());
            }

            // Spawn background fetch thread
            let engine_cache = Arc::clone(&self.cache);
            let engine_flight = Arc::clone(&self.in_flight);
            let name_clone = name.clone();
            let scripts_dir_clone = scripts_dir.clone();
            let sender_clone = self.update_sender.clone();

            std::thread::spawn(move || {
                let lines = Self::fetch_plugin_sync(&script_cmd, Some(&scripts_dir_clone), 74);

                if let Ok(mut c) = engine_cache.write() {
                    c.insert(
                        name_clone.clone(),
                        PluginCacheEntry {
                            fetched_at: Instant::now(),
                            lines,
                            vars: BTreeMap::new(),
                        },
                    );
                }

                if let Ok(mut flight) = engine_flight.lock() {
                    flight.remove(&name_clone);
                }

                if let Some(tx) = sender_clone {
                    let _ = tx.send(name_clone);
                }
            });
        }
    }

    /// Trigger background updates for `{plugin:...}` commands discovered in HTML plugin fragments.
    ///
    /// Uses each command's raw `script` string as the cache key so rendered HTML nodes
    /// can look up cached lines directly via [`Self::get_cached_lines`] or [`Self::cached_snapshot`].
    pub fn trigger_html_plugins(
        &self,
        config: &BashMenuConfig,
        ctx: &MacroContext,
        commands: &[HtmlPluginCommand],
        force: bool,
    ) {
        let now = Instant::now();
        let scripts_dir_str = config
            .settings
            .scripts_dir
            .as_deref()
            .unwrap_or("{config_dir}/scripts");
        let expanded_scripts_dir = interpolate_placeholders(scripts_dir_str, ctx);
        let scripts_dir = PathBuf::from(expanded_scripts_dir);

        for cmd in commands {
            let key = cmd.script.trim();
            if key.is_empty() {
                continue;
            }
            let (direct_file, script_cmd) =
                Self::resolve_html_plugin_exec(key, cmd.plugin_dir.as_deref(), ctx, &cmd.vars);

            let needs_fetch = if force {
                true
            } else if let Ok(c) = self.cache.read() {
                if let Some(entry) = c.get(key) {
                    if entry.vars != cmd.vars || cmd.refresh_secs == 0 {
                        true
                    } else {
                        now.duration_since(entry.fetched_at).as_secs() >= cmd.refresh_secs
                    }
                } else {
                    true
                }
            } else {
                true
            };

            if !needs_fetch {
                continue;
            }

            {
                let mut flight = match self.in_flight.lock() {
                    Ok(f) => f,
                    Err(_) => continue,
                };
                if flight.contains(key) {
                    continue;
                }
                flight.insert(key.to_string());
            }

            let engine_cache = Arc::clone(&self.cache);
            let engine_flight = Arc::clone(&self.in_flight);
            let key_clone = key.to_string();
            let scripts_dir_clone = scripts_dir.clone();
            let sender_clone = self.update_sender.clone();
            let vars_clone = cmd.vars.clone();

            std::thread::spawn(move || {
                let lines = if let Some(exe_path) = direct_file {
                    let mut c = Command::new(exe_path);
                    c.env("COLUMNS", "120");
                    Self::apply_plugin_var_envs(&mut c, &vars_clone);
                    Self::run_plugin_command(c)
                } else {
                    Self::fetch_plugin_sync_with_vars(
                        &script_cmd,
                        Some(&scripts_dir_clone),
                        120,
                        &vars_clone,
                    )
                };

                if let Ok(mut c) = engine_cache.write() {
                    c.insert(
                        key_clone.clone(),
                        PluginCacheEntry {
                            fetched_at: Instant::now(),
                            lines,
                            vars: vars_clone,
                        },
                    );
                }

                if let Ok(mut flight) = engine_flight.lock() {
                    flight.remove(&key_clone);
                }

                if let Some(tx) = sender_clone {
                    let _ = tx.send(key_clone);
                }
            });
        }
    }

    /// Returns a snapshot of all cached plugin output lines keyed by script/plugin key.
    pub fn cached_snapshot(&self) -> HashMap<String, Vec<String>> {
        if let Ok(c) = self.cache.read() {
            c.iter()
                .map(|(k, v)| (k.clone(), v.lines.clone()))
                .collect()
        } else {
            HashMap::new()
        }
    }

    /// Returns cached output lines for a single plugin key, if available.
    pub fn get_cached_lines(&self, key: &str) -> Option<Vec<String>> {
        self.cache
            .read()
            .ok()
            .and_then(|c| c.get(key.trim()).map(|e| e.lines.clone()))
    }

    /// Format display rows for active plugins adhering to layout constraints,
    /// standalone flags, table columns, and dividers.
    ///
    /// Clamps output to at most 10 lines.
    pub fn format_display_rows(
        &self,
        config: &BashMenuConfig,
        avail_w: usize,
        divider_char: char,
    ) -> Vec<PluginDisplayRow> {
        let parsed = Self::parse_plugins(config);
        let mut rows: Vec<PluginDisplayRow> = Vec::new();

        if parsed.plugins.is_empty() {
            return rows;
        }

        let ctx = MacroContext::new(config);

        // Top divider if configured
        if parsed.layout.divider.is_some() {
            rows.push(PluginDisplayRow {
                text: divider_char.to_string().repeat(avail_w),
                is_divider: true,
            });
        }

        let is_table = parsed.layout.layout_type == "table";

        if is_table {
            // Group plugins into rows according to `entries` and `standalone` flags
            let max_cols = parsed.layout.entries.max(1);
            let mut grouped_rows: Vec<Vec<String>> = Vec::new();
            let mut current_row: Vec<String> = Vec::new();

            for name in &parsed.order {
                let plugin = match parsed.plugins.get(name) {
                    Some(p) => p,
                    None => continue,
                };

                let is_standalone = plugin.standalone.unwrap_or(false)
                    || match &plugin.span {
                        Some(serde_json::Value::String(s)) => s == "full",
                        Some(serde_json::Value::Number(n)) => n.as_u64() == Some(1),
                        _ => false,
                    };

                if is_standalone {
                    if !current_row.is_empty() {
                        grouped_rows.push(current_row);
                        current_row = Vec::new();
                    }
                    grouped_rows.push(vec![name.clone()]);
                } else {
                    current_row.push(name.clone());
                    if current_row.len() >= max_cols {
                        grouped_rows.push(current_row);
                        current_row = Vec::new();
                    }
                }
            }
            if !current_row.is_empty() {
                grouped_rows.push(current_row);
            }

            // Render each grouped row
            for group in grouped_rows {
                if rows.len() >= 10 {
                    break;
                }

                if group.len() == 1 {
                    let name = &group[0];
                    let plugin = match parsed.plugins.get(name) {
                        Some(p) => p,
                        None => continue,
                    };
                    let is_standalone = plugin.standalone.unwrap_or(false);

                    if is_standalone {
                        let cached_lines = self.get_cached(name).unwrap_or_default();
                        let mut full_lines = Vec::new();
                        if let Some(pre) = &plugin.pretext {
                            full_lines.push(pre.clone());
                        }
                        full_lines.extend(cached_lines);
                        if let Some(post) = &plugin.posttext {
                            full_lines.push(post.clone());
                        }

                        for line in full_lines {
                            if rows.len() >= 10 {
                                break;
                            }
                            let is_div = line.contains("{divider}");
                            let text = if is_div {
                                divider_char.to_string().repeat(avail_w)
                            } else {
                                interpolate_placeholders(&line, &ctx)
                            };
                            rows.push(PluginDisplayRow {
                                text,
                                is_divider: is_div,
                            });
                        }
                        continue;
                    }
                }

                // Multi-column row: get lines for each cell in group
                let num_cols = group.len();
                let spacing = 2; // two spaces between columns
                let total_spacing = spacing * (num_cols - 1);
                let col_w = if avail_w > total_spacing {
                    (avail_w - total_spacing) / num_cols
                } else {
                    avail_w / num_cols
                };

                let mut col_lines: Vec<Vec<String>> = Vec::new();
                let mut max_cell_lines = 0;

                for name in &group {
                    let plugin = parsed.plugins.get(name);
                    let cached = self.get_cached(name).unwrap_or_default();
                    let mut cell = Vec::new();
                    if let Some(p) = plugin {
                        if let Some(pre) = &p.pretext {
                            cell.push(pre.clone());
                        }
                        cell.extend(cached);
                        if let Some(post) = &p.posttext {
                            cell.push(post.clone());
                        }
                    } else {
                        cell.extend(cached);
                    }
                    if cell.len() > max_cell_lines {
                        max_cell_lines = cell.len();
                    }
                    col_lines.push(cell);
                }

                if max_cell_lines == 0 {
                    continue;
                }

                // Render each line of the multi-column row
                for line_idx in 0..max_cell_lines {
                    if rows.len() >= 10 {
                        break;
                    }

                    let mut row_str = String::new();
                    for (c_idx, cell) in col_lines.iter().enumerate() {
                        if c_idx > 0 {
                            row_str.push_str("  ");
                        }
                        let raw = cell.get(line_idx).map(|s| s.as_str()).unwrap_or("");
                        let interpolated = interpolate_placeholders(raw, &ctx);
                        let w = UnicodeWidthStr::width(interpolated.as_str());

                        if w > col_w {
                            // Truncate to col_w
                            let mut truncated = String::new();
                            let mut cur_w = 0;
                            for ch in interpolated.chars() {
                                let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
                                if cur_w + cw > col_w {
                                    break;
                                }
                                truncated.push(ch);
                                cur_w += cw;
                            }
                            row_str.push_str(&truncated);
                            if cur_w < col_w {
                                row_str.push_str(&" ".repeat(col_w - cur_w));
                            }
                        } else {
                            row_str.push_str(&interpolated);
                            row_str.push_str(&" ".repeat(col_w - w));
                        }
                    }

                    rows.push(PluginDisplayRow {
                        text: row_str,
                        is_divider: false,
                    });
                }
            }
        } else {
            // Sequential list layout
            for name in &parsed.order {
                if rows.len() >= 10 {
                    break;
                }
                let plugin = match parsed.plugins.get(name) {
                    Some(p) => p,
                    None => continue,
                };
                let cached = self.get_cached(name).unwrap_or_default();
                let mut lines = Vec::new();
                if let Some(pre) = &plugin.pretext {
                    lines.push(pre.clone());
                }
                lines.extend(cached);
                if let Some(post) = &plugin.posttext {
                    lines.push(post.clone());
                }

                for line in lines {
                    if rows.len() >= 10 {
                        break;
                    }
                    let is_div = line.contains("{divider}");
                    let text = if is_div {
                        divider_char.to_string().repeat(avail_w)
                    } else {
                        interpolate_placeholders(&line, &ctx)
                    };
                    rows.push(PluginDisplayRow {
                        text,
                        is_divider: is_div,
                    });
                }
            }
        }

        if rows.len() > 10 {
            rows.truncate(10);
        }

        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_html_plugin_exec_handles_spaces_quotes_and_braces_safely() {
        let tmp = std::env::temp_dir().join(format!(
            "bashmenu plugin 'dir' {{test}} $(id)_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let script_file = tmp.join("weather.sh");
        std::fs::write(&script_file, "#!/bin/sh\necho ok\n").unwrap();

        let cfg = BashMenuConfig::default();
        let ctx = MacroContext::new(&cfg);
        let empty_vars = BTreeMap::new();

        // 1. No-arg direct script -> DirectFile (no shell invocation at all)
        let (direct, shell_cmd) = PluginEngine::resolve_html_plugin_exec(
            "{plugin_dir:weather}/weather.sh",
            Some(&tmp),
            &ctx,
            &empty_vars,
        );
        assert_eq!(direct.as_deref(), Some(script_file.as_path()));
        assert!(shell_cmd.is_empty());

        // 2. With CLI args -> POSIX-quoted executable path, immune to spaces/quotes/$()/{}
        let (direct2, shell_cmd2) = PluginEngine::resolve_html_plugin_exec(
            "{plugin_dir:weather}/weather.sh --celsius",
            Some(&tmp),
            &ctx,
            &empty_vars,
        );
        assert!(direct2.is_none());
        let expected_quoted =
            crate::macro_engine::posix_shell_quote(&script_file.to_string_lossy());
        assert_eq!(shell_cmd2, format!("{expected_quoted} --celsius"));

        // 3. Embedded {plugin_dir:...} token in command args -> POSIX-quoted directory
        let (direct3, shell_cmd3) = PluginEngine::resolve_html_plugin_exec(
            "sh {plugin_dir:weather}/weather.sh",
            Some(&tmp),
            &ctx,
            &empty_vars,
        );
        assert!(direct3.is_none());
        let expected_dir_quoted = crate::macro_engine::posix_shell_quote(&tmp.to_string_lossy());
        assert_eq!(shell_cmd3, format!("sh {expected_dir_quoted}/weather.sh"));

        // 4. {var:...} tokens are POSIX shell-quoted to prevent injection, and missing vars expand to ''
        let mut vars = BTreeMap::new();
        vars.insert("limit".to_string(), "4; echo pwned".to_string());
        let (direct4, shell_cmd4) = PluginEngine::resolve_html_plugin_exec(
            "{plugin_dir:weather}/weather.sh --limit {var:limit} --sort {var:sort}",
            Some(&tmp),
            &ctx,
            &vars,
        );
        assert!(direct4.is_none());
        assert_eq!(
            shell_cmd4,
            format!("{expected_quoted} --limit '4; echo pwned' --sort ''")
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn trigger_html_plugins_passes_vars_via_placeholder_and_env_and_invalidates_cache() {
        let (tx, rx) = mpsc::channel();
        let engine = PluginEngine::new().with_sender(tx);
        let cfg = BashMenuConfig::default();
        let ctx = MacroContext::new(&cfg);

        let script = "printf '%s|%s' {var:limit} \"$BASHMENU_PLUGIN_MAX_TS\"".to_string();
        let mut vars1 = BTreeMap::new();
        vars1.insert("limit".to_string(), "4".to_string());
        vars1.insert("max-ts".to_string(), "6".to_string());

        let cmd1 = HtmlPluginCommand {
            script: script.clone(),
            refresh_secs: 3600,
            plugin_dir: None,
            vars: vars1,
        };
        engine.trigger_html_plugins(&cfg, &ctx, &[cmd1], false);
        let _ = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(engine.get_cached(&script), Some(vec!["4|6".to_string()]));

        // Changing a var must invalidate the 3600s cache immediately (force=false)
        let mut vars2 = BTreeMap::new();
        vars2.insert("limit".to_string(), "9".to_string());
        vars2.insert("max-ts".to_string(), "12".to_string());
        let cmd2 = HtmlPluginCommand {
            script: script.clone(),
            refresh_secs: 3600,
            plugin_dir: None,
            vars: vars2,
        };
        engine.trigger_html_plugins(&cfg, &ctx, &[cmd2], false);
        let _ = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(engine.get_cached(&script), Some(vec!["9|12".to_string()]));
    }
}
