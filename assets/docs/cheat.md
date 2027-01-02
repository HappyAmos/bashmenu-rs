# cheat

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Configuration Discovery (`cheat.yml`)](#config)
- [Searching and Viewing Local Cheatsheets](#local-search)
- [Web Lookups (`https://cheat.sh`)](#web-lookups)

---

<a id="overview"></a>
## Overview

`cheat` finds, lists, searches, and displays Markdown cheatsheets stored in
a local directory, or fetches community cheatsheets from
`https://cheat.sh`. By default, output opens in `bmpager`.

![Example of a cheat-sheet](../images/cheat-example.png)

```bash
cheat tar
cheat --list
cheat --web curl
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `[query]` | `<QUERY>` | Cheatsheet name or query to display. |
| `-l`, `--list` | `[LIST]` | List all files with tags, or filter. |
| `-s`, `--search` | `[SEARCH]` | Search files by path, tags, or content. |
| `-d`, `--directory` | — | Print configured cheatsheets directory. |
| `-w`, `--web` | `[QUERY]` | Fetch from `https://cheat.sh` via `curl`. |
| `-t`, `--tty` | — | Print directly to stdout instead of pager. |
| `-T`, `--ttyf` | — | Print formatted Markdown/HTML directly to stdout via `bmpager` and exit. |
| `--local` | — | Load `cheat.yml` from current directory. |
| `--repo` | — | Load `cheat.yml` from repo `defaults/`. |
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-N`, `--no-save` | — | Load config normally, but block saving or creating `cheat.yml`. |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="config"></a>
## Configuration Discovery (`cheat.yml`)

`cheat` locates `cheat.yml` in the following order:

1. The path in the `CHEAT_CONFIG` environment variable (if set and valid).
2. The active `--local` or `--repo` directory (when those flags are used).
3. `~/.config/bashmenu/cheat.yml`.
4. Repository `defaults/cheat.yml` or local fallback paths.

If no `cheat.yml` exists, `cheat` creates `~/.config/bashmenu/cheat.yml`
pointing to `dir: "{config}/cheat"` (auto-creating the `cheat/` directory
unless `--no-save` is set). `{config}` / `{config_dir}` expand to the parent
directory of `cheat.yml`, `{home}` expands to `$HOME`, and leading `~` expands
to `$HOME`. Storing cheatsheets under `{config}/cheat` keeps them inside your
profile so they sync automatically with `bmserver`. See
[schema.md](schema.md#cheat-yml) for the file format.

---

<a id="local-search"></a>
## Searching and Viewing Local Cheatsheets

`cheat` recursively scans the configured directory for `.md` files. It
matches queries against relative file paths (with or without `.md`), YAML
frontmatter tags, and file contents.


Example cheatsheet with YAML frontmatter:

````markdown
---
media_type: text/markdown
title: Bash
tags: [ bash, exists ]
---
# Bash Scripting Cheatsheet

## 1. Basics & Variables
```bash
#!/bin/bash                   # Shebang line (always line 1)
```
````

---

<a id="web-lookups"></a>
## Web Lookups (`https://cheat.sh`)

Pass `-w` / `--web` to query `https://cheat.sh` using `curl`. Omitting the
query fetches the standard `https://cheat.sh` introduction document. Add
`-t` / `--tty` to print the result straight to stdout.

While `curl` runs, `cheat` displays an animated `stderr` spinner
(`Fetching https://cheat.sh/...`) when `stderr` is a TTY (silent when piped or
redirected). The spinner honors `theme.spinner_style` > `settings.spinner_style`
> `braille` (using the same 9 monochrome styles and bare-TTY `ascii` fallback
as [bashmenu --spinner](bashmenu.md#spinner)). On Unix, `SIGINT` (`Ctrl+C`),
`SIGTERM`, and `SIGHUP` are forwarded to `curl` (waiting up to 1 second before
killing it), the spinner line is cleared, the terminal cursor is restored, and
`cheat` exits `128 + sig`.
