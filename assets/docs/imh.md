# Interactive Markdown/HTML (`[IMH]`) Guide

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [How `[IMH]` Works](#how-it-works)
- [Launching an `[IMH]` Document](#launching)
- [YAML Frontmatter](#frontmatter)
- [Interactive Widgets & Directives](#widgets)
- [HTML Form & Layout Frontend](#html-frontend)
- [Multi-Language Script Blocks (`bashmenu-<lang>`)](#script-blocks)
- [UI-RPC Commands (`BASHMENU_BIN`)](#ui-rpc)
- [Complete Runnable Example](#example)
- [Related Documentation](#related)

---

<a id="how-it-works"></a>
## How `[IMH]` Works

**Interactive Markdown/HTML (`[IMH]`)** turns a plain `.md` or `.html` file
into an interactive terminal application with text inputs, radio groups,
checkboxes, buttons, multi-page flows, popups, and toast notifications.

- **BashMenu** owns the terminal screen and draws your text, widgets, and
  dialogs.
- **Your script blocks** (Bash, Python, Node.js, Perl, PHP, Ruby, Lua, or any
  installed interpreter) run in the background when a user clicks a button or
  a page fires a `{run:...}` hook.
- Scripts talk back to the live BashMenu window over a private Unix socket
  using two environment variables automatically passed to every script:
  - `BASHMENU_BIN` — Absolute path to the running `bashmenu` executable.
  - `BASHMENU_IPC_SOCK` — Path to the private `0600` Unix domain socket.

Because script blocks run verbatim without macro pre-processing, native
`{ ... }` syntax (objects, dicts, hashes, Bash parameter expansion) is
preserved and error line numbers match your code block line-for-line.

---

<a id="launching"></a>
## Launching an `[IMH]` Document

You can run the exact same `.md` or `.html` file in three ways:

1. **Standalone from the terminal:**
   ```bash
   bashmenu --imh my_app.md
   # or the alias:
   bashmenu --imarkdown my_app.md
   # opt in to {command:...} / {cmd:...} placeholder execution:
   bashmenu --imh --allow-commands my_app.md
   # pass read-only {var:<name>} parameter overrides (repeatable):
   bashmenu --imh --var proc_limit=12 --var proc_sort=mem my_app.md
   ```
   Standalone mode renders the themed window over your terminal's native
   background, restores the terminal cleanly on exit, and returns exit code
   `0` on `Submit`/`OK` or `1` on `Cancel`/`Esc`. `{command:...}` placeholders
   are blocked by default unless the caller passes `--allow-commands` (and are
   always blocked under `--local`).
2. **As a directly executable script:**
   Put `#!/usr/bin/env -S bashmenu --imh` (or `--imarkdown`) on line 1, run
   `chmod +x my_app.md`, and launch `./my_app.md`.
3. **Inside a BashMenu menu (`bashmenu.mnu`):**
   Use `type: imh` / `type: imarkdown` / `type: ihtml` in `menuedit`, or call
   `{imarkdown:/path/to/my_app.md}` / `{info:/path/to/my_app.md}`. Append
   `:allow-commands` (for example,
   `{imarkdown:/path/to/my_app.md:allow-commands}` or
   `{info:/path/to/my_app.md:allow-commands}`) if the document relies on
   `{command:...}` placeholders (still blocked under `--local`). Menu items
   may also pass a `vars:` map to override `{var:<name>}` defaults.

---

<a id="frontmatter"></a>
## YAML Frontmatter

Place optional YAML frontmatter at the top of a Markdown file (or right after
the `#!` shebang line) inside `---` fences:

```yaml
---
title: My Interactive App ({host})
width: 80%
height: 75%
interactive: true
---
```

| Field | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `interactive` | `bool` | `false` | Set `true` to enable forms, buttons, `{id:...}`, and script blocks. |
| `title` | `string` | Filename | Modal header title (supports static placeholders). |
| `width` | `int` or `N%` | `80%` | Window width in columns or terminal percentage (`1..=100`). |
| `height` | `int` or `N%` | `75%` | Window height in rows or terminal percentage (`1..=100`). |
| `refresh` | `int` or `"Ns"` | — | Positive auto-refresh interval in seconds (`0`, negative, `false`, `off`, `none`, or invalid disables). |
| `refresh_action` | `string` | First `{run:...}` | Reserved script block ID run on each auto-refresh tick (leading `#` trimmed). |
| `vars` | `map` | `{}` | Read-only scalar parameter defaults exposed as `{var:<name>}` and `BASHMENU_VAR_<UPPER_SNAKE>`. |

Setting both `width: 100%` and `height: 100%` renders the `[IMH]` document
edge-to-edge full-screen with zero outer margins or drop shadow.

When `refresh` is set (positive seconds such as `5` or `"10s"`; `0`, negative
values, `false`, or invalid strings disable auto-refresh), BashMenu runs
`refresh_action`—or the first `{run:...}` directive on the current page,
falling back to page `0`—in the background without blocking the modal,
appending `--auto-refresh` to its arguments. While a refresh tick runs, the
modal title bar displays `<spinner> Refreshing...` using the active
`spinner_style`. Background refreshes allow `--ui-rpc-set-var`,
`--ui-rpc-set-content`, `--ui-rpc-toast`, and `--ui-rpc-placeholder`, reject
disruptive calls (`--ui-rpc-param`, `--ui-rpc-message`,
`--ui-rpc-clipboard-copy`, `--ui-rpc-goto`) with `ok: false, cancelled: true`,
and cancel in-flight child processes cleanly if you close the modal or trigger
a user action.

---

<a id="widgets"></a>
## Interactive Widgets & Directives

### Text Input (`{input:...}`)

```text
Name: {input: id="guestName": default="{user}": width=30}
PIN:  {input: id="secretPin": width=16: masked=true}
Notes:
{input: id="notes": multiline=true: height=5: scrollbar=true}
```

- **Attributes:** `id` (required variable name), `default` (`""`), `width`
  (optional columns; omits to auto-fill), `multiline` (`false`), `height`
  (`5`), `scrollbar` (`true`), `masked` (`false`).
- Pressing `Enter`, `Tab`, or `Shift+Tab` (or `Ctrl+Enter` in multiline mode)
  soft-refreshes all `{id:...}` placeholders live.

### Radio Group (`{radio:...}`)

```text
{radio: favLang: "Bash": "Python": "JavaScript"}
{radio: id="favLang": default="Python": layout="horizontal": "Bash": "Python"}
```

- **Attributes:** `id`, `default` (defaults to first option), `layout`
  (`"vertical"` or `"horizontal"`), and quoted option labels.
- **Keyboard navigation:** `Left`/`Right`/`h`/`l` cycle options with
  wrap-around. `Up`/`Down`/`k`/`j` move between options in vertical groups
  without wrapping, and scroll the modal on horizontal groups or past the
  top/bottom edges of vertical groups.

### Checkbox (`{checkbox:...}`)

```text
{checkbox: includeHost: "Include hostname in summary": true}
{checkbox: id="includeHost": label="Include hostname": checked=false}
```

- **Attributes:** `id`, `label` / `text`, `default` / `checked` (`false`).
  Exports `"true"` or `"false"`.

### Live Data Placeholder (`{id:<name>}`)

Displays the current value of widget or variable `<name>` and updates live
when widgets change or a script calls `--ui-rpc-set-var`. Escape a literal
placeholder with double braces (`{{id:name}}`).

<a id="imh-vars"></a>
### Read-Only Parameters (`{var:<name>}`)

Declare reusable, read-only parameters for `[IMH]` single-page apps (SPAs)
using frontmatter `vars:`, `<body data-*="...">` attributes, or caller
overrides (lowest to highest precedence):

1. YAML frontmatter `vars:` map (defaults).
2. `<body data-*="...">` attributes in `.html` documents.
3. Caller overrides: a `vars:` map on the menu item in `bashmenu.mnu`, or
   repeatable `--var KEY=VALUE` flags on `bashmenu --imh <file>`.

Hyphens and underscores normalize identically in lowercase (for example,
`proc-limit` and `proc_limit` refer to the same parameter).

- **Expansion targets:** `{var:<name>}` expands in document prose,
  `{radio: default="..."}`, `{checkbox: checked="..."}`,
  `<input checked="...">`, `{button: args="..." data="..."}`, and
  `{run: args="..."}`. Use `{{var:<name>}}` for literal braces. Fenced code
  blocks (`` ` `` and `~`) and `<script>` bodies are skipped, and
  caller-supplied `{command:...}` values are never executed.
- **Script environment:** Every `bashmenu-<lang>` and `<script>` block
  receives `BASHMENU_VARS_JSON` (a JSON object of all resolved parameters) and
  individual `BASHMENU_VAR_<UPPER_SNAKE>` environment variables (NUL-stripped).
- **Auto-exposed frontmatter keys:** The 6 known top-level frontmatter keys
  (`title`, `width`, `height`, `interactive`, `refresh`, `refresh_action`) are
  automatically exposed as `{var:<name>}` (and in `BASHMENU_VARS_JSON` /
  `BASHMENU_VAR_<UPPER_SNAKE>`). Caller overrides (`--var`, `<body data-*>`, or
  `bashmenu.mnu` `vars:`) update both live modal behavior and `{var:<name>}` in
  sync—for example, `--var refresh=0` (`false`/`off`/`none`) disables
  auto-refresh and `--var width=90` resizes the modal. `interactive` remains
  strictly read-only, and caller-supplied `--var title=...` is never
  macro-expanded. `defaults/imh/gh-actions.md` uses `# {var:title}` and
  `{var:refresh}s`.
- **Bundled example:** `defaults/imh/dashboard_classic.html` declares
  `vars: { proc_limit: 8, proc_sort: cpu }` and reads `{var:proc_sort}`,
  `{var:proc_limit}`, `BASHMENU_VAR_PROC_SORT`, and `BASHMENU_VAR_PROC_LIMIT`.

### Buttons (`{button:...}`)

Multiple `{button:...}` macros on the same line render side-by-side and
replace the default footer `[ OK ]` button.

| `type` | Default Label | Behavior |
| :--- | :--- | :--- |
| `submit` *(default)* | `Submit` | Runs optional `action`, then advances past `{page}` / `{clear}` or closes (exit `0`). |
| `ok` | `OK` | Same as `submit`. |
| `action` (`button`, `run`) | `Run` | Runs `action` in-place while keeping the modal visible (suspends lazily only for `--ui-rpc-param` / `--ui-rpc-message`; resets auto-refresh timer). |
| `back` | `Back` | Runs optional `action`, then moves to the previous page. |
| `forward` (`next`) | `Next` | Runs optional `action`, then moves to the next page. |
| `clipboard-copy` | `Copy` | Copies `data="..."` to clipboard and shows a toast (plus optional `action`). |
| `cancel` | `Cancel` | Runs optional cleanup `action` and closes immediately (exit `1`). |

**Button attributes:** `action="<blockId>"` (or `"{back}"` / `"{forward}"`),
`args="--flag val"` (shell-tokenized positional arguments with per-token
`{id:...}` expansion), `data="..."`, `page="<pageId>"` (direct page jump),
and `text="..."` / `label="..."`.

### Page Hooks & Multi-Page Flows (`{run:...}`, `{page}`, `{clear}`)

- `{run: initBlock}` (or `{run: initBlock: args="--init"}`) runs a reserved
  script block once before its page renders. Non-zero exit codes show both an
  error toast and a warning banner.
- `{page}` or `{page: id="summary": title="Summary"}` splits a document into
  multiple pages while keeping all `{id:...}` values intact (`{clear}` is a
  backwards-compatible alias).

---

<a id="html-frontend"></a>
## HTML Form & Layout Frontend

`[IMH]` also accepts native `.html` documents (see
`defaults/imh/imh_demo.html` in the repository, synced to
`~/.config/bashmenu/imh/` / `{imh}` with `--update-imh`) with semantic layout
and form elements:

- `<section id="..." title="...">` for multi-page navigation.
- `<form>`, `<fieldset>`, `<row>`, `<col>`, alignment attributes, and
  `dir="rtl"` right-to-left layout support.
- **Aligned & directional container blocks:** Multi-line and single-line
  containers accept `align="left|center|right|start|end"` (`middle` aliases
  `center`; `style="text-align: ..."` supported) and `dir="ltr|rtl"` on
  `<div>`, `<p>`, `<center>` (defaults to `center`), `<blockquote>`, `<form>`
  (preserving its `action` attribute, or inheriting an outer form's action),
  `<header>`, `<footer>`, `<aside>`, `<nav>`, and `<main>`. Single-line aligned
  headings (`<h1>`–`<h6>`) also accept `align` and `dir`. Multi-line
  containers apply alignment and direction to nested child blocks, and nested
  `dir` containers preserve the outer `align` (for example, `<div dir="rtl">`
  inside `<div align="center">` stays centered). Single-line text wrappers such
  as `<center>`, `<p align="...">`, and `<div align="...">` preserve inline
  HTML tags inside them (such as `<spinner>`, `<b>`, `<i>`, and `<font>`).
  Single-line aligned containers wrapping interactive controls (such as
  `<div align="center"><button type="ok">Go</button></div>`) and button rows
  inside aligned containers align left, center, or right accordingly. Fenced
  code blocks (`` ``` `` or `~~~`) inside multi-line containers do not skew
  nesting depth.
- **`<row>` & `<col>` alignment:** `<row>` accepts `gap`, `stack-below` (alias
  `stack_below`), `dir="ltr|rtl"`, `align`, and `valign="top|middle|bottom"`
  (`center` aliases `middle`; `style="vertical-align: ..."` supported). `<col>`
  accepts `width`, `align`, and `valign`. Side-by-side columns pad shorter
  columns vertically relative to the tallest sibling (default `top`) and shift
  focusable widget positions so keyboard scrolling and mouse clicks stay
  accurate. Alignment on `<row>` and `<col>` stays scoped to that `<row>`'s
  columns and never bleeds into nested `<row>` containers (each nested `<row>`
  starts fresh unless it declares its own alignment). On narrow screens where
  columns stack vertically, `valign` has no vertical slack to pad, while
  `align` still applies.
- **Inline loading spinners:** Both BBCode (`[spinner]`, `[spinner=<style>]`,
  `[spinner style="<style>"]`, and `[spinner=<style>]Label[/spinner]`; see
  [macros.md — BBCode](macros.md#bbcode)) and inline HTML (`<spinner>`,
  `<spinner style="<style>" />`, and
  `<spinner style="<style>">Label</spinner>`) render animated monochrome frames
  in paragraphs, headings, and Markdown table cells. Inline HTML inserts a space before the label and avoids stray spaces
  before closing punctuation (`)`, `]`, `}`, `,`, `.`, `;`, `:`, `!`, `?`);
  omitted or unrecognized `style` uses `braille` (see
  [bashmenu.md — Spinners](bashmenu.md#spinner)). The event loop ticks at the
  spinner cadence only while a busy or inline spinner is active.
- `<script lang="bash" id="...">` (or `python`, `js`, etc.) for reserved
  on-demand handlers.
- Form submissions export both individual widget environment variables and a
  JSON summary in `BASHMENU_FORM_JSON`.
- **BBCode & spacing:** Consecutive CommonMark text fragments are coalesced so
  BBCode tags (such as `[green]...[/green]`) render intact, including inside
  plain headings and table cells. Outside fenced code blocks and inline code
  spans, BBCode tags followed by `(` (such as `[dim](local)[/dim]`) with a
  matching closing tag on the same line are protected from link parsing while
  real Markdown links (such as `[red](https://example.com)`) stay intact.
  Non-breaking spaces (`\u{00A0}`) are preserved as non-breakable characters
  for columnar alignment.
- **Multi-line table cells & Unicode fonts:** Markdown table cells treat
  `<br>`, `<br/>`, `<br />`, and hard line breaks as real multi-line breaks
  (in both `[IMH]` and `bmpager`), and `[IMH]` preserves active BBCode and
  `[font=<name>]` formatting across `<br/>` breaks inside a cell. All **25
  Unicode font styles** (`[font=<name>]` / `[ufont=<name>]` and
  `<font face="<name>">` / `font="<name>"`) are supported; see
  [macros.md — Unicode Font Styles](macros.md#unicode-fonts).
- Full-screen experimental dashboards in `defaults/imh/` (synced to `{imh}` /
  `~/.config/bashmenu/imh/` via `--update-imh`): `dashboard_classic.html`
  (single-page command center), `dashboard_tabs.html` (4-tab console), and
  `dashboard_compact.md` (single-page Markdown snapshot).
- Modal workflow monitor in `defaults/imh/gh-actions.md`: `78%`×`65%` popup
  (`interactive: true`, `refresh: 10`) wrapping the `gh-actions` plugin with a
  live `Repo` input, `Rollouts` vs. `All` radio toggle, and `Refresh Now` /
  `Close` buttons.
- Interactive demo & diagnostics in `defaults/imh/`: `environment.md`
  (collects OS, terminal, color mode, Rust, and BashMenu version for bug
  reports with clipboard copy) and `playground.md` (multi-page demo of
  `{run:}`, `{input}`, `{radio}`, `{checkbox}`, masked input, UI-RPC
  write-back, and `{clear}`).

---

<a id="script-blocks"></a>
## Multi-Language Script Blocks (`bashmenu-<lang>`)

Fenced blocks starting with ```` ```bashmenu-<lang>: id="<name>" ```` are held
in reserve—they never appear in the rendered page and only run when triggered
by a button or `{run:...}`. Normal fences like ```` ```bash ```` or
```` ```python ```` render as visible syntax-highlighted code blocks.

### Built-In Language Aliases

| Fence Language | Interpreter |
| :--- | :--- |
| `bash`, `sh`, `zsh`, `fish` | `bash`, `sh`, `zsh`, `fish` |
| `py`, `python`, `python3` | `python3` / `python` |
| `js`, `javascript`, `node`, `mjs`, `cjs` | `node` / `nodejs` |
| `ts`, `typescript` | `tsx`, `ts-node`, `bun`, or `node` |
| `pl`, `perl` | `perl` |
| `php` | `php` (auto-prepends `<?php` if omitted) |
| `rb`, `ruby` | `ruby` |
| `lua` | `lua` / `luajit` |
| `awk` | `awk -f` |
| `pwsh`, `powershell` | `pwsh` / `powershell` |
| `r`, `rscript` | `Rscript` |

Any other valid interpreter token (`^[a-zA-Z0-9_.+-]+$`) either runs via its
`#!` shebang or resolves directly on `$PATH`.

---

<a id="ui-rpc"></a>
## UI-RPC Commands (`BASHMENU_BIN`)

Any script block can drive the live BashMenu UI by invoking `$BASHMENU_BIN`:

| Flag | Arguments | Behavior & Exit Code |
| :--- | :--- | :--- |
| `--ui-rpc-set-var` | `<id> <value>` | Updates `{id:<id>}` and matching widgets live. Exit `0`. |
| `--ui-rpc-toast` | `<seconds> <text>` | Shows a non-blocking toast (`""` uses default timeout). Exit `0`. |
| `--ui-rpc-message` | `<title> <text>` | Opens a centered popup message modal. Exit `0` on OK, `1` on Esc/`[X]`. |
| `--ui-rpc-param` | `<title> <prompt> <default> <masked>` | Opens a text input popup (`masked`: `"1"` or `"0"`). Prints input to stdout; exit `0` on submit, `1` on cancel. |
| `--ui-rpc-placeholder` | `<template>` | Expands static BashMenu placeholders and prints to stdout. Exit `0`. |
| `--ui-rpc-clipboard-copy` | `<text>` | Copies `<text>` to the clipboard and shows a toast. Exit `0`. |
| `--ui-rpc-goto` | `<page_id>` | Jumps the live `[IMH]` document to `<page_id>`. Exit `0`. |
| `--ui-rpc-set-content` | `<target_id> <content>` | Updates a dynamic content region in the live `[IMH]` view. Exit `0`. |

During background `refresh:` ticks (`--auto-refresh`), only
`--ui-rpc-set-var`, `--ui-rpc-set-content`, `--ui-rpc-toast`, and
`--ui-rpc-placeholder` are permitted; `--ui-rpc-param`, `--ui-rpc-message`,
`--ui-rpc-clipboard-copy`, and `--ui-rpc-goto` return
`ok: false, cancelled: true` and are skipped. In-flight background refreshes
are cancelled cleanly if you close the modal or trigger a user action. Manual `type="action"` button runs keep the modal visible on screen with
`<spinner> Running...` in the modal title bar, updating fields, content, and
toasts live in place; they suspend lazily only when a script invokes
`--ui-rpc-param` or `--ui-rpc-message`, and reset the auto-refresh timer upon
completion.

---

<a id="example"></a>
## Complete Runnable Example

Save this as `demo.md` and run `bashmenu --imh demo.md`:

`````markdown
#!/usr/bin/env -S bashmenu --imh
---
title: Interactive Demo ({host})
width: 80%
height: 75%
interactive: true
---

````bashmenu-bash: id="computeSummary"
#!/usr/bin/env bash
NOW=$(date '+%H:%M:%S')
UPPER=$(printf '%s' "$guestName" | tr '[:lower:]' '[:upper:]')
if [ "$includeHost" = "true" ]; then
    SUMMARY="Hello $UPPER on $(hostname) ($favTheme)"
else
    SUMMARY="Hello $UPPER ($favTheme)"
fi
"$BASHMENU_BIN" --ui-rpc-set-var "lastRun" "$NOW"
"$BASHMENU_BIN" --ui-rpc-set-var "computedSummary" "$SUMMARY"
````

# Interactive Demo

Welcome, **{user}**! Press `Tab` or `Enter` to refresh `{id:...}` live.

Name: {input: default="{user}": id="guestName"}

Pick a style:
{radio: favTheme: "Retro Terminal": "Modern Minimal": "Cyberpunk Neon"}

{checkbox: includeHost: "Include hostname in summary": true}

- Last run: `{id:lastRun}`
- Summary: {id:computedSummary}

{button: type="action": text="Compute": action="computeSummary"}    {button: type="submit"}    {button: type="cancel"}

{page: id="summary": title="Summary"}

# All Done, {id:guestName}!

- **Style:** {id:favTheme}
- **Summary:** {id:computedSummary}

{button: type="back"}    {button: type="ok": text="Close"}
`````

---

<a id="related"></a>
## Related Documentation

- [index.md — Documentation Index](index.md)
- [macros.md — Macros, Placeholders & Formatting](macros.md)
- [schema.md — File Formats & Schemas](schema.md)
- [bashmenu.md — Main Menu Engine](bashmenu.md)
- [ymlcheck.md — Validation & IMH Linting](ymlcheck.md)
