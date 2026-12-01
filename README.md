# BashMenu-RS

[![Release](https://img.shields.io/github/v/release/HappyAmos/bashmenu-rs?label=Release)](https://github.com/HappyAmos/bashmenu-rs/releases/latest)
[![Rust Application](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/rust-app.yml/badge.svg)](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/rust-app.yml)
[![ShellCheck](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/shellcheck-app.yml/badge.svg)](https://github.com/HappyAmos/bashmenu-rs/actions/workflows/shellcheck-app.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

> Fast terminal menu system, cheat sheet and markdown pager, interactive markdown engine in **Rust + Bash scripting** using **Ratatui** and **Crossterm**.

---
![Bashmenu Preview](assets/images/bashmenu.gif)

---

## What On Earth Is This?

This started as a Bash menu script to create reproducible installs for my homelab, then a Python version, then a Rust version. While I throw as much as I can at it, it should be considered to be in an alpha state. In addition to being a script launcher, over time I've incorporated a built-in text editor (because why not), a visual theme editor, a keyboard shortcuts editor (default is a `<ctrl>` + `<space>` leader key then a shortcut key), visual menu editor, custom pager that does a decent job of rendering basic Markdown in a terminal, cheatsheet management tool (list, search, etc.) which uses the built-in pager tool to display Markdown, an interactive Markdown engine that can be used to easily create forms (works with bash scripting), and a collection of small utility scripts.

BM uses `{}` brackets to include environment variables, custom scripts, dynamic data, etc. All `{}` placeholders/macros may be used in scripts, commands, status gutter, plug-ins, etc. View [bashmenu.md](assets/bashmenu.md) for more details on the included placeholders/macros.

Installation is fairly simple if you already have Rust installed. Just clone this Github repository, then run the install.sh script. The script copies binaries and symlinks to ~/.local/bin/. Configuration files are stored in ~/.config/bashmenu, while cache is installed in ~/.cache/bashmenu. A utility script is included in the repository root, uninstall.sh, that removes binaries, symlinks, and cache from ~/.local/bin, ~/.config/bashmenu, and ~/.cache/bashmenu, respectively. The repository is not removed when uninstalling.

I welcome contributors to help find bugs, do multi-platform testing, write translations, provide feedback, etc.

- **Interactive Companion Tool Suite**:
  - `bashmenu` (`bm`): Main interactive menu system with nested submenus. Also acts as the engine for interactive markdown.
  - `menuedit`: Visual menu tree editor with add/edit/delete/move actions and type mutation.
  - `shortcutedit`: Visual keyboard shortcuts and leader chord editor.
  - `themeedit`: Visual theme & palette editor with 2D 256-color picker, CP437 ASCII picker, and split-screen live preview.
  - `bashedit`: Terminal text editor with universal clipboard, limited syntax highlighting and auto-indent.
  - `bmpager`: Terminal pager with markdown parsing, code block framing, hyperlinks, limited image (half-block) support, soft word wrap and shortcuts to edit.
  - `cheat`: CLI Markdown cheatsheet search engine and viewer.
  - `ymlcheck`: Standalone YAML schema validator and configuration linter.

---

## Installation

### Prerequisites
- Linux, macOS, Windows, FreeBSD, or WSL.
- Rust toolchain (1.80+ recommended): [https://rustup.rs](https://rustup.rs)

### Quick Install
```bash
git clone https://github.com/HappyAmos/bashmenu-rs.git
cd bashmenu-rs
./install.sh
```

The installer builds all workspace binaries in release mode and installs them to `$HOME/.local/bin` (or `/usr/local/bin` if running as root).

As of now, the only installation method is via cloning the repo.

---

## Quick Start

Launch the main menu:
```bash
bashmenu
# or using the quick shortcut:
bm
```

Launch companion tools directly:
```bash
# Validate configuration, theme, menu, and shortcut files
ymlcheck --config bashmenu.yml
ymlcheck --themes bashmenu.themes
ymlcheck --menu bashmenu.mnu
ymlcheck --shortcuts shortcuts.yml

# Edit menu hierarchy
menuedit -f bashmenu.mnu

# Edit keyboard shortcuts and leader chords
shortcutedit -f shortcuts.yml

# Edit themes and palettes with split-screen live preview
themeedit -t dracula

# Edit text files with crash recovery
bashedit script.sh

# Page markdown documents or files with clickable hyperlinks
bmpager --markdown README.md

# Search and view cheatsheets (none included)
cheat rust
```
---
# Take a tour!

![Main Menu](assets/images/main-menu.png)

First, you get a main menu, preconfigured with some default options. If you don't
like the options built-in, you can easily delete them in menu edit (hint: press F4 to launch it)
From this screen you can see the help gutter, configurable status gutter, and a sample plug-in
displaying the [On This Day](https://today.zenquotes.io) article.

![Status Gutter](assets/images/status-gutter.png)

This is a popup single line text modal to change the value of the status gutter visible in the
bottom right of the image. Bashmenu uses a lot of placeholder/macros such as {user}, or
{battery} to create shortcuts to useful information. Placeholders and macros are used 
everywhere in bashmenu. In bashedit, and other locations throughout the suite you'll 
find handy popup reference modals. You may also notice the use of BBCode in the 
gutter as well! Pretty much wherever text is displayed, or can be configured, you can use
placeholders and bbcode.

![Notebooks](assets/images/notebook.png)

This is a notebook. Notebooks are just yaml files. Notebooks can hold as many individual
notes as you like, and you can have as many notebooks as you want. Notes use markdown
for formatting. When you first open a note, it's in View mode, where you can interact
with checkboxes, if you use it like a TODO list. You can press <e> to open the note
editor.

![BashEdit](assets/images/bashedit-syntax.png)

This is BashEdit, a built-in text editor, it's pretty simple, but easy to theme, and
comes with a couple of useful shortcuts such as an ASCII reference, list of built-in 
placeholders and macros, markdown reference. Being an editor, it includes auto-indent,
a whitespace visibility toggle, tab-to-spaces, word wrap, multi-tab workspace and a 
hot-key to launch the built-in pager (bmpager), to preview rendered markdown. 
bashmenu supports common ctrl+c, ctrl+v, ctrl+x, ctrl + z, ctrl + y keyboard
shortcuts.

![Interactive Markdown Form](assets/images/interactive-markdown-form.png)

This is an example of an interactive markdown form. Basically, it's markdown
formatted, with built in hooks to bash scripts, in the same document. Bashmenu
is the binary responsible for rendering the forms, and it can be utilized outside 
of the menu itself.

![Shortcuts](assets/images/shortcuts.png)

If you don't like the preconfigured keyboard shortcuts, you can always change them.
By default <F9> will launch the keyboard shortcuts editor, where you can configure
them however you like. You can use shortcuts to launch iMarkdown forms, applications,
run scripts, or whatever you fancy.

![Popup Shell](assets/images/popup-shell.png)

You can launch shell scripts or commands in a couple different ways. First, a full
screen console, that can optionally pause on script/command completion. Second, you
can launch a script in a popup modal in two different ways. First, streaming mode, 
where the command runs in the background and it's output is printed to the popup
form, Fine for quick running scripts, such as `hostname -I`. The second popup 
terminal modal is basically a small terminal running in your terminal. 

![MenuEdit](assets/images/menuedit.png)

MenuEdit is what makes it so easy to create menu entries. Launch custom forms, scripts,
applications, whatever you like! The image above is the menu entry for the lspci 
command that's displayed in the previous image. Like nerd-fonts? Bashmenu uses
{nf:>:#f08ae} = {nf:ascii_fallback: #nerdfont} formatted placeholders to display them.
Don't know any of the nerdfont hexcodes off hand? There's a script you can launch
right from the popup window in the image above, by pressing F4 to do a simple 
search!

![ThemeEdit](assets/images/themeedit.png)

ThemeEdit makes it super simple to modify existing themes or create your own from
scratch. You can even load an image, and have the theme auto populate color
settings utilizing colors in the image. The editor breaks the suite down into
tabs (cycle using tab). All tabs (applications they represent) derive their
basic color theme from the main menu theme (tab: 1). Each tab allows you to 
override any element. If you aren't sure what element goes to what color token,
just click on it with your mouse! The associated color token will auto-focus.

![Settings](assets/images/settings.png)

Bashmenu comes preconfigured with some default settings, but you are free to tweak
as you like. Options & Settings is where you'll find a lot of convenient 
shortcuts to different settings. One of the great things about bashmenu is it's 
ability to load and save data straight to it's yaml configuration files, just
by referencing it's location in the yaml file, i.e., {settings.marquee_speed}.
Every settings option is just a standard menu item. From in MenuEdit you press <e> 
on any selected item to open up the properties editor for each item.

![Multiple Configurations](assets/images/multi-config.png)

You don't have any configuration files when you first clone bashmenu, but there's a 
skeleton file location in the cloned repo directory in the defaults folder. If 
you run ./install.sh in the cloned repo, an automated installer will run the 
Rust/Cargo build process, install the binaries to /.local/bin by default, and
copy the default configuration files to ~/.config/bashmenu. If you run 
bashmenu from any location after installation, it will load your configuration
found in ~/.config/bashmenu. If you run it with the --local parameter, it will
look for configuration files in your current directory. This makes it possible 
to have multiple configurations on the same machine. If you run bashmenu with the
--local parameter in a directory that contains no configuration files at all, a 
wizard will pop-up asking if you'd like to load a basic configuration from the
repositories defaults folder. If you specify no, you will be graced with bare 
minimum configuration files, with the exception of the Options & Settings
submenu, help, and exit. 

![BMPager](assets/images/bmpager.png)

BMPager is a streaming/file pager. You can pipe commands into it, use it to read 
text files, and with the --markdown flag, you can even render markdown with it.
Up, down, page up, page down navigation, and clickable links, and keyboard 
shortcut to edit the currently loaded file. 

![Cheat](assets/images/cheat-pager.png)

Cheat, is basically a wrapper for bmpager. It's a command line tool to search
a directory you keep your cheatsheets in for either a file name, or a cheatsheet
with a yaml frontmatter tag. 

---

## Architecture

The project is structured as a multi-crate Cargo workspace:

```
crates/
├── bashmenu-core/    # Shared data models (Serde), macro engine, glyphs, plugin runner, notebooks
├── bashmenu-tui/     # Reusable Ratatui widgets, custom borders, modals, wallpaper, transitions, fb
├── bashmenu-cli/     # Main 'bashmenu' binary
├── ymlcheck-cli/     # Standalone 'ymlcheck' validator binary
├── menuedit-cli/     # Visual 'menuedit' and 'shortcutedit' binaries
├── themeedit-cli/    # Visual 'themeedit' palette editor binary
├── bashedit-cli/     # Terminal 'bashedit' text editor binary
├── bmpager-cli/      # Native terminal 'bmpager' markdown pager binary
└── cheat-cli/        # Interactive 'cheat' cheatsheet lookup binary
```

For full architectural details, see [ARCHITECTURE.md](ARCHITECTURE.md).  
For the complete user manual and specification, see [assets/bashmenu.md](assets/bashmenu.md).

---

## Development & Contributing

We welcome contributions! Please read our [Contributing Guide](CONTRIBUTING.md) to learn about our development workflow and architecture invariants.

You can run common developer tasks using the included `Makefile`:
```bash
# Run formatting, clippy, and shellcheck linters
make check

# Run the full pre-commit verification suite
make verify

# Run all unit and integration tests
make test
```

---

## Community & Security

- **Contributing Guide:** See [CONTRIBUTING.md](CONTRIBUTING.md) for developer setup and PR guidelines.
- **Translations & Localization:** Want to translate BashMenu into your native language? See the [Translation Quick-Start Guide](TRANSLATIONS.md) (no coding required!).
- **Code of Conduct:** Please review our [Community Guidelines](CODE_OF_CONDUCT.md) for participation standards.
- **Security Policy:** To report security concerns privately, please consult our [Security Policy](SECURITY.md).