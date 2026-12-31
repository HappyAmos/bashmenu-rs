use bashmenu_core::{
    format_icon_slot, full_file_location, interpolate_placeholders, load_config, BashMenuConfig,
    MacroContext,
};
use std::path::Path;
use unicode_width::UnicodeWidthStr;

#[test]
fn test_status_gutter_interpolation() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let themes_fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.themes");
    let config = load_config(fixture).expect("load config");
    let themes = bashmenu_core::load_themes(themes_fixture).expect("load themes");

    let mut ctx = MacroContext::new(&config);
    ctx.window_width = 100;
    ctx.screen_width = 100;

    let template = config
        .resolve_status_gutter(themes.get(&config.theme))
        .expect("status gutter template");
    let interpolated = interpolate_placeholders(template, &ctx);

    // Gutter template: '| Theme: {theme} | {user} | Battery: ... | {user.localip} | [b]{date_time_24_short}[/b]'
    assert!(
        interpolated.contains(&format!("Theme: {}", config.theme)),
        "Theme should be interpolated: {}",
        interpolated
    );
    assert!(
        !interpolated.contains("{theme}"),
        "Raw placeholder should be resolved: {}",
        interpolated
    );
}

#[test]
fn test_config_dir_and_short_alias() {
    let config = BashMenuConfig::default();
    let mut ctx = MacroContext::new(&config);
    ctx.config_dir = std::path::PathBuf::from("/etc/bashmenu_custom");

    let result = interpolate_placeholders("Path: {config_dir}/scripts", &ctx);
    assert_eq!(result, "Path: /etc/bashmenu_custom/scripts");

    let both = interpolate_placeholders("{config} == {config_dir}", &ctx);
    assert_eq!(both, "/etc/bashmenu_custom == /etc/bashmenu_custom");

    assert_eq!(
        interpolate_placeholders("{bashmenu_dir}", &ctx),
        "{bashmenu_dir}"
    );
}

#[test]
fn test_icon_slot_4_columns_strict_invariant() {
    // 2-column emoji (rocket, game, globe)
    for emoji in &["🚀", "🎮", "🌐"] {
        let slot = format_icon_slot(Some(emoji), true);
        assert_eq!(
            UnicodeWidthStr::width(slot.as_str()),
            4,
            "Emoji slot must occupy exactly 4 columns: {:?}",
            slot
        );
        assert!(
            slot.ends_with("  "),
            "Emoji slot must have 2 trailing spaces"
        );
    }

    // 1-column symbols (gear, info, hash)
    for sym in &["⚙", "ℹ", "#"] {
        let slot = format_icon_slot(Some(sym), true);
        assert_eq!(
            UnicodeWidthStr::width(slot.as_str()),
            4,
            "1-col symbol slot must occupy exactly 4 columns: {:?}",
            slot
        );
        assert!(
            slot.ends_with("   "),
            "Symbol slot must have 3 trailing spaces"
        );
    }

    // No icon
    let empty_slot = format_icon_slot(None, true);
    assert_eq!(
        UnicodeWidthStr::width(empty_slot.as_str()),
        4,
        "Empty icon slot must occupy exactly 4 columns"
    );
    assert_eq!(empty_slot, "    ");
}

#[test]
fn test_right_aligned_bracket_placeholders_expansion() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let mut config = load_config(fixture).expect("load config");
    config.settings.ping_target = Some("1.1.1.1".to_string());
    config.settings.check_for_updates = Some(false);
    config.settings.nerd_font_width = Some("auto".to_string());
    config.settings.tab_to_spaces = Some(true);
    config.settings.tabstop = Some(4);
    config.settings.pager_editor = Some("vim".to_string());
    config.settings.refresh_interval =
        Some(serde_json::Value::Number(serde_json::Number::from(10)));
    config.user.insert(
        "postal_code".to_string(),
        serde_json::Value::String("49079".to_string()),
    );

    let mut ctx = MacroContext::new(&config);
    ctx.config_dir = std::path::PathBuf::from("/home/user/.config/bashmenu");

    let test_cases = vec![
        (
            "Configure Ping Target [{settings.ping_target}]",
            "Configure Ping Target [1.1.1.1]",
        ),
        (
            "Enable Automatic Updates (git pull) [{settings.check_for_updates}]",
            "Enable Automatic Updates (git pull) [false]",
        ),
        (
            "Nerd Font Display Width [{settings.nerd_font_width}]",
            "Nerd Font Display Width [auto]",
        ),
        (
            "Editor Tab to Spaces Mode [{settings.tab_to_spaces}]",
            "Editor Tab to Spaces Mode [true]",
        ),
        (
            "Editor Tabstop Distance [{settings.tabstop}]",
            "Editor Tabstop Distance [4]",
        ),
        (
            "Pager Text Editor [{settings.pager_editor}]",
            "Pager Text Editor [vim]",
        ),
        (
            "Status Gutter Refresh Rate [[{app.settings.refresh_interval}] seconds]",
            "Status Gutter Refresh Rate [[10] seconds]",
        ),
        (
            "Weather Location [{user.postal_code}]",
            "Weather Location [49079]",
        ),
        (
            "Notes [{notebooks_dir}/notes.yml]",
            "Notes [/home/user/.config/bashmenu/notebooks/notes.yml]",
        ),
    ];

    for (input, expected) in test_cases {
        let expanded = interpolate_placeholders(input, &ctx);
        assert_eq!(expanded, expected, "Failed for input: {}", input);
    }
}

#[test]
fn test_profile_and_editor_placeholders_expansion() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");

    let mut ctx = MacroContext::new(&config);
    ctx.home_dir = std::path::PathBuf::from("/home/testuser");

    let test_cases = vec![
        ("{bashrc}", "/home/testuser/.bashrc"),
        ("{bash_aliases}", "/home/testuser/.bash_aliases"),
        ("{vimrc}", "/home/testuser/.vimrc"),
        ("{nanorc}", "/home/testuser/.nanorc"),
        ("{zshrc}", "/home/testuser/.zshrc"),
        ("{zprofile}", "/home/testuser/.zprofile"),
        (
            "Edit .bashrc [{bashrc}]",
            "Edit .bashrc [/home/testuser/.bashrc]",
        ),
        (
            "Edit .bash_aliases [{bash_aliases}]",
            "Edit .bash_aliases [/home/testuser/.bash_aliases]",
        ),
        (
            "Edit .vimrc [{vimrc}]",
            "Edit .vimrc [/home/testuser/.vimrc]",
        ),
        (
            "{termux_properties}",
            "/home/testuser/.termux/termux.properties",
        ),
        ("{termux_storage}", "/home/testuser/storage"),
    ];

    for (input, expected) in test_cases {
        let expanded = interpolate_placeholders(input, &ctx);
        assert_eq!(expanded, expected, "Failed for input: {}", input);
    }

    // Verify 12-hour time placeholders are non-empty and expand
    let t12 = interpolate_placeholders("{time_12}", &ctx);
    assert!(
        t12.contains("AM") || t12.contains("PM"),
        "time_12 must include AM/PM: {}",
        t12
    );

    let dt12 = interpolate_placeholders("{date_time_12_short}", &ctx);
    assert!(
        dt12.contains("AM") || dt12.contains("PM"),
        "date_time_12_short must include AM/PM: {}",
        dt12
    );

    // Verify bashmenu.md expansion
    let help_action =
        interpolate_placeholders("{scripts_dir}/rich.sh {config_dir}/bashmenu.md", &ctx);
    assert!(help_action.ends_with("/bashmenu.md"));
    assert!(help_action.contains("/scripts/rich.sh"));
}

#[test]
fn test_dev_dir_placeholder_resolution() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");
    let ctx = MacroContext::new(&config);

    // dev_dir must be resolved to the repository root directory (where Cargo.toml with workspace resides)
    assert!(
        ctx.dev_dir.is_dir(),
        "ctx.dev_dir must exist and be a directory: {:?}",
        ctx.dev_dir
    );
    assert!(
        ctx.dev_dir.join("Cargo.toml").exists(),
        "ctx.dev_dir must contain Cargo.toml: {:?}",
        ctx.dev_dir
    );
    assert!(
        ctx.dev_dir.join("crates/bashmenu-core").exists(),
        "ctx.dev_dir must contain crates/bashmenu-core: {:?}",
        ctx.dev_dir
    );

    // Verify {dev_dir} and {dev} placeholders expand to ctx.dev_dir
    let dev_dir_expanded = interpolate_placeholders("{dev_dir}/scripts/weather.sh", &ctx);
    let expected = format!("{}/scripts/weather.sh", ctx.dev_dir.display());
    assert_eq!(dev_dir_expanded, expected);

    let dev_alias_expanded = interpolate_placeholders("{dev}/Cargo.toml", &ctx);
    let expected_alias = format!("{}/Cargo.toml", ctx.dev_dir.display());
    assert_eq!(dev_alias_expanded, expected_alias);

    // Verify {defaults} and {defaults_dir} placeholders expand to ctx.dev_dir/defaults
    let defaults_expanded = interpolate_placeholders("{defaults}/bashmenu.yml", &ctx);
    let expected_defaults = format!("{}/defaults/bashmenu.yml", ctx.dev_dir.display());
    assert_eq!(defaults_expanded, expected_defaults);

    let defaults_dir_expanded = interpolate_placeholders("{defaults_dir}/bashmenu.mnu", &ctx);
    let expected_defaults_dir = format!("{}/defaults/bashmenu.mnu", ctx.dev_dir.display());
    assert_eq!(defaults_dir_expanded, expected_defaults_dir);
    assert!(
        ctx.dev_dir.join("defaults/bashmenu.yml").is_file(),
        "ctx.dev_dir/defaults/bashmenu.yml must exist"
    );
}

#[test]
fn test_utc_seconds_and_command_placeholders() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");
    let mut ctx = MacroContext::new(&config);
    ctx.home_dir = std::path::PathBuf::from("/home/testuser");

    // 1. {utc_seconds} resolves to a valid positive Unix timestamp integer
    let utc_str = interpolate_placeholders("{utc_seconds}", &ctx);
    let ts: i64 = utc_str
        .parse()
        .expect("{utc_seconds} must parse as integer");
    assert!(ts > 1_700_000_000, "Timestamp should be recent: {}", ts);

    // 2. {command:<cmd>} executes via bash and trims output
    let cmd_out = interpolate_placeholders("Result: {command:printf 'hello_world'}", &ctx);
    assert_eq!(cmd_out, "Result: hello_world");

    // 3. {command:<cmd>} with nested placeholder inside command
    let nested_out = interpolate_placeholders("Home is {command:echo {home}}", &ctx);
    assert_eq!(nested_out, "Home is /home/testuser");
}

#[test]
fn test_cmd_alias_matches_command_placeholder() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let mut config = load_config(fixture).expect("load config");
    config.user.insert(
        "name".to_string(),
        serde_json::Value::String("bashmenu_tester".to_string()),
    );
    let mut ctx = MacroContext::new(&config);
    ctx.home_dir = std::path::PathBuf::from("/home/testuser");

    let cmd_out = interpolate_placeholders("Out: {command:printf 'alias_ok'}", &ctx);
    let alias_out = interpolate_placeholders("Out: {cmd:printf 'alias_ok'}", &ctx);
    assert_eq!(cmd_out, "Out: alias_ok");
    assert_eq!(alias_out, cmd_out);

    let nested_cmd = interpolate_placeholders("{command:echo {user.name} {home}}", &ctx);
    let nested_alias = interpolate_placeholders("{cmd:echo {user.name} {home}}", &ctx);
    assert_eq!(nested_cmd, "bashmenu_tester /home/testuser");
    assert_eq!(nested_alias, nested_cmd);
}

#[test]
fn test_file_and_dir_picker_macros_and_modifiers() {
    use bashmenu_core::{
        apply_dir_picker_macros, apply_file_picker_macros, extract_picker_spec, MenuItem,
    };
    use std::path::PathBuf;

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");
    let mut ctx = MacroContext::new(&config);
    ctx.home_dir = PathBuf::from("/home/testuser");
    ctx.config_dir = PathBuf::from("/home/testuser/.config/bashmenu");

    // 1. Extract picker specs
    let spec1 = extract_picker_spec("cd {dir_picker_new} && opencode", &ctx, Some("~/github"))
        .expect("extract dir_picker_new");
    assert!(spec1.is_dir);
    assert!(spec1.is_new);
    assert_eq!(spec1.modifier, None);
    assert_eq!(spec1.start_dir, PathBuf::from("/home/testuser/github"));

    let spec2 = extract_picker_spec(
        "cat {file_picker:path:{config_dir}/scripts:name}",
        &ctx,
        None,
    )
    .expect("extract file_picker with path and modifier");
    assert!(!spec2.is_dir);
    assert!(!spec2.is_new);
    assert_eq!(spec2.modifier.as_deref(), Some("name"));
    assert_eq!(
        spec2.start_dir,
        PathBuf::from("/home/testuser/.config/bashmenu/scripts")
    );

    // 2. Apply file_picker modifiers (POSIX shell-quoted by default, :raw opt-in)
    let chosen_file = Path::new("/tmp/photos/vacation.png");
    assert_eq!(
        apply_file_picker_macros("open {file_picker}", chosen_file, Some(&ctx)),
        "open '/tmp/photos/vacation.png'"
    );
    assert_eq!(
        apply_file_picker_macros("open {file_picker:raw}", chosen_file, Some(&ctx)),
        "open /tmp/photos/vacation.png"
    );
    assert_eq!(
        apply_file_picker_macros("stem={file_picker:stem}", chosen_file, Some(&ctx)),
        "stem='/tmp/photos/vacation'"
    );
    assert_eq!(
        apply_file_picker_macros("name={file_picker:name}", chosen_file, Some(&ctx)),
        "name='vacation.png'"
    );
    assert_eq!(
        apply_file_picker_macros("base={file_picker:base}", chosen_file, Some(&ctx)),
        "base='vacation'"
    );
    assert_eq!(
        apply_file_picker_macros("dir={file_picker:dir}", chosen_file, Some(&ctx)),
        "dir='/tmp/photos'"
    );
    assert_eq!(
        apply_file_picker_macros("ext={file_picker:ext}", chosen_file, Some(&ctx)),
        "ext='.png'"
    );

    // 3. Apply dir_picker modifiers (POSIX shell-quoted by default, :raw opt-in)
    let chosen_dir = Path::new("/home/testuser/github/bashmenu-rs");
    assert_eq!(
        apply_dir_picker_macros("cd {dir_picker_new} && opencode", chosen_dir, Some(&ctx)),
        "cd '/home/testuser/github/bashmenu-rs' && opencode"
    );
    assert_eq!(
        apply_dir_picker_macros(
            "cd {dir_picker_new:raw} && opencode",
            chosen_dir,
            Some(&ctx)
        ),
        "cd /home/testuser/github/bashmenu-rs && opencode"
    );
    assert_eq!(
        apply_dir_picker_macros("folder={dir_picker:name}", chosen_dir, Some(&ctx)),
        "folder='bashmenu-rs'"
    );
    assert_eq!(
        apply_dir_picker_macros("parent={dir_picker:dir}", chosen_dir, Some(&ctx)),
        "parent='/home/testuser/github'"
    );
    assert_eq!(
        apply_dir_picker_macros("parent={dir_picker:parent}", chosen_dir, Some(&ctx)),
        "parent='/home/testuser/github'"
    );

    // 4. MenuItem helper methods
    let mut item = MenuItem {
        label: "OpenCode CLI".to_string(),
        command: Some("cd {dir_picker_new} && opencode".to_string()),
        action: Some("cd {dir_picker_new} && opencode".to_string()),
        start_dir: Some("~/github".to_string()),
        ..Default::default()
    };
    let item_spec = item.first_picker_spec(&ctx).expect("should find picker");
    assert!(item_spec.is_dir);
    assert!(item_spec.is_new);
    item.apply_picker_result(chosen_dir, true, Some(&ctx));
    assert!(item.first_picker_spec(&ctx).is_none());
    assert_eq!(
        item.command.as_deref(),
        Some("cd '/home/testuser/github/bashmenu-rs' && opencode")
    );
}

#[test]
fn test_shell_and_macro_injection_defense_issue_91() {
    use bashmenu_core::{
        apply_file_picker_macros, posix_shell_quote, shell_quote_for_context, MenuItem,
        MenuItemType,
    };
    use std::path::PathBuf;

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");
    let mut ctx = MacroContext::new(&config);
    ctx.home_dir = PathBuf::from("/home/testuser");
    ctx.config_dir = PathBuf::from("/home/testuser/.config/bashmenu");

    // 1. POSIX single-quote helper & quote-context preservation
    assert_eq!(
        posix_shell_quote("a'b $(id); rm -rf /"),
        "'a'\\''b $(id); rm -rf /'"
    );
    assert_eq!(
        shell_quote_for_context("echo {param}", 5, "$(id)"),
        "'$(id)'"
    );
    assert_eq!(
        shell_quote_for_context("echo '{param}'", 6, "it's $(id)"),
        "it'\\''s $(id)"
    );
    assert_eq!(
        shell_quote_for_context("echo \"hello {param}\"", 12, "$(id)"),
        "\"'$(id)'\""
    );

    // 2. {param} shell-escapes metacharacters by default; :raw opts out
    let mut cmd_item = MenuItem {
        label: "Ping".to_string(),
        command: Some("ping -c 1 {param:prompt=Host:} && echo {param:raw}".to_string()),
        ..Default::default()
    };
    cmd_item.apply_param_placeholder("127.0.0.1; touch /tmp/pwned");
    assert_eq!(
        cmd_item.command.as_deref(),
        Some("ping -c 1 '127.0.0.1; touch /tmp/pwned' && echo 127.0.0.1; touch /tmp/pwned")
    );

    // 3. Self-referential {param} input must not infinite-loop
    let mut loop_item = MenuItem {
        label: "Echo".to_string(),
        command: Some("echo {param}".to_string()),
        ..Default::default()
    };
    loop_item.apply_param_placeholder("{param}");
    assert_eq!(loop_item.command.as_deref(), Some("echo '{param}'"));

    // 4. Editor items and `file` fields stay unquoted (passed via Command::arg, not bash -c)
    let mut editor_item = MenuItem {
        label: "Edit".to_string(),
        r#type: MenuItemType::Editor,
        file: Some("{file_picker_new}".to_string()),
        action: Some("{file_picker_new}".to_string()),
        ..Default::default()
    };
    let tricky_file = Path::new("/tmp/my file $(id)'s.txt");
    editor_item.apply_picker_result(tricky_file, false, Some(&ctx));
    assert_eq!(
        editor_item.file.as_deref(),
        Some("/tmp/my file $(id)'s.txt")
    );
    assert_eq!(
        editor_item.action.as_deref(),
        Some("/tmp/my file $(id)'s.txt")
    );

    // 5. Double-quoted picker template (e.g. convert "{file_picker:stem}.pixel.png")
    //    evaluates safely in /bin/bash -c without executing $(...) in filename
    let tricky_img = Path::new("/tmp/$(echo PWNED)/a'b\"c.jpg");
    let convert_cmd = apply_file_picker_macros(
        "printf '%s' \"{file_picker:stem}.pixel.png\"",
        tricky_img,
        Some(&ctx),
    );
    assert!(convert_cmd.contains("'/tmp/$(echo PWNED)/a'\\''b\"c'"));
    #[cfg(unix)]
    {
        let out = std::process::Command::new("/bin/bash")
            .arg("-c")
            .arg(&convert_cmd)
            .output()
            .expect("run bash -c");
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "/tmp/$(echo PWNED)/a'b\"c.pixel.png"
        );
    }

    // 6. Recursive macro injection defense: template macros interpolate BEFORE
    //    user input is applied, so {command:...} and {toast:...} in user input
    //    are never evaluated.
    let mut macro_item = MenuItem {
        label: "Run".to_string(),
        command: Some("{toast:2:\"Running\"}{scripts_dir}/tool.sh {param}".to_string()),
        ..Default::default()
    };
    macro_item.interpolate_template_macros(&ctx);
    assert!(macro_item.macros_interpolated);
    assert_eq!(macro_item.pending_toasts.len(), 1);
    assert_eq!(macro_item.pending_toasts[0].message, "Running");
    macro_item.apply_param_placeholder("{command:echo PWNED}{toast:5:\"Fake\"}");
    let expected = format!(
        "{}/scripts/tool.sh '{{command:echo PWNED}}{{toast:5:\"Fake\"}}'",
        ctx.config_dir.display()
    );
    assert_eq!(macro_item.command.as_deref(), Some(expected.as_str()));
    // Idempotent second call must NOT evaluate {command:...} from user input
    macro_item.interpolate_template_macros(&ctx);
    assert_eq!(macro_item.command.as_deref(), Some(expected.as_str()));
    assert_eq!(macro_item.pending_toasts.len(), 1);
}

#[test]
fn test_env_placeholder_resolution() {
    let config = BashMenuConfig {
        version: "1.2.3".to_string(),
        ..Default::default()
    };

    let td = std::env::temp_dir().join(format!(
        "bashmenu_env_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&td).unwrap();
    let cfg_path = td.join("bashmenu.yml");
    let mnu_path = td.join("bashmenu.mnu");
    let thm_path = td.join("bashmenu.themes");
    let shc_path = td.join("shortcuts.yml");
    let cht_path = td.join("cheat.yml");

    std::fs::write(&cfg_path, "version: 1.2.3\n").unwrap();
    std::fs::write(&mnu_path, "menu: []\n").unwrap();
    std::fs::write(&thm_path, "themes: {}\n").unwrap();
    std::fs::write(&shc_path, "shortcuts: []\n").unwrap();
    std::fs::write(&cht_path, "cheats: []\n").unwrap();

    let ctx = MacroContext::new(&config)
        .with_paths(
            cfg_path.clone(),
            mnu_path.clone(),
            thm_path.clone(),
            shc_path.clone(),
            cht_path.clone(),
        )
        .with_app_version("1.2.3")
        .with_color_mode("truecolor")
        .with_tty_mode("pty");

    let (title, rendered_body) = ctx.render_env_about();
    let output = interpolate_placeholders("Inspect:\n{env}", &ctx);
    let output_long = interpolate_placeholders("Inspect:\n{environment}", &ctx);
    let _ = std::fs::remove_dir_all(&td);

    assert_eq!(title, "Current Bashmenu Environment");
    assert_eq!(output, output_long);
    assert_eq!(output, format!("Inspect:\n{}", rendered_body));
    assert!(!rendered_body.contains("title:"));
    assert_eq!(interpolate_placeholders("{version}", &ctx), "1.2.3");
    // {app.version} was removed to prevent confusion: it must not resolve
    assert_eq!(
        interpolate_placeholders("{app.version}", &ctx),
        "{app.version}"
    );
    assert!(output.contains("| Information | Value |"));
    assert!(output.contains("| Version | 1.2.3 |"));
    assert!(output.contains("| Color Mode | truecolor |"));
    assert!(output.contains("| TTY Mode | pty |"));
    assert!(output.contains(&format!(
        "| bashmenu.yml | {} |",
        full_file_location(&cfg_path)
    )));
    assert!(output.contains(&format!(
        "| bashmenu.mnu | {} |",
        full_file_location(&mnu_path)
    )));
    assert!(output.contains(&format!(
        "| bashmenu.themes | {} |",
        full_file_location(&thm_path)
    )));
    assert!(output.contains(&format!(
        "| shortcuts.yml | {} |",
        full_file_location(&shc_path)
    )));
    assert!(output.contains(&format!(
        "| cheat.yml | {} |",
        full_file_location(&cht_path)
    )));

    // Verify frontmatter parser behavior
    let (fm_t, fm_b) = bashmenu_core::parse_markdown_frontmatter(
        "---\ntitle: Custom About Title\n---\n# Heading\nBody",
    );
    assert_eq!(fm_t.as_deref(), Some("Custom About Title"));
    assert_eq!(fm_b, "# Heading\nBody");

    let (no_t, no_b) = bashmenu_core::parse_markdown_frontmatter("# Just Markdown");
    assert_eq!(no_t, None);
    assert_eq!(no_b, "# Just Markdown");
}

#[test]
fn test_resolve_workspace_version_from_cargo_toml() {
    let td = std::env::temp_dir().join(format!("cargo_ver_test_{}", std::process::id()));
    std::fs::create_dir_all(&td).unwrap();
    let cargo_file = td.join("Cargo.toml");
    std::fs::write(
        &cargo_file,
        "[workspace.package]\nversion = \"2.5.0\"\nedition = \"2021\"\n",
    )
    .unwrap();

    let ver = bashmenu_core::resolve_workspace_version(&td);
    let _ = std::fs::remove_dir_all(&td);
    assert_eq!(ver, "2.5.0");
}

#[test]
fn test_config_file_color_and_tty_placeholders() {
    let config = BashMenuConfig::default();

    let td = std::env::temp_dir().join(format!(
        "bashmenu_env_items_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&td).unwrap();
    let cfg_path = td.join("bashmenu.yml");
    let mnu_path = td.join("bashmenu.mnu");
    let thm_path = td.join("bashmenu.themes");
    let shc_path = td.join("shortcuts.yml");
    let cht_path = td.join("cheat.yml");

    std::fs::write(&cfg_path, "version: 1.0\n").unwrap();
    std::fs::write(&mnu_path, "items: []\n").unwrap();
    std::fs::write(&thm_path, "themes: {}\n").unwrap();
    std::fs::write(&shc_path, "shortcuts: []\n").unwrap();
    std::fs::write(&cht_path, "cheats: []\n").unwrap();

    let ctx = MacroContext::new(&config)
        .with_paths(
            cfg_path.clone(),
            mnu_path.clone(),
            thm_path.clone(),
            shc_path.clone(),
            cht_path.clone(),
        )
        .with_color_mode("256 color")
        .with_tty_mode("pty");

    assert_eq!(
        interpolate_placeholders("{bashmenu_yml}", &ctx),
        full_file_location(&cfg_path)
    );
    assert_eq!(
        interpolate_placeholders("{bashmenu_mnu}", &ctx),
        full_file_location(&mnu_path)
    );
    assert_eq!(
        interpolate_placeholders("{bashmenu_themes}", &ctx),
        full_file_location(&thm_path)
    );
    assert_eq!(
        interpolate_placeholders("{shortcuts_yml}", &ctx),
        full_file_location(&shc_path)
    );
    assert_eq!(
        interpolate_placeholders("{cheat_yml}", &ctx),
        full_file_location(&cht_path)
    );
    assert_eq!(interpolate_placeholders("{color_mode}", &ctx), "256 color");
    assert_eq!(interpolate_placeholders("{tty_mode}", &ctx), "pty");

    let _ = std::fs::remove_dir_all(&td);

    // Verify pure color mode evaluator
    assert_eq!(
        bashmenu_core::evaluate_color_mode(Some("8"), None, None),
        "3-bit (8 color)"
    );
    assert_eq!(
        bashmenu_core::evaluate_color_mode(None, Some("linux"), Some("truecolor")),
        "3-bit (8 color)"
    );
    assert_eq!(
        bashmenu_core::evaluate_color_mode(None, Some("linux-16color"), None),
        "16 color"
    );
    assert_eq!(
        bashmenu_core::evaluate_color_mode(None, Some("xterm-256color"), None),
        "256 color"
    );
    assert_eq!(
        bashmenu_core::evaluate_color_mode(None, Some("xterm-256color"), Some("truecolor")),
        "truecolor"
    );

    // Verify pure TTY mode evaluator
    assert_eq!(
        bashmenu_core::evaluate_tty_mode(Some("/dev/tty1"), None, None, None, None, false),
        "virtual console (tty)"
    );
    assert_eq!(
        bashmenu_core::evaluate_tty_mode(Some("/dev/pts/3"), None, None, None, None, false),
        "pty"
    );
    assert_eq!(
        bashmenu_core::evaluate_tty_mode(Some("/dev/ttyS0"), None, None, None, None, false),
        "serial console (tty)"
    );
    assert_eq!(
        bashmenu_core::evaluate_tty_mode(None, Some("linux"), Some("tty"), None, None, false),
        "virtual console (tty)"
    );
    assert_eq!(
        bashmenu_core::evaluate_tty_mode(None, Some("xterm"), Some("wayland"), None, None, false),
        "pty"
    );
}

#[test]
fn test_info_macro_and_frontmatter_dimensions() {
    let (fm, body) = bashmenu_core::parse_markdown_frontmatter_full(
        "---\ntitle: System Overview ({version})\nwidth: 80\nheight: \"60%\"\n---\n| Key | Val |\n| --- | --- |\n| Ver | {version} |\n",
    );
    assert_eq!(fm.title.as_deref(), Some("System Overview ({version})"));
    assert_eq!(fm.width, Some(80));
    assert_eq!(fm.height, Some(60));
    assert!(body.starts_with("| Key | Val |"));

    assert_eq!(
        bashmenu_core::extract_info_macro_path("run {info:{config_dir}/info.md} now").as_deref(),
        Some("{config_dir}/info.md")
    );
    assert_eq!(
        bashmenu_core::extract_info_macro_path("{info:~/.config/bashmenu/info.md}").as_deref(),
        Some("~/.config/bashmenu/info.md")
    );
    assert_eq!(
        bashmenu_core::extract_info_macro_path("{imarkdown:~/.config/bashmenu/playground.md}")
            .as_deref(),
        Some("~/.config/bashmenu/playground.md")
    );
    assert_eq!(
        bashmenu_core::extract_info_macro_path("open {imarkdown:{config_dir}/wizard.md}")
            .as_deref(),
        Some("{config_dir}/wizard.md")
    );
    assert_eq!(
        bashmenu_core::extract_info_macro_path("{{imarkdown:escaped.md}}"),
        None
    );

    let td = std::env::temp_dir().join(format!(
        "bashmenu_info_macro_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&td).unwrap();
    let info_file = td.join("info.md");
    std::fs::write(
        &info_file,
        "---\ntitle: Custom Info {version}\nwidth: 75\nheight: 50\n---\n| Field | Value |\n| --- | --- |\n| Mode | {color_mode} |\n",
    )
    .unwrap();

    let config = BashMenuConfig::default();
    let mut ctx = MacroContext::new(&config)
        .with_app_version("9.9.9")
        .with_color_mode("256 color");
    ctx.config_dir = td.clone();

    let (rendered_fm, rendered_body) = ctx
        .render_info_file("{config_dir}/info.md")
        .expect("info.md should render");
    assert_eq!(rendered_fm.title.as_deref(), Some("Custom Info 9.9.9"));
    assert_eq!(rendered_fm.width, Some(75));
    assert_eq!(rendered_fm.height, Some(50));
    assert!(rendered_body.contains("| Mode | 256 color |"));

    let inline = interpolate_placeholders("{info:{config_dir}/info.md}", &ctx);
    assert_eq!(inline, rendered_body);

    let _ = std::fs::remove_dir_all(&td);
}

#[test]
fn test_double_brace_escaping_all_macro_tiers() {
    let mut config = BashMenuConfig {
        theme: "cyberpunk".to_string(),
        ..Default::default()
    };
    config.user.insert(
        "postal_code".to_string(),
        serde_json::Value::String("49079".to_string()),
    );
    let ctx = MacroContext::new(&config).with_app_version("1.2.3");

    // Basic literal placeholder escaping
    assert_eq!(interpolate_placeholders("{{user}}", &ctx), "{user}");
    assert_eq!(interpolate_placeholders("{{version}}", &ctx), "{version}");
    assert_eq!(interpolate_placeholders("{{env:HOME}}", &ctx), "{env:HOME}");
    assert_eq!(
        interpolate_placeholders("{{user.postal_code}}", &ctx),
        "{user.postal_code}"
    );
    assert_eq!(
        interpolate_placeholders("{{ascii:196}}", &ctx),
        "{ascii:196}"
    );
    assert_eq!(
        interpolate_placeholders("{{command:echo hi}}", &ctx),
        "{command:echo hi}"
    );
    assert_eq!(
        interpolate_placeholders("{{info:docs/test.md}}", &ctx),
        "{info:docs/test.md}"
    );

    // Triple braces: outer literal braces around expanded inner value
    assert_eq!(interpolate_placeholders("{{{version}}}", &ctx), "{1.2.3}");

    // Mixed literal and expanded in the same Markdown line
    assert_eq!(
        interpolate_placeholders("| {{version}} | {version} |", &ctx),
        "| {version} | 1.2.3 |"
    );
}

#[test]
fn test_render_placeholder_help_text_tables_and_values() {
    let config = BashMenuConfig {
        theme: "cyberpunk".to_string(),
        ..Default::default()
    };
    let ctx = MacroContext::new(&config)
        .with_app_version("2.5.0")
        .with_color_mode("truecolor")
        .with_tty_mode("pty");

    let rendered = bashmenu_core::render_placeholder_help_text(&ctx);

    // 3-column System Status rows show literal placeholder + live expanded value
    assert!(
        rendered.contains("| {version} | Application release version | 2.5.0 |"),
        "Expected live version value in 3-column table:\n{}",
        rendered
    );
    assert!(
        rendered.contains("| {theme} | Active color theme name | cyberpunk |"),
        "Expected live theme value in 3-column table"
    );
    assert!(
        rendered.contains("| {color_mode} | Current terminal color mode | truecolor |"),
        "Expected live color_mode value in 3-column table"
    );

    // 2-column Interactive Input Directives have no live Value column
    assert!(rendered.contains(
        "| {param} | Prompts for text input modal (POSIX shell-quoted by default; supports title=\"...\", text=\"...\", default=\"...\") |"
    ));
    assert!(rendered.contains(
        "| {param:masked} | Masks typed input with asterisks (*) for passwords/secrets (combinable with title/text/default/raw) |"
    ));
    assert!(rendered.contains(
        "| {param:raw} | Opts out of POSIX shell quoting so space-separated flags/args split normally (e.g. cheat {param:raw}) |"
    ));

    // Escaping & Frontmatter documentation sections are present
    assert!(rendered.contains("## Escaping Literal Braces"));
    assert!(rendered.contains("| {{user}} | Renders literal {user} without expanding its value |"));
    assert!(rendered.contains("## Markdown Modal Frontmatter ({info:<path>} / {imarkdown:<path>})"));
    assert!(rendered.contains("| {run:blockId:args=\"...\"} |"));
    assert!(rendered.contains("| {page:id=\"page1\":title=\"...\"} |"));
    assert!(rendered.contains("| $BASHMENU_BIN --ui-rpc-clipboard-copy \"TEXT\" |"));
    assert!(rendered.contains("| $BASHMENU_BIN --ui-rpc-placeholder '{version}' |"));
    assert!(rendered.contains("| {concat: <s1>: <s2>} |"));
    assert!(rendered.contains("| title: <text> |"));
    assert!(rendered.contains("| width: <1..100>[%] |"));
    assert!(rendered.contains("| height: <1..100>[%] |"));

    // On non-Windows without APPDATA, Windows-only placeholders show `na`
    if !cfg!(windows) && std::env::var("APPDATA").is_err() {
        assert!(rendered.contains("| {appdata} | Windows AppData roaming directory | na |"));
    }
}

#[test]
fn test_allow_command_macros_guard_local_mode_and_info_file_issue_95() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let config = load_config(fixture).expect("load config");

    // 1. Disabling allow_command_macros prevents {command:...} and {cmd:...} execution
    let safe_ctx = MacroContext::new(&config).with_allow_command_macros(false);
    assert!(!safe_ctx.allow_command_macros);
    assert_eq!(
        interpolate_placeholders("Val: {command:printf 'SHOULD_NOT_RUN'}", &safe_ctx),
        "Val: {command:printf 'SHOULD_NOT_RUN'}"
    );
    assert_eq!(
        interpolate_placeholders("Val: {cmd:printf 'SHOULD_NOT_RUN'}", &safe_ctx),
        "Val: {cmd:printf 'SHOULD_NOT_RUN'}"
    );

    // 2. --local mode automatically disables {command:...} unless explicitly re-enabled
    let local_ctx = MacroContext::new(&config).with_local_mode(true);
    assert!(local_ctx.local_mode);
    assert!(!local_ctx.allow_command_macros);
    assert_eq!(
        interpolate_placeholders("{command:printf 'LOCAL_BLOCKED'}", &local_ctx),
        "{command:printf 'LOCAL_BLOCKED'}"
    );

    // 3. {info:<path>} markdown bodies never execute passive {command:...} macros
    let tmp = std::env::temp_dir().join(format!("bashmenu_issue95_info_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let info_file = tmp.join("untrusted.md");
    std::fs::write(
        &info_file,
        "---\ntitle: Info {command:printf 'TITLE_PWN'}\n---\nBody {command:printf 'BODY_PWN'}\n",
    )
    .expect("write untrusted info.md");

    let trusted_ctx = MacroContext::new(&config).with_config_dir(tmp.clone());
    let (fm, body) = trusted_ctx
        .render_info_file("{config_dir}/untrusted.md")
        .expect("render info");
    assert_eq!(
        fm.title.as_deref(),
        Some("Info {command:printf 'TITLE_PWN'}")
    );
    assert!(
        body.contains("{command:printf 'BODY_PWN'}"),
        "Expected unexecuted command macro in info body, got: {body}"
    );
    assert!(!body.contains("BODY_PWN\n"));

    // 4. {info:<path>:allow-commands} explicitly allows {command:...},
    //    unless --local mode disables command macros globally.
    let opted_in_file = tmp.join("trusted_opt_in.md");
    std::fs::write(
        &opted_in_file,
        "---\ntitle: Info {command:printf 'TITLE_OK'}\n---\nBody {command:printf 'BODY_OK'}\n",
    )
    .expect("write opted-in info.md");

    let (fm_ok, body_ok) = trusted_ctx
        .render_info_file("{config_dir}/trusted_opt_in.md:allow-commands")
        .expect("render opted-in info");
    assert_eq!(fm_ok.title.as_deref(), Some("Info TITLE_OK"));
    assert!(
        body_ok.contains("Body BODY_OK"),
        "Expected executed command macro with :allow-commands suffix, got: {body_ok}"
    );

    let local_trusted_ctx = MacroContext::new(&config)
        .with_config_dir(tmp.clone())
        .with_local_mode(true);
    let (fm_local, body_local) = local_trusted_ctx
        .render_info_file("{config_dir}/trusted_opt_in.md:allow-commands")
        .expect("render opted-in info under --local");
    assert_eq!(
        fm_local.title.as_deref(),
        Some("Info {command:printf 'TITLE_OK'}")
    );
    assert!(
        body_local.contains("{command:printf 'BODY_OK'}"),
        "Expected --local mode to still block command macros even with :allow-commands, got: {body_local}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_interactive_message_macro_delimiters_and_chaining() {
    use bashmenu_core::{
        extract_first_message_macro, find_message_macro_span, MenuItem, MessageMacroData,
    };

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults/bashmenu.yml");
    let mut config = load_config(fixture).expect("load config");
    config.theme = "cyberpunk".to_string();
    let ctx = MacroContext::new(&config).with_allow_command_macros(false);

    // 1. Shorthand {message:"TEXT"} has NO title and supports ", ', and `
    let (rem_dq, msg_dq) =
        extract_first_message_macro(r#"{message:"This is a popup message"}"#, &ctx)
            .expect("double-quoted message");
    assert_eq!(rem_dq, "");
    assert_eq!(
        msg_dq,
        MessageMacroData {
            title: None,
            text: "This is a popup message".to_string(),
        }
    );

    let (rem_sq, msg_sq) = extract_first_message_macro("{message:'Single quoted \"text\"'}", &ctx)
        .expect("single-quoted message");
    assert_eq!(rem_sq, "");
    assert_eq!(msg_sq.title, None);
    assert_eq!(msg_sq.text, "Single quoted \"text\"");

    let (rem_bt, msg_bt) =
        extract_first_message_macro("{message:`Backtick 'quoted' \"text\"`}", &ctx)
            .expect("backtick-quoted message");
    assert_eq!(rem_bt, "");
    assert_eq!(msg_bt.title, None);
    assert_eq!(msg_bt.text, "Backtick 'quoted' \"text\"");

    // 2. Structured {message:title=...:text=...} with arbitrary spaces and quotes
    let (_, msg_both) = extract_first_message_macro(
        r#"{message: title = "Heads Up ({theme})" : text = 'Line 1\nLine 2' }"#,
        &ctx,
    )
    .expect("title + text message");
    assert_eq!(msg_both.title.as_deref(), Some("Heads Up (cyberpunk)"));
    assert_eq!(msg_both.text, "Line 1\nLine 2");

    // Omitted title
    let (_, msg_only_text) =
        extract_first_message_macro("{message: text = `Only body here` }", &ctx)
            .expect("text-only message");
    assert_eq!(msg_only_text.title, None);
    assert_eq!(msg_only_text.text, "Only body here");

    // Omitted text
    let (_, msg_only_title) =
        extract_first_message_macro(r#"{message: title = "Only Title" }"#, &ctx)
            .expect("title-only message");
    assert_eq!(msg_only_title.title.as_deref(), Some("Only Title"));
    assert_eq!(msg_only_title.text, "");

    // 3. Supports \n line breaks, escaped quotes, and nested placeholders
    let (_, msg_nested) =
        extract_first_message_macro(r#"{message:"Theme: {theme}\nSay \"Hi\""}"#, &ctx)
            .expect("nested message");
    assert_eq!(msg_nested.title, None);
    assert_eq!(msg_nested.text, "Theme: cyberpunk\nSay \"Hi\"");

    // 4. Double-brace escaped {{message:...}} is ignored
    assert!(find_message_macro_span(r#"{{message:"literal"}}"#).is_none());

    // 5. Standalone MenuItem leaves no remaining payload
    let mut standalone = MenuItem {
        label: "Notice".to_string(),
        action: Some(r#"{message:"Hello popup"}"#.to_string()),
        command: Some(r#"{message:"Hello popup"}"#.to_string()),
        ..Default::default()
    };
    assert_eq!(
        standalone.take_first_message_macro(&ctx),
        Some(MessageMacroData {
            title: None,
            text: "Hello popup".to_string(),
        })
    );
    assert!(!standalone.has_remaining_payload());

    // 6. Chained MenuItem preserves the remaining command after stripping {message:...}
    let mut chained = MenuItem {
        label: "Backup".to_string(),
        action: Some("{message:title=`USB Backup`:text=`Insert drive`} echo ok".to_string()),
        command: Some("{message:title=`USB Backup`:text=`Insert drive`} echo ok".to_string()),
        ..Default::default()
    };
    assert_eq!(
        chained.take_first_message_macro(&ctx),
        Some(MessageMacroData {
            title: Some("USB Backup".to_string()),
            text: "Insert drive".to_string(),
        })
    );
    assert!(chained.has_remaining_payload());
    assert_eq!(chained.command.as_deref(), Some("echo ok"));
    assert_eq!(chained.action.as_deref(), Some("echo ok"));

    // 7. {param} variants: title, text, default, flexible spacing, and no title when omitted
    let mut p_full = MenuItem {
        label: "Ping Host".to_string(),
        command: Some(
            r#"ping -c 4 {param: title = "Ping Target" : text = 'Enter host or IP:' : default = `1.1.1.1` }"#
                .to_string(),
        ),
        ..Default::default()
    };
    assert!(p_full.has_param_placeholder());
    assert_eq!(p_full.param_modal_title(), "Ping Target");
    assert_eq!(p_full.param_modal_prompt(), "Enter host or IP:");
    assert_eq!(p_full.param_modal_default(), "1.1.1.1");
    p_full.apply_param_placeholder("8.8.8.8");
    assert_eq!(p_full.command.as_deref(), Some("ping -c 4 '8.8.8.8'"));

    // {param} without title has empty title (no fallback to item.label)
    let p_no_title = MenuItem {
        label: "Ignored Label".to_string(),
        command: Some(
            r#"echo {param: text = "Say something:" : default = "{theme}" }"#.to_string(),
        ),
        ..Default::default()
    };
    assert_eq!(p_no_title.param_modal_title(), "");
    assert_eq!(p_no_title.param_modal_prompt(), "Say something:");
    assert_eq!(p_no_title.param_modal_default(), "{theme}");

    // {param} with only title omits prompt body
    let p_only_title = MenuItem {
        label: "Ignored Label".to_string(),
        command: Some(r#"echo {param: title = "Quick Input" }"#.to_string()),
        ..Default::default()
    };
    assert_eq!(p_only_title.param_modal_title(), "Quick Input");
    assert_eq!(p_only_title.param_modal_prompt(), "");
    assert_eq!(p_only_title.param_modal_default(), "");

    // {param} shorthand quoted text has no title
    let p_shorthand = MenuItem {
        label: "Ignored Label".to_string(),
        command: Some(r#"echo {param:"Enter name:"}"#.to_string()),
        ..Default::default()
    };
    assert_eq!(p_shorthand.param_modal_title(), "");
    assert_eq!(p_shorthand.param_modal_prompt(), "Enter name:");
}

#[test]
fn test_use_nerd_fonts_runtime_override_preserves_config_display() {
    let mut config = BashMenuConfig::default();
    config.settings.use_nerd_fonts = Some(true);

    // Simulates a bare Linux console where runtime rendering forces Nerd Fonts off
    // while bashmenu.yml still has `settings.use_nerd_fonts: true`.
    let ctx = MacroContext::new(&config).with_use_nerd_fonts(false);

    // {settings.use_nerd_fonts} MUST report the saved config value ("true")
    assert_eq!(
        interpolate_placeholders("Enable Nerd Fonts [{settings.use_nerd_fonts}]", &ctx),
        "Enable Nerd Fonts [true]"
    );
    // {nf:...} MUST still downgrade to the ASCII fallback (">")
    assert_eq!(interpolate_placeholders("{nf:>:#f105}", &ctx), ">");

    // And when runtime override is true, {nf:...} renders the Nerd Font glyph
    let ctx_on = MacroContext::new(&config).with_use_nerd_fonts(true);
    assert_eq!(
        interpolate_placeholders("{nf:>:#f105}", &ctx_on),
        "\u{f105}"
    );
}

#[test]
fn test_fonts_dir_placeholder_prefers_existing_user_fonts_dir() {
    let tmp = std::env::temp_dir().join(format!("bashmenu_fonts_dir_{}", std::process::id()));
    let user_fonts = tmp.join(".local/share/fonts");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&user_fonts).expect("create fake user fonts dir");

    let config = BashMenuConfig::default();
    let ctx = MacroContext::new(&config).with_home_dir(tmp.clone());

    let resolved = interpolate_placeholders("{fonts_dir}", &ctx);
    let alias = interpolate_placeholders("{fonts}", &ctx);
    assert_eq!(resolved, alias);
    assert!(!resolved.is_empty());

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let xdg_overrides = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_some_and(|s| Path::new(&s).join("fonts").is_dir());
        if !xdg_overrides {
            assert_eq!(resolved, user_fonts.to_string_lossy());
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_installed_macro_live_detection_and_safety() {
    let mut config = BashMenuConfig::default();
    config.user.insert(
        "my_bin".to_string(),
        serde_json::Value::String("sh".to_string()),
    );
    let ctx = MacroContext::new(&config).with_local_mode(true);

    // Nonexistent binary and shell-injection attempt must both return false
    assert_eq!(
        interpolate_placeholders("{installed:definitely_not_a_real_binary_xyz_987654}", &ctx),
        "false"
    );
    assert_eq!(
        interpolate_placeholders("{installed:sh;echo pwned}", &ctx),
        "false"
    );
    // Double-brace escaping preserves literal syntax
    assert_eq!(
        interpolate_placeholders("{{installed:sh}}", &ctx),
        "{installed:sh}"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        // Works in --local mode too (no shell execution)
        assert_eq!(interpolate_placeholders("{installed:sh}", &ctx), "true");
        assert_eq!(
            interpolate_placeholders(r#"{installed:"sh"}"#, &ctx),
            "true"
        );
        assert_eq!(
            interpolate_placeholders("{installed:{user.my_bin}}", &ctx),
            "true"
        );
        // Directories are not executable files
        assert_eq!(interpolate_placeholders("{installed:/tmp}", &ctx), "false");

        // Live, uncached behavior: create an executable file, check true, delete, check false
        let tmp_bin =
            std::env::temp_dir().join(format!("bashmenu_installed_live_{}", std::process::id()));
        std::fs::write(&tmp_bin, "#!/bin/sh\nexit 0\n").unwrap();
        let mut perms = std::fs::metadata(&tmp_bin).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&tmp_bin, perms).unwrap();

        let macro_expr = format!("{{installed:{}}}", tmp_bin.display());
        assert_eq!(interpolate_placeholders(&macro_expr, &ctx), "true");

        let _ = std::fs::remove_file(&tmp_bin);
        assert_eq!(interpolate_placeholders(&macro_expr, &ctx), "false");
    }
}

#[test]
fn test_usergroup_macro_membership_and_syntax() {
    let config = BashMenuConfig::default();
    let ctx = MacroContext::new(&config).with_local_mode(true);

    // Missing group or nonexistent user/group returns false
    assert_eq!(
        interpolate_placeholders(
            r#"{usergroup:user="nonexistent_user_xyz_987654":group="nonexistent_group_xyz_987654"}"#,
            &ctx
        ),
        "false"
    );
    assert_eq!(
        interpolate_placeholders(r#"{usergroup:user="root"}"#, &ctx),
        "false"
    );
    // Double-brace escaping preserves literal syntax
    assert_eq!(
        interpolate_placeholders(r#"{{usergroup:user="a":group="b"}}"#, &ctx),
        r#"{usergroup:user="a":group="b"}"#
    );

    #[cfg(unix)]
    {
        let cur_user = std::process::Command::new("id")
            .arg("-un")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let cur_group = std::process::Command::new("id")
            .arg("-gn")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();

        if !cur_user.is_empty() && !cur_group.is_empty() {
            // Canonical syntax: user="...":group="..."
            assert_eq!(
                interpolate_placeholders(
                    &format!(r#"{{usergroup:user="{cur_user}":group="{cur_group}"}}"#),
                    &ctx
                ),
                "true"
            );
            // Reversed order, unquoted, with spaces
            assert_eq!(
                interpolate_placeholders(
                    &format!("{{usergroup: group={cur_group} : user={cur_user} }}"),
                    &ctx
                ),
                "true"
            );
            // Optional user= omitted (defaults to current user)
            assert_eq!(
                interpolate_placeholders(&format!(r#"{{usergroup:group="{cur_group}"}}"#), &ctx),
                "true"
            );
            // Nested {user} placeholder
            assert_eq!(
                interpolate_placeholders(
                    &format!(r#"{{usergroup:user="{{user}}":group="{cur_group}"}}"#),
                    &ctx
                ),
                "true"
            );
            // Real user, nonexistent group -> false
            assert_eq!(
                interpolate_placeholders(
                    &format!(
                        r#"{{usergroup:user="{cur_user}":group="nonexistent_group_xyz_987654"}}"#
                    ),
                    &ctx
                ),
                "false"
            );
        }
    }
}

#[test]
fn test_conditional_boolean_text_modifiers() {
    let mut config = BashMenuConfig::default();
    config.settings.use_nerd_fonts = Some(true);
    config.user.insert(
        "flag_yes".to_string(),
        serde_json::Value::String("YES".to_string()),
    );
    config.user.insert(
        "flag_no".to_string(),
        serde_json::Value::String("no".to_string()),
    );
    config.user.insert(
        "flag_one".to_string(),
        serde_json::Value::String("1".to_string()),
    );
    config.user.insert(
        "flag_zero".to_string(),
        serde_json::Value::String("0".to_string()),
    );
    config.user.insert(
        "non_bool".to_string(),
        serde_json::Value::String("hello".to_string()),
    );

    let mut ctx = MacroContext::new(&config)
        .with_home_dir(std::path::PathBuf::from("/home/tester"))
        .with_allow_command_macros(true);
    ctx.extra_vars
        .insert("custom_bool".to_string(), "true".to_string());

    // 1. Both parameters together (either order) on config boolean
    assert_eq!(
        interpolate_placeholders(
            r#"{settings.use_nerd_fonts:if-true-text="Icons On":if-false-text="Plain"}"#,
            &ctx
        ),
        "Icons On"
    );
    assert_eq!(
        interpolate_placeholders(
            r#"{settings.use_nerd_fonts:if-false-text="Plain":if-true-text="Icons On"}"#,
            &ctx
        ),
        "Icons On"
    );

    // 2. Option B: omitting the matching branch preserves original boolean value;
    //    explicitly passing "" outputs blank text.
    assert_eq!(
        interpolate_placeholders(r#"{settings.use_nerd_fonts:if-false-text="Plain"}"#, &ctx),
        "true"
    );
    assert_eq!(
        interpolate_placeholders(
            r#"{settings.use_nerd_fonts:if-true-text="":if-false-text="Plain"}"#,
            &ctx
        ),
        ""
    );
    assert_eq!(
        interpolate_placeholders(
            r#"{installed:definitely_not_a_real_binary_xyz_987654:if-true-text="Found"}"#,
            &ctx
        ),
        "false"
    );
    assert_eq!(
        interpolate_placeholders(
            r#"{installed:definitely_not_a_real_binary_xyz_987654:if-false-text="Run: sudo apt install app"}"#,
            &ctx
        ),
        "Run: sudo apt install app"
    );

    // 3. yes/no (case-insensitive) and 1/0 support
    assert_eq!(
        interpolate_placeholders(r#"{user.flag_yes:if-true-text="Affirmative"}"#, &ctx),
        "Affirmative"
    );
    assert_eq!(
        interpolate_placeholders(r#"{user.flag_no:if-false-text="Negative"}"#, &ctx),
        "Negative"
    );
    assert_eq!(
        interpolate_placeholders(r#"{user.flag_one:if-true-text="Enabled"}"#, &ctx),
        "Enabled"
    );
    assert_eq!(
        interpolate_placeholders(r#"{user.flag_zero:if-false-text="Disabled"}"#, &ctx),
        "Disabled"
    );
    // Non-boolean value passes through untouched
    assert_eq!(
        interpolate_placeholders(
            r#"{user.non_bool:if-true-text="T":if-false-text="F"}"#,
            &ctx
        ),
        "hello"
    );

    // 4. Extra vars, single quotes, backticks, nested placeholders, and {concat:...}
    assert_eq!(
        interpolate_placeholders(
            "{custom_bool:if-true-text='Home is {home}':if-false-text=`Nope`}",
            &ctx
        ),
        "Home is /home/tester"
    );
    assert_eq!(
        interpolate_placeholders(r#"{concat:{user.flag_one:if-true-text="OK"}:"!"}"#, &ctx),
        "OK!"
    );

    // 5. Double-brace escaping preserves literal syntax
    assert_eq!(
        interpolate_placeholders(
            r#"{{installed:sh:if-true-text="Yes":if-false-text="No"}}"#,
            &ctx
        ),
        r#"{installed:sh:if-true-text="Yes":if-false-text="No"}"#
    );

    // 6. {env:...} with boolean value
    std::env::set_var("BM_TEST_COND_FLAG", "1");
    assert_eq!(
        interpolate_placeholders(
            r#"{env:BM_TEST_COND_FLAG:if-true-text="Env ON":if-false-text="Env OFF"}"#,
            &ctx
        ),
        "Env ON"
    );

    // 7. {command:...} returning true/false, yes/no, 1/0, non-bool, and blocked under --local
    #[cfg(unix)]
    {
        assert_eq!(
            interpolate_placeholders(
                r#"{installed:sh:if-true-text="Shell Ready":if-false-text="Missing sh"}"#,
                &ctx
            ),
            "Shell Ready"
        );
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo yes:if-true-text="Cmd Yes":if-false-text="Cmd No"}"#,
                &ctx
            ),
            "Cmd Yes"
        );
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo 0:if-true-text="One":if-false-text="Zero!"}"#,
                &ctx
            ),
            "Zero!"
        );
        // Non-boolean stdout from {command:...} falls back to process exit status (0=true, non-zero=false)
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo plain_text:if-true-text="T":if-false-text="F"}"#,
                &ctx
            ),
            "T"
        );
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo plain_text && exit 1:if-true-text="T":if-false-text="F"}"#,
                &ctx
            ),
            "F"
        );

        // Blocked commands stay untouched and do NOT execute
        let local_ctx = MacroContext::new(&config).with_local_mode(true);
        assert_eq!(
            interpolate_placeholders(
                r#"{command:echo true:if-true-text="ShouldNotRun"}"#,
                &local_ctx
            ),
            r#"{command:echo true:if-true-text="ShouldNotRun"}"#
        );
    }
}
