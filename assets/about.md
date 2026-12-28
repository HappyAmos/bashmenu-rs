---
title: Current Bashmenu Environment
---
| Information | Value |
| :--- | :--- |
| Version | {version} |
| Build | {build} |
| Color Mode | {color_mode} |
| TTY Mode | {tty_mode} |
| OS | {command:echo "$(grep -m1 '^PRETTY_NAME=' /etc/os-release 2>/dev/null | cut -d'"' -f2 || sw_vers -productName 2>/dev/null || uname -s)"} |
| Terminal | {command: {scripts_dir}/get_term_em.sh} |
| gpm Installed: | {installed: gpm} |
| {user} in `input` | {usergroup:group="input"} |
| Rust | {command: echo $(printf '%s' "$(rustc --version)")} |
| Theme | {theme} |
| Layout | {layout} |
| Home | {home} |
| Repo Dir | {dev_dir} |
| Defaults Dir | {defaults_dir} |
| Config Dir | {config_dir} |
| bashmenu.yml | {bashmenu_yml} |
| bashmenu.mnu | {bashmenu_mnu} |
| bashmenu.themes | {bashmenu_themes} |
| shortcuts.yml | {shortcuts_yml} |
| cheat.yml | {cheat_yml} |
| Assets Dir | {assets_dir} |
| Fonts Dir | {fonts_dir} |
| IMH Dir | {imh_dir} |
| Layouts Dir | {layouts_dir} |
| Notebooks Dir | {notebooks_dir} |
| Plugins Dir | {plugins_dir} |
| Scripts Dir | {scripts_dir} |
| Templates Dir | {templates_dir} |