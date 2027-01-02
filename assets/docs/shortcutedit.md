# shortcutedit

<a id="index"></a>
## Index

- [← Documentation Index](index.md)
- [Overview](#overview)
- [Command-Line Options](#cli-options)
- [Editing Shortcuts and Leader Chords](#editing)
- [Reserved Keys and Validation Rules](#validation)
- [Built-In Action Macros](#builtin-actions)
- [Related Documentation](#related)

---

<a id="overview"></a>
## Overview

`shortcutedit` is the standalone visual editor for `shortcuts.yml`. It
provides the same interface as `menuedit --shortcuts` and lets you inspect,
add, edit, reorder, enable, or disable keyboard shortcuts and leader-key
chords without editing YAML by hand.

![Preview of ShortcutEdit](../images/shortcuts.png)

```bash
shortcutedit
```

---

<a id="cli-options"></a>
## Command-Line Options

| Flag | Value | Description |
| :--- | :--- | :--- |
| `-f`, `--file` | `<FILE>` | Path to `shortcuts.yml` file. |
| `--local` | — | Load and save in current directory. |
| `--repo` | — | Load and save in repository `defaults/`. |
| `--layout` | `<NAME>` | HTML layout template name (`shortcutedit` or custom). |
| `-L`, `--locale` | `<CODE>` | Override active display locale. |
| `-N`, `--no-save` | — | Load config normally, but block all saves (`BASHMENU_NO_SAVE=1`). |
| `-h`, `--help` | — | Print help information and exit. |
| `-V`, `--version` | — | Print version and build channel (`<version> \| Weekly\|Nightly\|Testing\|Dev: <sha>`) and exit. |

---

<a id="editing"></a>
## Editing Shortcuts and Leader Chords

`shortcutedit` supports two binding styles:

- **Direct key combos:** Function keys (e.g., `F1`, `F10`, `F12`) or
  modifier combinations (e.g., `ctrl+g`, `alt+t`).
- **Leader chords:** Two-stroke sequences starting with the configured
  `leader_key` (default `ctrl+space`), such as `<leader> t` or `<leader> g`.

You can capture keystrokes interactively, configure `leader_key`,
`leader_timeout_ms`, and `show_leader_hint` (which animates open and closed
using `settings.modal_animation` and `settings.modal_animation_speed`), and
toggle whether each entry appears in the `bashmenu` help gutter
(`show_in_gutter`). Newly created
entries in `shortcutedit` default to `show_in_gutter: false`; toggling
`[x] Show in Gutter` (or setting `show_in_gutter: true` in `shortcuts.yml`)
opts `<leader>` chords into the help gutter, where they render as
`[<L> <KEY>]`. For `command` and `script` shortcuts, choose from four
execution modes (`Console` `[CON]`, `bm-kitty` /
`bm-kitty Console (Kitty Graphics / FB0)` `[KTY]` saved as `kitty_console`,
`Streaming` `[STR]`, and `Interactive` `[INT]`).

Press `F1` or `?` (or click `[F1] Help` in the bottom gutter) to open
`shortcutedit.md` in `bmpager` (falling back to the built-in help modal
if `bmpager` fails to launch). Press `Ctrl+P` to open the Placeholders &
Macros reference.

![Preview of leader/capture](../images/shortcuts-leader-capture.png)

---

<a id="validation"></a>
## Reserved Keys and Validation Rules

`shortcutedit` normalizes key syntax (for example, `C-t` or `<Ctrl+T>` to
`ctrl+t`, and `leader+t` to `<leader> t`) and blocks invalid bindings:

- `F11` is reserved for operating system fullscreen and cannot be bound.
- Unmodified single characters cannot be bound as direct shortcuts (use a
  modifier or `<leader>` chord instead).
- Core navigation keys (`Up`, `Down`) cannot be reassigned.

---

<a id="builtin-actions"></a>
## Built-In Action Macros

When a shortcut uses `type: builtin`, its `action` can reference any of the
21 built-in BashMenu actions:

`{help}`, `{theme_picker}`, `{layout_picker}`, `{note_layout_picker}`,
`{mouse_settings}`, `{calculator}` (`{calc}` alias in menus), `{clock}`,
`{sync}`, `{text_editor}`, `{menu_editor}`, `{refresh}`, `{keys_toggle}`,
`{user_gutter}`, `{theme_editor}`, `{shortcut_editor}`, `{env}`, `{back}`,
`{select}`, `{toggle_gutter}`, `{export_config}`, and `{import_config}`.

`defaults/shortcuts.yml` ships `<leader> s` bound to `{sync}` with
`enabled: false` and `show_in_gutter: false` so you can enable manual profile
sync whenever `bmserver` is configured (see [bmserver.md](bmserver.md)).

Use `type: builtin` with `{theme_picker}`, `{layout_picker}`, or
`{note_layout_picker}` to open the theme or HTML layout pickers and save your
choice to `bashmenu.yml`.

---

<a id="related"></a>
## Related Documentation

- [schema.md — `shortcuts.yml`](schema.md#shortcuts-yml)
- [layouts.md — HTML Layouts Reference](layouts.md)
- [menuedit.md — `menuedit`](menuedit.md)
