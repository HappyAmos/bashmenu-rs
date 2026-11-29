//! bmpager - High performance interactive full-screen text pager for terminal output and files.

mod ansi;
mod args;
mod editor;
mod help;
mod links;
mod markdown;
mod pager;

use args::parse_cli_args;
use bashmenu_core::t;
use pager::Pager;
use std::io::{stdin, stdout, IsTerminal, Read};
use std::process::exit;

/// CLI entrypoint for `bmpager`.
fn main() {
    // 1. Terminal Panic Hook Invariant (AGENTS.md)
    bashmenu_tui::install_panic_hook();

    // 2. Parse CLI Arguments
    let args = match parse_cli_args() {
        Ok(a) => a,
        Err(err) => {
            eprintln!("bmpager: {}", err);
            exit(2);
        }
    };

    bashmenu_core::init_locale_from_env(args.locale.as_deref(), None);

    // 3. Collect Raw Input
    let mut raw_content = String::new();
    let mut truncated = false;

    if !args.files.is_empty() {
        for f in &args.files {
            if !f.exists() {
                let p = f.display().to_string();
                eprintln!("bmpager: {}", t!("bmpager.no_such_file", path => &p));
                exit(2);
            }
            match std::fs::read_to_string(f) {
                Ok(content) => {
                    raw_content.push_str(&content);
                    if !raw_content.ends_with('\n') {
                        raw_content.push('\n');
                    }
                }
                Err(err) => {
                    let p = f.display().to_string();
                    let e = err.to_string();
                    eprintln!(
                        "bmpager: {}",
                        t!("bmpager.cannot_read", path => &p, err => &e)
                    );
                    exit(2);
                }
            }
        }
    } else if stdin().is_terminal() {
        args::print_usage();
        exit(2);
    } else {
        if let Err(err) = stdin().read_to_string(&mut raw_content) {
            let e = err.to_string();
            eprintln!("bmpager: {}", t!("bmpager.error_stdin", err => &e));
            exit(2);
        }
    }

    // 4. Resolve active BashMenu theme syntax palette
    let syntax_palette = load_active_syntax_palette(args.theme.as_deref());

    // 5. Check Markdown flag or auto-detection
    let is_markdown = args.markdown
        || (args.files.len() == 1
            && args.files[0]
                .extension()
                .map(|ext| ext == "md")
                .unwrap_or(false)
            && args.markdown);

    let (cols, _) = crossterm::terminal::size().unwrap_or((80, 24));
    let term_width = (cols as usize).clamp(20, 500);

    // 6. Format and split content into lines
    let source_path = args
        .associated_file
        .as_ref()
        .or_else(|| args.files.first())
        .map(std::path::PathBuf::as_path);
    let md_base_dir = source_path
        .and_then(|p| p.parent())
        .map(std::path::Path::to_path_buf);
    let mut md_animations = Vec::new();
    let mut lines: Vec<String> = if is_markdown {
        let rendered = markdown::render_markdown_themed(
            &raw_content,
            term_width,
            md_base_dir.as_deref(),
            !args.strip_colors,
            args.remote_images,
            &syntax_palette,
            !args.no_syntax && !args.strip_colors,
        );
        md_animations = rendered.animations;
        rendered.text.lines().map(|s| s.to_string()).collect()
    } else {
        let can_highlight = !args.no_syntax
            && !args.strip_colors
            && (args.syntax.is_some() || !raw_content.contains('\x1b'));
        let highlighted_content = if can_highlight {
            if let Some(syn) = bashmenu_core::detect_syntax(
                source_path,
                raw_content.lines().next(),
                args.syntax.as_deref(),
            ) {
                render_syntax_highlighted_ansi(&raw_content, syn, &syntax_palette)
            } else {
                raw_content.clone()
            }
        } else {
            raw_content.clone()
        };

        if args.wrap_text {
            ansi::wrap_text_content(&highlighted_content, term_width)
        } else {
            highlighted_content.lines().map(|s| s.to_string()).collect()
        }
    };
    if lines.len() > args.max_lines {
        lines.truncate(args.max_lines);
        truncated = true;
    }

    // 6. Passthrough mode if stdout is not a TTY
    if !stdout().is_terminal() {
        use std::io::{ErrorKind, Write};
        let mut out = stdout();
        for line in &lines {
            let out_line = if args.strip_colors {
                ansi::strip_ansi(line)
            } else {
                line.clone()
            };
            if let Err(e) = writeln!(out, "{}", out_line) {
                if e.kind() == ErrorKind::BrokenPipe {
                    exit(0);
                }
            }
        }
        if truncated {
            eprintln!(
                "bmpager: {}",
                t!("bmpager.input_truncated", count => args.max_lines)
            );
        }
        exit(0);
    }

    // 7. Interactive full-screen Pager
    let mut pager = Pager::new(lines, args)
        .with_raw_content(raw_content)
        .with_animations(md_animations);
    if truncated {
        pager.message = t!("bmpager.stored_lines", count => pager.args.max_lines);
    }

    if let Err(err) = pager.run() {
        eprintln!("bmpager: {}", err);
        exit(1);
    }
}

/// Resolves the active `ResolvedSyntaxPalette` from `bashmenu.yml` + `bashmenu.themes`,
/// honoring an optional CLI `--theme` override.
fn load_active_syntax_palette(theme_override: Option<&str>) -> bashmenu_tui::ResolvedSyntaxPalette {
    let config_path = bashmenu_core::resolve_app_path(std::path::Path::new("bashmenu.yml"));
    let cfg = bashmenu_core::load_config(&config_path).unwrap_or_default();
    let themes_path = bashmenu_core::resolve_app_path(std::path::Path::new("bashmenu.themes"));
    let themes = match bashmenu_core::load_themes(&themes_path) {
        Ok(t) => t,
        Err(_) => return bashmenu_tui::ResolvedSyntaxPalette::default(),
    };
    let requested = theme_override.unwrap_or(&cfg.theme);
    let active_theme = if bashmenu_core::is_random_theme_spec(requested) {
        bashmenu_core::pick_random_theme(&themes).map(|(_, t)| t)
    } else {
        themes.get(requested)
    };
    active_theme
        .map(bashmenu_tui::ResolvedSyntaxPalette::from_theme)
        .unwrap_or_default()
}

/// Highlights a multi-line source document into ANSI-colored text using `syntect`
/// and the active `ResolvedSyntaxPalette`.
fn render_syntax_highlighted_ansi(
    source: &str,
    syntax: &'static bashmenu_core::syntax::SyntaxReference,
    palette: &bashmenu_tui::ResolvedSyntaxPalette,
) -> String {
    let all_spans = bashmenu_core::highlight_text_lines(source, syntax);
    let mut out = String::with_capacity(source.len() + source.len() / 2);
    for (idx, line) in source.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some(spans) = all_spans.get(idx) {
            if spans.is_empty() {
                out.push_str(line);
                continue;
            }
            for sp in spans {
                let seg = &line[sp.start.min(line.len())..sp.end.min(line.len())];
                let esc = palette.ansi_escape_for_span(sp);
                if esc.is_empty() {
                    out.push_str(seg);
                } else {
                    out.push_str(&esc);
                    out.push_str(seg);
                    out.push_str("\x1b[0m");
                }
            }
        } else {
            out.push_str(line);
        }
    }
    if source.ends_with('\n') {
        out.push('\n');
    }
    out
}
