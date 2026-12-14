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

    if args.no_config {
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        bashmenu_core::set_runtime_path_mode(bashmenu_core::RuntimePathMode::NoConfig { cwd });
    } else {
        bashmenu_core::init_runtime_path_mode(args.local, args.repo);
    }
    bashmenu_core::init_no_save_mode(args.no_save);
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

    // 4. Markdown rendering is strictly opt-in via `--markdown` / `-m`
    let is_markdown = args.markdown;

    // 5. Resolve active BashMenu theme styles & syntax palette (monochrome default under --strip-colors)
    let (theme_styles, syntax_palette) = if args.strip_colors {
        (
            bashmenu_tui::ResolvedThemeStyles::builtin_default(),
            bashmenu_tui::ResolvedSyntaxPalette::builtin_default(),
        )
    } else {
        load_active_theme_bundle(args.theme.as_deref(), args.no_config)
    };

    let (cols, _) = crossterm::terminal::size().unwrap_or((80, 24));
    let term_width = (cols as usize).clamp(20, 500);

    let is_tty = stdout().is_terminal();
    let is_interactive = is_tty && !args.tty;

    // 6. Format and split content into lines
    let source_path = args
        .associated_file
        .as_ref()
        .or_else(|| args.files.first())
        .map(std::path::PathBuf::as_path);
    let md_base_dir = args.base_dir.clone().or_else(|| {
        source_path
            .and_then(|p| p.parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
    });
    let mut md_animations = Vec::new();
    let mut md_kitty_images = Vec::new();
    let mut md_anchors = std::collections::HashMap::new();
    let mut lazy_syntax: Option<pager::LazySyntaxHighlighter> = None;
    let mut lines: Vec<String> = if is_markdown {
        let gif_mode = if is_interactive {
            markdown::GifDecodeMode::BackgroundStream
        } else {
            markdown::GifDecodeMode::StaticFirstFrame
        };
        let rendered = markdown::render_markdown_themed_with_gif_mode(
            &raw_content,
            term_width,
            md_base_dir.as_deref(),
            !args.strip_colors,
            args.remote_images,
            &syntax_palette,
            !args.no_syntax && !args.strip_colors,
            gif_mode,
        );
        md_animations = rendered.animations;
        md_kitty_images = rendered.kitty_images;
        md_anchors = rendered.anchors;
        rendered.text.lines().map(|s| s.to_string()).collect()
    } else {
        let can_highlight = !args.no_syntax
            && !args.strip_colors
            && (args.syntax.is_some() || !raw_content.contains('\x1b'));
        let detected_syntax = if can_highlight {
            bashmenu_core::detect_syntax(
                source_path,
                raw_content.lines().next(),
                args.syntax.as_deref(),
            )
            // Never auto-format Markdown files unless `--markdown` (or explicit `--syntax`) was passed
            .filter(|syn| args.syntax.is_some() || !syn.name.eq_ignore_ascii_case("markdown"))
        } else {
            None
        };

        if is_interactive {
            // Interactive TTY: defer syntax highlighting lazily to visible lines
            // via `bashmenu_core::DocumentHighlighter` (same architecture as `bashedit`).
            if args.wrap_text {
                if let Some(syn) = detected_syntax {
                    let logical_lines: Vec<String> =
                        raw_content.lines().map(|s| s.to_string()).collect();
                    let (mut display, mut wrap_map) =
                        pager::wrap_lines_with_map(&logical_lines, term_width);
                    if display.len() > args.max_lines {
                        display.truncate(args.max_lines);
                        wrap_map.truncate(args.max_lines);
                        truncated = true;
                    }
                    lazy_syntax = Some(pager::LazySyntaxHighlighter::new_wrapped(
                        syn,
                        logical_lines,
                        wrap_map,
                    ));
                    display
                } else {
                    ansi::wrap_text_content(&raw_content, term_width)
                }
            } else {
                lazy_syntax = detected_syntax.map(pager::LazySyntaxHighlighter::new);
                raw_content.lines().map(|s| s.to_string()).collect()
            }
        } else {
            // Non-TTY passthrough: highlight eagerly for piped stdout output.
            let highlighted: std::borrow::Cow<'_, str> = if let Some(syn) = detected_syntax {
                std::borrow::Cow::Owned(render_syntax_highlighted_ansi(
                    &raw_content,
                    syn,
                    &syntax_palette,
                ))
            } else {
                std::borrow::Cow::Borrowed(&raw_content)
            };

            if args.wrap_text {
                ansi::wrap_text_content(&highlighted, term_width)
            } else {
                highlighted.lines().map(|s| s.to_string()).collect()
            }
        }
    };
    if lines.len() > args.max_lines {
        lines.truncate(args.max_lines);
        truncated = true;
    }

    // 6. Passthrough mode if stdout is not a TTY or --tty was requested
    if !is_interactive {
        use std::io::{BufWriter, ErrorKind, Write};
        let mut out = BufWriter::new(stdout().lock());
        for line in &lines {
            let res = if args.strip_colors {
                writeln!(out, "{}", ansi::strip_ansi(line))
            } else {
                writeln!(out, "{}", line)
            };
            if let Err(e) = res {
                if e.kind() == ErrorKind::BrokenPipe {
                    exit(0);
                }
            }
        }
        let _ = out.flush();
        if truncated {
            eprintln!(
                "bmpager: {}",
                t!("bmpager.input_truncated", count => args.max_lines)
            );
        }
        exit(0);
    }

    // 7. Interactive full-screen Pager
    let mut pager = Pager::new_with_raw(lines, raw_content, args)
        .with_initial_cols(term_width)
        .with_theme_styles(theme_styles)
        .with_syntax_palette(syntax_palette)
        .with_lazy_syntax(lazy_syntax)
        .with_animations(md_animations)
        .with_kitty_images(md_kitty_images)
        .with_anchors(md_anchors);
    if truncated {
        pager.message = t!("bmpager.stored_lines", count => pager.args.max_lines);
    }

    if let Err(err) = pager.run() {
        eprintln!("bmpager: {}", err);
        exit(1);
    }
}

/// Resolves both `ResolvedThemeStyles` (for viewport solid background, base text,
/// status bar, and modal chrome) and `ResolvedSyntaxPalette` from `bashmenu.yml`
/// + `bashmenu.themes`, honoring an optional CLI `--theme` override.
fn load_active_theme_bundle(
    theme_override: Option<&str>,
    no_config: bool,
) -> (
    bashmenu_tui::ResolvedThemeStyles,
    bashmenu_tui::ResolvedSyntaxPalette,
) {
    if no_config
        || matches!(
            bashmenu_core::get_runtime_path_mode(),
            bashmenu_core::RuntimePathMode::NoConfig { .. }
        )
    {
        return (
            bashmenu_tui::ResolvedThemeStyles::builtin_default(),
            bashmenu_tui::ResolvedSyntaxPalette::builtin_default(),
        );
    }
    let config_path = bashmenu_core::resolve_app_path(std::path::Path::new("bashmenu.yml"));
    let cfg = bashmenu_core::load_config(&config_path).unwrap_or_default();
    let themes_path = bashmenu_core::resolve_app_path(std::path::Path::new("bashmenu.themes"));
    let themes = match bashmenu_core::load_themes(&themes_path) {
        Ok(t) => t,
        Err(_) => {
            return (
                bashmenu_tui::ResolvedThemeStyles::builtin_default(),
                bashmenu_tui::ResolvedSyntaxPalette::builtin_default(),
            );
        }
    };
    let requested = theme_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.theme);
    if bashmenu_core::is_default_theme_spec(requested) {
        return (
            bashmenu_tui::ResolvedThemeStyles::builtin_default(),
            bashmenu_tui::ResolvedSyntaxPalette::builtin_default(),
        );
    }
    let active_theme = if bashmenu_core::is_random_theme_spec(requested) {
        bashmenu_core::pick_random_theme(&themes).map(|(_, t)| t)
    } else {
        themes.get(requested)
    };
    let use_nerd = cfg.settings.use_nerd_fonts.unwrap_or(true);
    match active_theme {
        Some(theme) => (
            bashmenu_tui::ResolvedThemeStyles::from_theme(theme, use_nerd),
            bashmenu_tui::ResolvedSyntaxPalette::from_theme(theme),
        ),
        None => (
            bashmenu_tui::ResolvedThemeStyles::builtin_default(),
            bashmenu_tui::ResolvedSyntaxPalette::builtin_default(),
        ),
    }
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
