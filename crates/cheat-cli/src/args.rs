//! Command-line argument definitions for the `cheat` tool.

use clap::Parser;

/// Command-line arguments for cheatsheet search, listing, and rendering.
#[derive(Parser, Debug, Clone)]
#[command(name = "cheat", about = "Query and display cheatsheets.", version = bashmenu_core::FULL_VERSION)]
pub struct CliArgs {
    /// Search query to display markdown file.
    #[arg(value_name = "query")]
    pub query: Option<String>,

    /// List all files with tags, or list matching files for an optional query.
    #[arg(
        short = 'l',
        long = "list",
        value_name = "LIST",
        num_args = 0..=1,
        default_missing_value = ""
    )]
    pub list: Option<String>,

    /// Search cheatsheets and list matching files with tags.
    #[arg(
        short = 's',
        long = "search",
        value_name = "SEARCH",
        num_args = 0..=1,
        default_missing_value = ""
    )]
    pub search: Option<String>,

    /// Print the configured cheatsheets directory path.
    #[arg(short = 'd', long = "directory")]
    pub directory: bool,

    /// Fetch a cheatsheet from <https://cheat.sh> via curl (omit query for the standard <https://cheat.sh> document).
    #[arg(
        short = 'w',
        long = "web",
        value_name = "QUERY",
        num_args = 0..=1,
        default_missing_value = "",
        help = "Fetch a cheatsheet from https://cheat.sh via curl (omit query for the standard https://cheat.sh document)."
    )]
    pub web: Option<String>,

    /// Print raw output directly to stdout instead of opening in bmpager.
    #[arg(short = 't', long = "tty")]
    pub tty: bool,

    /// Print formatted Markdown/HTML directly to stdout via bmpager and exit.
    #[arg(short = 'T', long = "ttyf")]
    pub ttyf: bool,

    /// Load cheat.yml from the current working directory.
    #[arg(long)]
    pub local: bool,

    /// Load cheat.yml strictly from the repository defaults directory.
    #[arg(long)]
    pub repo: bool,

    /// Override active locale (e.g. "en_US", "es_ES", or path to YAML locale file)
    #[arg(short = 'L', long = "locale")]
    pub locale: Option<String>,

    /// Debug mode: load configuration normally, but block all saves
    #[arg(short = 'N', long = "no-save")]
    pub no_save: bool,
}

impl CliArgs {
    /// Determines whether the user requested list or search mode.
    pub fn is_list_mode(&self) -> bool {
        self.list.is_some() || self.search.is_some()
    }

    /// Determines whether the user requested web lookup mode (`-w` / `--web`).
    pub fn is_web_mode(&self) -> bool {
        self.web.is_some()
    }

    /// Resolves the optional web query for `https://cheat.sh`.
    ///
    /// Returns `None` when `-w`/`--web` was passed without a query (requesting
    /// the standard document from `https://cheat.sh`).
    pub fn resolve_web_query(&self) -> Option<String> {
        let raw = if let Some(ref w) = self.web {
            if !w.trim().is_empty() {
                Some(w.as_str())
            } else {
                self.query.as_deref()
            }
        } else {
            None
        };
        raw.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    }

    /// Resolves the optional search/filter query for list mode.
    ///
    /// Priority:
    /// 1. Value passed directly to `-s` / `--search`
    /// 2. Value passed directly to `-l` / `--list`
    /// 3. Positional query argument
    pub fn resolve_list_query(&self) -> Option<String> {
        let raw = if let Some(ref s) = self.search {
            if !s.is_empty() {
                Some(s.clone())
            } else {
                self.query.clone()
            }
        } else if let Some(ref l) = self.list {
            if !l.is_empty() {
                Some(l.clone())
            } else {
                self.query.clone()
            }
        } else {
            None
        };

        raw.map(|q| {
            let lower = q.to_lowercase();
            if let Some(stripped) = lower.strip_suffix(".md") {
                stripped.to_string()
            } else {
                lower
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_web_flag_parsing_with_and_without_query() {
        let bare = CliArgs::try_parse_from(["cheat", "--web"]).expect("parse --web");
        assert!(bare.is_web_mode());
        assert_eq!(bare.resolve_web_query(), None);

        let short_bare = CliArgs::try_parse_from(["cheat", "-w"]).expect("parse -w");
        assert!(short_bare.is_web_mode());
        assert_eq!(short_bare.resolve_web_query(), None);

        let with_arg =
            CliArgs::try_parse_from(["cheat", "--web", "curl"]).expect("parse --web curl");
        assert!(with_arg.is_web_mode());
        assert_eq!(with_arg.resolve_web_query().as_deref(), Some("curl"));

        let short_with_arg =
            CliArgs::try_parse_from(["cheat", "-w", "python/list"]).expect("parse -w python/list");
        assert!(short_with_arg.is_web_mode());
        assert_eq!(
            short_with_arg.resolve_web_query().as_deref(),
            Some("python/list")
        );

        let tty_flag =
            CliArgs::try_parse_from(["cheat", "-t", "--web", "curl"]).expect("parse -t --web curl");
        assert!(tty_flag.tty);
        assert!(tty_flag.is_web_mode());
        assert_eq!(tty_flag.resolve_web_query().as_deref(), Some("curl"));
    }
}
