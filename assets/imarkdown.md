# Interactive Markdown (`iMarkdown`) Guide & Reference

**iMarkdown** turns an ordinary Markdown (`.md`) file into an interactive terminal application with text inputs, radio buttons, checkboxes, multi-page wizards, live popups, toast notifications, and runnable code — written in **any interpreted scripting language** installed on your system (Bash, Python, JavaScript/Node.js, Perl, PHP, Ruby, Lua, and more).

---

## 1. How iMarkdown Works

Think of an iMarkdown document like a theater production:

- **BashMenu** is the **stage manager** — it owns the terminal screen and draws your headings, tables, text boxes, buttons, and popups.
- **Your script** (Bash, Python, JavaScript, Perl, PHP, etc.) is an **actor backstage** — when a user clicks a button or a page loads a `{run:...}` hook, BashMenu launches your script as a background process.

Because your script runs as a separate process, it communicates with the live BashMenu window over a private **UI-RPC** (*User Interface Remote Procedure Call*) channel using two environment variables that BashMenu automatically provides to every script:

1. **`BASHMENU_BIN`** — Absolute path to the running `bashmenu` executable.
2. **`BASHMENU_IPC_SOCK`** — Path to the private (`0600`) Unix domain socket connected to the live BashMenu window.

Whenever your script needs to update a value on screen, show a toast, pop up a dialog, ask for input, or copy text to the clipboard, it simply invokes **`BASHMENU_BIN --ui-rpc-<command> ...`**.

### Why `BASHMENU_BIN --ui-rpc-*`?
- **Universal across all languages:** Any language that can read environment variables and launch a command works out of the box with zero third-party packages.
- **Zero syntax collisions:** Non-Bash script blocks are never pre-processed or rewritten, so native `{ ... }` syntax (JavaScript objects, Python dictionaries, Perl/PHP code blocks) stays 100% intact and error line numbers match your code block line-for-line.

---

## 2. Running an iMarkdown Document

You can launch any iMarkdown file in three ways:

1. **From the terminal (standalone):**
   ```bash
   bashmenu --imarkdown my_app.md
   ```
   Standalone mode renders the themed popup over your terminal's default background, restores the terminal on exit, and returns exit code `0` on `Submit`/`OK` or `1` on `Cancel`/`Esc`.

2. **As a directly executable script:**
   Add `#!/usr/bin/env -S bashmenu --imarkdown` on line 1, run `chmod +x my_app.md`, and run `./my_app.md`.

3. **Inside a BashMenu menu (`bashmenu.mnu`):**
   Reference the file with `{imarkdown:/path/to/my_app.md}` or `{info:/path/to/my_app.md}` (or pick `type: imarkdown` in `menuedit`).

---

## 3. Document Syntax & Schema Reference

Every iMarkdown file consists of **YAML frontmatter**, optional **hidden script blocks**, and **visible Markdown with interactive widgets**.

### 3.1 YAML Frontmatter Schema

Place frontmatter at the very top of the file (or immediately after the `#!` shebang line) enclosed in `---` fences:

```yaml
---
title: My Interactive App ({host})
width: 80%
height: 75%
interactive: true
---
```

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `interactive` | `bool` | **Yes** | `false` | Must be `true` to enable forms, buttons, `{id:...}`, and `bashmenu-<lang>` script blocks. |
| `title` | `string` | No | Filename | Modal title bar text. Supports BashMenu placeholders (`{user}`, `{host}`, `{version}`). |
| `width` | `int` or `N%` | No | `80%` | Window width in columns (`72`) or percentage of terminal width (`80%`). |
| `height` | `int` or `N%` | No | `75%` | Window height in rows (`24`) or percentage of terminal height (`75%`). |

### 3.2 Script Block Fence Syntax (`bashmenu-<lang>`)

- **Reserved (hidden, on-demand) script block:**
  Use ```` ```bashmenu-<lang>: id="<blockId>" ```` (or 4+ backticks if the code itself contains triple backticks). Reserved blocks are **never** shown in the visible Markdown and **never** auto-run on load; they run only when triggered by `{button: ...: action="<blockId>"}` or `{run: <blockId>}`.
- **Visible documentation code block:**
  Any fence that does **not** start with `bashmenu-` (such as ```` ```python ```` or ```` ```bash ````) renders normally as a visible syntax-highlighted Markdown code block.

### 3.3 Interactive Widgets & Directives Schema

#### `{input:...}` — Text Input / Multiline Text Area
```text
Name: {input: id="guestName": default="{user}": width=30}
PIN:  {input: id="secretPin": width=16: masked=true}
Notes:
{input: id="notes": multiline=true: height=5: scrollbar=true}
```

| Attribute | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` | `string` | *(required)* | Identifier exported as an environment variable and referenced via `{id:<name>}`. Must match `^[a-zA-Z_][a-zA-Z0-9_]*$`. |
| `default` | `string` | `""` | Pre-filled initial value (supports static placeholders like `{user}`). |
| `width` | `u16` | auto-fill | Optional fixed column width; omit to fill available width. |
| `multiline` | `bool` | `false` | `true` renders a multi-line text area (`Ctrl+Enter` soft-refreshes). |
| `height` | `u16` | `5` | Visible row height when `multiline=true`. |
| `scrollbar` | `bool` | `true` | Shows a vertical scrollbar when `multiline=true`. |
| `masked` | `bool` | `false` | Masks typed characters with `*` (for passwords/PINs). |

#### `{radio:...}` — Single-Choice Option Group
```text
{radio: favLang: "Bash": "Python": "JavaScript"}
{radio: id="favLang": default="Python": layout="horizontal": "Bash": "Python": "JavaScript"}
```

| Attribute | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` *(or 1st positional)* | `string` | *(required)* | Identifier exported as an environment variable containing the selected option's text. |
| `default` | `string` | 1st option | Initially selected option label. |
| `layout` | `"vertical"` \| `"horizontal"` | `"vertical"` | Stacks options vertically or renders them on one row. |
| `"Option 1": "Option 2"` | `string...` | *(required)* | Quoted option labels. |

#### `{checkbox:...}` — Boolean Toggle
```text
{checkbox: includeHost: "Include hostname in summary": true}
{checkbox: id="includeHost": label="Include hostname": checked=false}
```

| Attribute | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `id` *(or 1st positional)* | `string` | *(required)* | Identifier exported as `"true"` or `"false"`. |
| `label` / `text` *(or 2nd positional)* | `string` | `""` | Visible text shown next to `[x]` / `[ ]`. |
| `default` / `checked` *(or 3rd positional)* | `bool` | `false` | Initial checked state. |

#### `{id:<name>}` — Live Data Interpolation
- In **Markdown text**, `{id:guestName}` displays the current value of `guestName` and refreshes live whenever the user presses `Enter`/`Tab` in an input, toggles a radio/checkbox, or runs a script that calls `--ui-rpc-set-var`.
- Escape a literal brace sequence with double braces: `{{id:guestName}}`.

#### `{button:...}` — Action & Navigation Buttons
Multiple `{button:...}` macros on the same line render side-by-side and replace the default `[ OK ]` footer button.

```text
{button: type="action": text="Calculate": action="calcBlock": args="--mode fast '{id:guestName}'"}
{button: type="clipboard-copy": text="Copy Result": data="Result: {id:result}"}
{button: type="submit": text="Continue": action="saveBlock"}
{button: type="cancel"}
```

| Attribute | Values / Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `type` | `submit`, `ok`, `action`, `back`, `forward`, `clipboard-copy`, `cancel` | `submit` | Button role (`submit`/`ok` advance past `{page}` or close exit `0`; `action` stays on current page; `back`/`forward` change pages; `clipboard-copy` copies `data`; `cancel` closes exit `1`). |
| `action` | `<blockId>`, `"{back}"`, `"{forward}"` | none | Reserved `bashmenu-<lang>: id="<blockId>"` script to run when pressed. |
| `args` | `string` | none | Shell-tokenized positional CLI arguments passed as `argv` (`$1`, `$2`, ...) with per-token `{id:...}` expansion. |
| `data` | `string` | none | Payload copied to the clipboard by `type="clipboard-copy"` (supports `{id:...}` and static placeholders). |
| `page` | `<pageId>` | none | Jumps directly to `{page: id="<pageId>"}` after running optional `action`. |
| `text` / `label` | `string` | Role default | Custom visible button label (`Submit`, `OK`, `Run`, `Back`, `Next`, `Copy`, `Cancel`). |

#### `{run:...}` — Auto-Run Hook Before Page Load
```text
{run: initBlock}
{run: initBlock: args="--env prod"}
```
Runs the reserved script `initBlock` **once** before its page renders. If the script exits non-zero, BashMenu displays both an error toast and a warning banner at the top of the page.

#### `{page}` / `{page:...}` / `{clear}` — Multi-Page Navigation
```text
{page}
{page: id="summary": title="Final Summary"}
```
Splits a document into sequential pages while preserving all `{id:...}` values across pages (`{clear}` is a backwards-compatible alias for `{page}`).

---

## 4. UI-RPC Command Reference (`BASHMENU_BIN`)

Every `bashmenu-<lang>` script receives:
- **`BASHMENU_BIN`** — Path to the running `bashmenu` executable.
- **`BASHMENU_IPC_SOCK`** — Unix socket path (automatically read by `BASHMENU_BIN`).
- **Form variables** — One environment variable per widget `id`.
- **Positional `argv`** — Any tokens passed via `args="..."`.

| Command | Arguments | Behavior | Output & Exit Code |
| :--- | :--- | :--- | :--- |
| `--ui-rpc-set-var` | `<id> <value>` | Writes `<value>` into `{id:<id>}` and updates any matching widget live. | Exit `0` on success. |
| `--ui-rpc-toast` | `<seconds> <text>` | Shows a non-blocking toast (`""` for default duration). | Exit `0`. |
| `--ui-rpc-message` | `<title> <text>` | Opens a centered popup message modal with `OK` and `[X]`. | Exit `0` on OK, `1` on Esc/`[X]`. |
| `--ui-rpc-param` | `<title> <prompt> <default> <masked>` | Opens a text input popup (`masked`: `"1"` for password, `"0"` for normal). | Prints user input to `stdout`; Exit `0` on Enter, `1` on Esc/Cancel. |
| `--ui-rpc-placeholder` | `<template>` | Expands static BashMenu placeholders (`{user}`, `{host}`, `{version}`). | Prints expanded string to `stdout`; Exit `0`. |
| `--ui-rpc-clipboard-copy` | `<text>` | Copies `<text>` to the system clipboard and displays a confirmation toast. | Exit `0`. |

---

## 5. Complete Working Examples (Full Runnable Documents)

Each example below is a **complete, copy-pasteable iMarkdown file** (frontmatter + script block + calling Markdown form). Save any of them as `demo.md` and run `bashmenu --imarkdown demo.md`.

### 5.1 Bash (`bashmenu-bash`)

`````markdown
---
title: Lucky Number — Bash
width: 75%
height: 65%
interactive: true
---

````bashmenu-bash: id="greet"
#!/usr/bin/env bash
NUM=$("$BASHMENU_BIN" --ui-rpc-param "Quick Question" "Pick a lucky number:" "7" "0") || exit 0
"$BASHMENU_BIN" --ui-rpc-set-var "result" "Hi $studentName! Your lucky number is $NUM (arg: ${1:-none})."
"$BASHMENU_BIN" --ui-rpc-toast "3" "Updated from Bash!"
````

# Lucky Number Demo (Bash)

Enter your name: {input: id="studentName": default="{user}": width=28}

**Live result:** `{id:result}`

{button: type="action": text="Pick Number": action="greet": args="bash-demo"}    {button: type="submit": text="Summary"}    {button: type="cancel"}

{page: id="summary": title="Summary — Bash"}

# All Done!

- **Student:** {id:studentName}
- **Result:** {id:result}

{button: type="back"}    {button: type="ok": text="Close"}
`````

### 5.2 Python (`bashmenu-python`)

`````markdown
---
title: Lucky Number — Python
width: 75%
height: 65%
interactive: true
---

````bashmenu-python: id="greet"
import os, subprocess, sys

bm = os.environ["BASHMENU_BIN"]
name = os.environ.get("studentName", "Friend")
tag = sys.argv[1] if len(sys.argv) > 1 else "none"

res = subprocess.run(
    [bm, "--ui-rpc-param", "Quick Question", "Pick a lucky number:", "7", "0"],
    capture_output=True,
    text=True,
)
if res.returncode != 0:
    raise SystemExit(0)  # User pressed Esc / Cancel

num = res.stdout.strip()
msg = f"Hi {name}! Your lucky number is {num} (arg: {tag})."
subprocess.run([bm, "--ui-rpc-set-var", "result", msg], check=False)
subprocess.run([bm, "--ui-rpc-toast", "3", "Updated from Python!"], check=False)
````

# Lucky Number Demo (Python)

Enter your name: {input: id="studentName": default="{user}": width=28}

**Live result:** `{id:result}`

{button: type="action": text="Pick Number": action="greet": args="python-demo"}    {button: type="submit": text="Summary"}    {button: type="cancel"}

{page: id="summary": title="Summary — Python"}

# All Done!

- **Student:** {id:studentName}
- **Result:** {id:result}

{button: type="back"}    {button: type="ok": text="Close"}
`````

### 5.3 JavaScript / Node.js (`bashmenu-javascript`)

`````markdown
---
title: Lucky Number — JavaScript
width: 75%
height: 65%
interactive: true
---

````bashmenu-javascript: id="greet"
const { execFileSync } = require("child_process");

const bm = process.env.BASHMENU_BIN;
const name = process.env.studentName || "Friend";
const tag = process.argv[2] || "none";

let num;
try {
  num = execFileSync(
    bm,
    ["--ui-rpc-param", "Quick Question", "Pick a lucky number:", "7", "0"],
    { encoding: "utf8" }
  ).trim();
} catch {
  process.exit(0); // User pressed Esc / Cancel
}

const msg = `Hi ${name}! Your lucky number is ${num} (arg: ${tag}).`;
execFileSync(bm, ["--ui-rpc-set-var", "result", msg]);
execFileSync(bm, ["--ui-rpc-toast", "3", "Updated from JavaScript!"]);
````

# Lucky Number Demo (JavaScript)

Enter your name: {input: id="studentName": default="{user}": width=28}

**Live result:** `{id:result}`

{button: type="action": text="Pick Number": action="greet": args="js-demo"}    {button: type="submit": text="Summary"}    {button: type="cancel"}

{page: id="summary": title="Summary — JavaScript"}

# All Done!

- **Student:** {id:studentName}
- **Result:** {id:result}

{button: type="back"}    {button: type="ok": text="Close"}
`````

### 5.4 Perl (`bashmenu-perl`)

`````markdown
---
title: Lucky Number — Perl
width: 75%
height: 65%
interactive: true
---

````bashmenu-perl: id="greet"
use strict;
use warnings;

my $bm   = $ENV{BASHMENU_BIN};
my $name = $ENV{studentName} // "Friend";
my $tag  = $ARGV[0] // "none";

open(my $fh, "-|", $bm, "--ui-rpc-param", "Quick Question", "Pick a lucky number:", "7", "0")
    or exit 0;
my $num = do { local $/; <$fh> } // "";
close($fh);
exit 0 if $? != 0;
chomp($num);

my $msg = "Hi $name! Your lucky number is $num (arg: $tag).";
system($bm, "--ui-rpc-set-var", "result", $msg);
system($bm, "--ui-rpc-toast", "3", "Updated from Perl!");
````

# Lucky Number Demo (Perl)

Enter your name: {input: id="studentName": default="{user}": width=28}

**Live result:** `{id:result}`

{button: type="action": text="Pick Number": action="greet": args="perl-demo"}    {button: type="submit": text="Summary"}    {button: type="cancel"}

{page: id="summary": title="Summary — Perl"}

# All Done!

- **Student:** {id:studentName}
- **Result:** {id:result}

{button: type="back"}    {button: type="ok": text="Close"}
`````

### 5.5 PHP (`bashmenu-php`)

If you omit `<?php` at the top of a `bashmenu-php` block, BashMenu prepends `<?php` automatically.

`````markdown
---
title: Lucky Number — PHP
width: 75%
height: 65%
interactive: true
---

````bashmenu-php: id="greet"
$bm   = getenv("BASHMENU_BIN");
$name = getenv("studentName") ?: "Friend";
$tag  = $argv[1] ?? "none";

$cmd = escapeshellarg($bm) . ' --ui-rpc-param "Quick Question" "Pick a lucky number:" "7" "0"';
$output = [];
$code = 0;
exec($cmd, $output, $code);
if ($code !== 0) {
    exit(0);
}
$num = trim(implode("\n", $output));

$msg = "Hi $name! Your lucky number is $num (arg: $tag).";
exec(escapeshellarg($bm) . ' --ui-rpc-set-var result ' . escapeshellarg($msg));
exec(escapeshellarg($bm) . ' --ui-rpc-toast 3 "Updated from PHP!"');
````

# Lucky Number Demo (PHP)

Enter your name: {input: id="studentName": default="{user}": width=28}

**Live result:** `{id:result}`

{button: type="action": text="Pick Number": action="greet": args="php-demo"}    {button: type="submit": text="Summary"}    {button: type="cancel"}

{page: id="summary": title="Summary — PHP"}

# All Done!

- **Student:** {id:studentName}
- **Result:** {id:result}

{button: type="back"}    {button: type="ok": text="Close"}
`````

---

## 6. Supported Interpreters & Custom Languages

BashMenu resolves `bashmenu-<lang>` using this built-in alias table:

| Fence Tag | Interpreter Resolution Order | Temp File Extension |
| :--- | :--- | :--- |
| `bashmenu-bash` | `/bin/bash`, `bash` | `.sh` |
| `bashmenu-sh` | `/bin/sh`, `sh` | `.sh` |
| `bashmenu-zsh` | `zsh` | `.zsh` |
| `bashmenu-fish` | `fish` | `.fish` |
| `bashmenu-py`, `bashmenu-python`, `bashmenu-python3` | `python3`, `python` | `.py` |
| `bashmenu-js`, `bashmenu-javascript`, `bashmenu-node` | `node`, `nodejs` | `.js` |
| `bashmenu-mjs`, `bashmenu-cjs` | `node`, `nodejs` | `.mjs` / `.cjs` |
| `bashmenu-ts`, `bashmenu-typescript` | `tsx`, `ts-node`, `bun`, `node` | `.ts` |
| `bashmenu-pl`, `bashmenu-perl` | `perl` | `.pl` |
| `bashmenu-php` | `php` *(auto-adds `<?php` if omitted)* | `.php` |
| `bashmenu-rb`, `bashmenu-ruby` | `ruby` | `.rb` |
| `bashmenu-lua` | `lua`, `luajit` | `.lua` |
| `bashmenu-awk` | `awk -f` | `.awk` |
| `bashmenu-pwsh`, `bashmenu-powershell` | `pwsh`, `powershell` | `.ps1` |
| `bashmenu-r`, `bashmenu-rscript` | `Rscript` | `.R` |

### Running Any Other Language
- **Interpreter on `$PATH`:** Any safe language tag (`^[a-zA-Z0-9_.+-]+$`, no slashes or `..`) automatically looks up `<lang>` in `$PATH` and runs `<lang> <temp_script> [args...]`.
- **Direct `#!` shebang execution:** For any custom tag not in the table above, if line 1 starts with `#!`, BashMenu sets mode `0700` on the temp file and executes it directly.

---

## 7. Best Practices & Troubleshooting

- **Always handle cancellation on `--ui-rpc-param`:** Pressing `Esc` in an input popup returns exit code `1`. Check the exit status (or catch the error in `try/catch`) so your script exits cleanly.
- **Avoid shell injection:** Prefer array-based subprocess calls (`subprocess.run([bm, ...])`, `execFileSync(bm, [...])`, `system($bm, ...)`) rather than building shell command strings, so quotes and spaces in user input are always safe.
- **Missing interpreter errors:** If a document uses `bashmenu-ruby` on a machine without Ruby installed, BashMenu displays a clear error banner and toast (`Interpreter for 'bashmenu-ruby' not found in PATH`).
- **Mixing languages in one document:** Each `bashmenu-<lang>: id="..."` block is independent — you can use `bashmenu-python` for one button, `bashmenu-bash` for `{run:...}`, and `bashmenu-javascript` for another button in the very same `.md` file!
