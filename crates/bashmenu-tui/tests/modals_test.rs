use bashmenu_tui::{
    AsciiGridModal, ColorGridModal, ColorPickerModal, ColorPickerTab, ConfirmChoice, ConfirmModal,
    FilePickerModal, HelpModal, InputModal, MessageModal, NoteEditorAction, NoteEditorModal,
    NoteViewerAction, NoteViewerModal, RadioModal, ResolvedThemeStyles, StreamOutputAction,
    StreamOutputModal, ThemePickerModal, ToggleChoice, ToggleModal,
};
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use std::path::Path;

#[test]
fn test_confirm_modal_interaction() {
    let mut modal = ConfirmModal::new("Exit Prompt", "Are you sure you want to exit?");
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Initial state is Yes (index 0)
    assert!(modal.selected_yes);
    assert_eq!(modal.selected_index, 0);

    // Press Right cycles to No (index 1)
    assert_eq!(modal.handle_key(KeyCode::Right), None);
    assert!(!modal.selected_yes);
    assert_eq!(modal.selected_index, 1);

    // Press Right cycles to Cancel (index 2)
    assert_eq!(modal.handle_key(KeyCode::Right), None);
    assert_eq!(modal.selected_index, 2);

    // Press Enter on Cancel returns Some(ConfirmChoice::Cancel)
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        Some(ConfirmChoice::Cancel)
    );

    // Reset to index 1 (No) and press Enter
    modal.selected_index = 1;
    assert_eq!(modal.handle_key(KeyCode::Enter), Some(ConfirmChoice::No));

    // Press 'y' immediately confirms Yes
    assert_eq!(
        modal.handle_key(KeyCode::Char('y')),
        Some(ConfirmChoice::Yes)
    );

    // Press 'n' immediately confirms No
    assert_eq!(
        modal.handle_key(KeyCode::Char('n')),
        Some(ConfirmChoice::No)
    );

    // Press 'c' or Esc immediately confirms Cancel
    assert_eq!(
        modal.handle_key(KeyCode::Char('c')),
        Some(ConfirmChoice::Cancel)
    );
    assert_eq!(modal.handle_key(KeyCode::Esc), Some(ConfirmChoice::Cancel));

    // Buffer rendering and drop shadow verification
    let mut buf = Buffer::empty(area);
    let inner = modal.render(area, &styles, &mut buf);

    // Verify dialog content is rendered inside
    let content = format!("{:?}", buf);
    assert!(content.contains("Exit Prompt"));
    assert!(content.contains("Are you sure you want to exit?"));

    // Verify drop shadow character '░' exists outside inner rect
    let shadow_x = inner.x + inner.width + 1;
    let shadow_y = inner.y + 2;
    assert_eq!(buf[(shadow_x, shadow_y)].symbol(), "░");
}

#[test]
fn test_input_modal_typing_and_submit() {
    let mut modal = InputModal::new("Enter Name", "Your name:", "Alice");
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    assert_eq!(modal.value, "Alice");

    // Type "!" at end
    modal.handle_key(KeyCode::Char('!'));
    assert_eq!(modal.value, "Alice!");

    // Backspace removes "!"
    modal.handle_key(KeyCode::Backspace);
    assert_eq!(modal.value, "Alice");

    // Submit with Enter
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        Some(Some("Alice".to_string()))
    );

    // Render into buffer
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let content = format!("{:?}", buf);
    assert!(content.contains("Enter Name"));
    assert!(content.contains("Your name:"));
}

#[test]
fn test_message_modal_dismiss() {
    let mut modal = MessageModal::new("Alert", "File saved successfully.");
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Enter dismisses
    assert!(modal.handle_key(KeyCode::Enter));

    // Space dismisses
    assert!(modal.handle_key(KeyCode::Char(' ')));

    // Esc dismisses
    assert!(modal.handle_key(KeyCode::Esc));

    // Arrow keys do not dismiss
    assert!(!modal.handle_key(KeyCode::Left));

    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let content = format!("{:?}", buf);
    assert!(content.contains("Alert"));
    assert!(content.contains("File saved successfully."));
}

#[test]
fn test_message_modal_markdown_heading_and_table_rendering() {
    let msg = "\
## Current Bashmenu Environment:
| [b]Information[/b] | [b]Truth[/b] |
| [b]Version:[/b] | 0.0.1 |
| [b]bashmenu.yml:[/b] | /path/to/bashmenu.yml |
";
    let modal = MessageModal::new("Current Bashmenu Environment", msg);
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    let (w, h) = modal.dialog_dimensions(area);
    assert!(w >= 40, "Dialog width should fit table: {}", w);
    assert!(h >= 8, "Dialog height should fit header and table: {}", h);

    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let content = format!("{:?}", buf);

    // Verify markdown heading rendered
    assert!(content.contains("Current Bashmenu Environment:"));

    // Verify table borders rendered
    assert!(content.contains("┌"));
    assert!(content.contains("┬"));
    assert!(content.contains("┐"));
    assert!(content.contains("│"));
    assert!(content.contains("├"));
    assert!(content.contains("┼"));
    assert!(content.contains("┤"));
    assert!(content.contains("└"));
    assert!(content.contains("┴"));
    assert!(content.contains("┘"));

    // Verify cell contents rendered
    assert!(content.contains("Information"));
    assert!(content.contains("Truth"));
    assert!(content.contains("Version:"));
    assert!(content.contains("0.0.1"));
    assert!(content.contains("/path/to/bashmenu.yml"));
}

#[test]
fn test_grid_pickers_navigation() {
    // 256 Color grid (initial 0 = black)
    let mut color_modal = ColorGridModal::new("Select Color", 0);
    assert_eq!(color_modal.selected_code, 0);

    // Down moves +16
    color_modal.handle_key(KeyCode::Down);
    assert_eq!(color_modal.selected_code, 16);

    // Right moves +1
    color_modal.handle_key(KeyCode::Right);
    assert_eq!(color_modal.selected_code, 17);

    // Enter submits
    assert_eq!(color_modal.handle_key(KeyCode::Enter), Some(Some(17)));

    // CP437 ASCII grid
    let mut ascii_modal = AsciiGridModal::new("Select Character", 196); // 196 = '─'
    assert_eq!(ascii_modal.selected_code, 196);

    // Enter submits CP437 character
    assert_eq!(ascii_modal.handle_key(KeyCode::Enter), Some(Some('─')));

    // Verify 3-digit decimal badge rendering in buffers
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 30);
    let mut color_buf = Buffer::empty(area);
    color_modal.render(area, &styles, &mut color_buf);
    let color_text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| color_buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        color_text.contains("Color: 017"),
        "Expected color modal to display 3-digit decimal badge 'Color: 017', got: {}",
        color_text
    );
    assert!(
        color_text.contains(" X"),
        "Expected color modal to display uppercase 'X' indicator for selected color, got: {}",
        color_text
    );

    let mut ascii_buf = Buffer::empty(area);
    let (inner, origin) = ascii_modal.render(area, &styles, &mut ascii_buf);
    let ascii_text: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| ascii_buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        ascii_text.contains("ASCII: 196"),
        "Expected ASCII modal to display 3-digit decimal badge 'ASCII: 196', got: {}",
        ascii_text
    );

    // Verify clicking [X] on AsciiGridModal dismisses the modal
    let close_col = inner.x + inner.width - 2;
    let close_row = inner.y.saturating_sub(1);
    let mouse_close = crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column: close_col,
        row: close_row,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert_eq!(
        ascii_modal.handle_mouse(mouse_close, origin),
        Some(None),
        "Clicking [X] on AsciiGridModal must dismiss modal"
    );

    // Verify clicking [X] on ColorGridModal dismisses the modal
    let (color_inner, color_origin) = color_modal.render(area, &styles, &mut color_buf);
    let color_close_col = color_inner.x + color_inner.width - 2;
    let color_close_row = color_inner.y.saturating_sub(1);
    let color_mouse_close = crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column: color_close_col,
        row: color_close_row,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert_eq!(
        color_modal.handle_mouse(color_mouse_close, color_origin),
        Some(None),
        "Clicking [X] on ColorGridModal must dismiss modal"
    );
}

#[test]
fn test_file_picker_navigation() {
    let defaults_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../defaults");
    let mut picker = FilePickerModal::new("Pick Configuration", &defaults_dir, false);
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Render picker
    let mut buf = Buffer::empty(area);
    picker.render(area, &styles, &mut buf);
    let content = format!("{:?}", buf);

    assert!(content.contains("Pick Configuration"));
    assert!(content.contains("bashmenu.yml"));

    // Test toggle hidden files with dotfiles in temporary directory
    let temp_dir = std::env::temp_dir().join("bm_test_file_picker_hidden");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("visible.txt"), "hello").unwrap();
    std::fs::write(temp_dir.join(".hidden.txt"), "secret").unwrap();

    let mut tmp_picker = FilePickerModal::new("Test Hidden", &temp_dir, false);
    assert!(!tmp_picker.show_hidden);

    let mut tmp_buf = Buffer::empty(area);
    tmp_picker.render(area, &styles, &mut tmp_buf);
    let tmp_content = format!("{:?}", tmp_buf);
    assert!(tmp_content.contains("visible.txt"));
    assert!(!tmp_content.contains(".hidden.txt"));
    assert!(tmp_content.contains("[h] Show Hidden"));

    // Toggle via 'h' key
    tmp_picker.handle_key(KeyCode::Char('h'));
    assert!(tmp_picker.show_hidden);
    let mut tmp_buf2 = Buffer::empty(area);
    tmp_picker.render(area, &styles, &mut tmp_buf2);
    let tmp_content2 = format!("{:?}", tmp_buf2);
    assert!(tmp_content2.contains("visible.txt"));
    assert!(tmp_content2.contains(".hidden.txt"));
    assert!(tmp_content2.contains("[h] Hide Hidden"));

    // Toggle back via '.' key
    tmp_picker.handle_key(KeyCode::Char('.'));
    assert!(!tmp_picker.show_hidden);

    // Toggle via Ctrl+H
    tmp_picker
        .handle_key_with_modifiers(KeyCode::Char('h'), crossterm::event::KeyModifiers::CONTROL);
    assert!(tmp_picker.show_hidden);

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_file_picker_relative_dot_resolves_parent_navigation() {
    // When initialized with Path::new("."), picker must resolve to absolute path
    // and provide ".. (Parent Directory)" allowing traversal outside project root.
    let mut picker = FilePickerModal::new("Browse Directory", Path::new("."), false);
    assert!(
        picker.current_dir.is_absolute(),
        "current_dir must be resolved to absolute path: {:?}",
        picker.current_dir
    );

    // Initial item 0 must be ".. (Parent Directory)" when not at filesystem root
    picker.selected_idx = 0;
    assert_eq!(
        picker.selected_item_name(),
        Some(".. (Parent Directory)"),
        "Picker initialized with '.' must offer '.. (Parent Directory)'"
    );

    let initial_dir = picker.current_dir.clone();
    let expected_parent = initial_dir.parent().unwrap().to_path_buf();

    // Select ".. (Parent Directory)" and press Enter to navigate up
    let res = picker.handle_key(KeyCode::Enter);
    assert!(
        res.is_none(),
        "Entering parent folder remains inside picker"
    );
    assert_eq!(
        picker.current_dir, expected_parent,
        "current_dir must advance to parent directory"
    );

    // In parent directory, ".. (Parent Directory)" must continue offering traversal
    if expected_parent.parent().is_some() {
        picker.selected_idx = 0;
        assert_eq!(
            picker.selected_item_name(),
            Some(".. (Parent Directory)"),
            "Parent directory listing must continue offering parent traversal"
        );
    }
}

#[test]
fn test_file_picker_save_as_mode() {
    let temp_dir = std::env::temp_dir().join(format!("bm_test_fp_save_as_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let sub_dir = temp_dir.join("subfolder");
    std::fs::create_dir_all(&sub_dir).unwrap();
    std::fs::write(temp_dir.join("existing.txt"), "hello").unwrap();

    let mut picker = FilePickerModal::new("Save File As", &temp_dir, false)
        .with_save_as(true)
        .with_file_name("default.txt");

    assert!(picker.is_save_as);
    assert_eq!(picker.file_name_input, "default.txt");
    // Initial focus starts on the top control: File Browser List
    assert_eq!(picker.focused_control, bashmenu_tui::FilePickerFocus::List);

    // Tab sequence (top to bottom, left to right):
    // 1. Jump to "File name:" input field
    picker.handle_key(KeyCode::Tab);
    assert_eq!(
        picker.focused_control,
        bashmenu_tui::FilePickerFocus::FileNameInput
    );
    // 2. Jump to [ Save ] button
    picker.handle_key(KeyCode::Tab);
    assert_eq!(
        picker.focused_control,
        bashmenu_tui::FilePickerFocus::SaveButton
    );
    // 3. Jump to [ Cancel ] button
    picker.handle_key(KeyCode::Tab);
    assert_eq!(
        picker.focused_control,
        bashmenu_tui::FilePickerFocus::CancelButton
    );
    // 4. Cycle back to File Browser List
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.focused_control, bashmenu_tui::FilePickerFocus::List);
    // Jump back to FileNameInput for text editing
    picker.handle_key(KeyCode::Tab);
    assert_eq!(
        picker.focused_control,
        bashmenu_tui::FilePickerFocus::FileNameInput
    );

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let inner = picker.render(area, &styles, &mut buf);
    let rendered = format!("{:?}", buf);

    assert!(rendered.contains("Save File As"));
    assert!(rendered.contains("File name:"));
    assert!(rendered.contains("[ Save ]"));
    assert!(rendered.contains("[ Cancel ]"));

    // Test typing in input box
    picker.handle_key(KeyCode::Backspace);
    picker.handle_key(KeyCode::Backspace);
    picker.handle_key(KeyCode::Backspace);
    picker.handle_key(KeyCode::Backspace);
    for c in ".md".chars() {
        picker.handle_key(KeyCode::Char(c));
    }
    assert_eq!(picker.file_name_input, "default.md");

    // Press enter in input box -> saves to current dir
    let res = picker.handle_key(KeyCode::Enter);
    assert_eq!(res, Some(Some(temp_dir.join("default.md"))));

    // Test selecting a subfolder in the browser area and saving
    let mut picker2 = FilePickerModal::new("Save File As", &temp_dir, false)
        .with_save_as(true)
        .with_file_name("my_file.rs");

    // Switch focus to list and find subfolder
    picker2.focused_control = bashmenu_tui::FilePickerFocus::List;
    while picker2.selected_item_name() != Some("subfolder")
        && picker2.selected_idx + 1 < picker2.item_count()
    {
        picker2.handle_key(KeyCode::Down);
    }
    assert_eq!(picker2.selected_item_name(), Some("subfolder"));

    // Switch focus to FileNameInput and press enter
    picker2.focused_control = bashmenu_tui::FilePickerFocus::FileNameInput;
    let res2 = picker2.handle_key(KeyCode::Enter);
    assert_eq!(res2, Some(Some(sub_dir.join("my_file.rs"))));

    // Test clicking [ Save ] button with mouse (using solved modal-buttons slot)
    let mut picker3 = FilePickerModal::new("Save File As", &temp_dir, false)
        .with_save_as(true)
        .with_file_name("button_saved.txt");
    let (fp_w, fp_h) = picker3.dialog_dimensions(area);
    let fp_layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::FilePicker);
    let fp_flags = bashmenu_tui::ModalEvalFlags::default()
        .with_flag("is_save_as", true)
        .with_flag("has_buttons", true)
        .with_flag("has_footer", false);
    let fp_geom = bashmenu_tui::solve_modal_in_area(area, fp_w, fp_h, &fp_layout, &fp_flags);
    let btn_y = fp_geom
        .slot("modal-buttons")
        .map(|r| r.y)
        .unwrap_or(inner.y + inner.height - 1);
    let save_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner.x + 4,
        row: btn_y,
        modifiers: KeyModifiers::NONE,
    };
    let res3 = picker3.handle_mouse(save_click, area);
    assert_eq!(res3, Some(Some(temp_dir.join("button_saved.txt"))));

    // Test clicking [ Cancel ] button with mouse
    let cancel_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner.x + 15,
        row: btn_y,
        modifiers: KeyModifiers::NONE,
    };
    let res_cancel = picker3.handle_mouse(cancel_click, area);
    assert_eq!(res_cancel, Some(None));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_file_picker_mouse_clicks_match_html_layout_slots() {
    use bashmenu_tui::FilePickerModal;

    let temp_dir =
        std::env::temp_dir().join(format!("bashmenu_fp_mouse_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let sub_dir = temp_dir.join("alpha_folder");
    let nested_file = sub_dir.join("nested.txt");
    let root_file = temp_dir.join("beta_file.txt");
    std::fs::create_dir_all(&sub_dir).unwrap();
    std::fs::write(&nested_file, "hi").unwrap();
    std::fs::write(&root_file, "hello").unwrap();

    let area = Rect::new(0, 0, 100, 30);
    let styles = ResolvedThemeStyles::default();
    let mut picker = FilePickerModal::new("Choose File", &temp_dir, false);
    let mut buf = Buffer::empty(area);
    let _ = picker.render(area, &styles, &mut buf);

    // Solve the exact HTML layout slots used by FilePickerModal::render
    let (fp_w, fp_h) = picker.dialog_dimensions(area);
    let fp_layout = bashmenu_tui::active_modal_layout(bashmenu_tui::ModalLayoutKind::FilePicker);
    let fp_flags = bashmenu_tui::ModalEvalFlags::default()
        .with_flag("is_save_as", false)
        .with_flag("has_buttons", false)
        .with_flag("has_footer", true);
    let fp_geom = bashmenu_tui::solve_modal_in_area(area, fp_w, fp_h, &fp_layout, &fp_flags);
    let list_rect = fp_geom.slot("file-list").expect("file-list slot");
    let footer_rect = fp_geom.slot("modal-footer").expect("modal-footer slot");

    // Items in temp_dir: [0] ".. (Parent Directory)", [1] "alpha_folder", [2] "beta_file.txt"
    // 1. Clicking outside horizontal bounds on row 2 must NOT select/activate beta_file.txt
    let outside_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list_rect.x.saturating_sub(2),
        row: list_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(outside_click, area), None);
    assert_eq!(picker.current_dir, temp_dir.canonicalize().unwrap());

    // 2. Clicking row 1 ("alpha_folder") enters alpha_folder
    let folder_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list_rect.x + 4,
        row: list_rect.y + 1,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(folder_click, area), None);
    assert_eq!(picker.current_dir, sub_dir.canonicalize().unwrap());

    // 3. Clicking row 0 (".. (Parent Directory)") navigates back to temp_dir
    let parent_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list_rect.x + 4,
        row: list_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(parent_click, area), None);
    assert_eq!(picker.current_dir, temp_dir.canonicalize().unwrap());

    // 4. Clicking row 2 ("beta_file.txt") picks that exact file
    let file_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list_rect.x + 4,
        row: list_rect.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        picker.handle_mouse(file_click, area),
        Some(Some(root_file.canonicalize().unwrap()))
    );

    // 5. Clicking "[h] Show Hidden" in the footer toggles show_hidden
    let mut picker_footer = FilePickerModal::new("Choose File", &temp_dir, false);
    assert!(!picker_footer.show_hidden);
    let select_hint = format!("[Enter] {}", bashmenu_core::t!("common.gutters.select"));
    let hidden_col = footer_rect.x + 2 + select_hint.len() as u16 + 3 + 1;
    let hidden_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: hidden_col,
        row: footer_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker_footer.handle_mouse(hidden_click, area), None);
    assert!(picker_footer.show_hidden);

    // 6. Save As mode: out-of-bounds list click is ignored; folder click selects then enters
    let mut save_picker = FilePickerModal::new("Save File As", &temp_dir, false)
        .with_save_as(true)
        .with_file_name("out.txt");
    let save_flags = bashmenu_tui::ModalEvalFlags::default()
        .with_flag("is_save_as", true)
        .with_flag("has_buttons", true)
        .with_flag("has_footer", false);
    let (sw, sh) = save_picker.dialog_dimensions(area);
    let save_geom = bashmenu_tui::solve_modal_in_area(area, sw, sh, &fp_layout, &save_flags);
    let save_list = save_geom.slot("file-list").expect("save-as file-list slot");

    let save_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: save_list.x + save_list.width + 1,
        row: save_list.y + 1,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(save_picker.handle_mouse(save_outside, area), None);
    assert_eq!(save_picker.selected_idx, 0);

    let save_folder_click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: save_list.x + 4,
        row: save_list.y + 1,
        modifiers: KeyModifiers::NONE,
    };
    // First click highlights alpha_folder
    assert_eq!(save_picker.handle_mouse(save_folder_click, area), None);
    assert_eq!(save_picker.selected_idx, 1);
    assert_eq!(save_picker.current_dir, temp_dir.canonicalize().unwrap());
    // Second click enters alpha_folder
    assert_eq!(save_picker.handle_mouse(save_folder_click, area), None);
    assert_eq!(save_picker.current_dir, sub_dir.canonicalize().unwrap());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_note_viewer_footer_wrapping() {
    use bashmenu_tui::{NoteViewerAction, NoteViewerModal};

    let mut viewer = NoteViewerModal::new(
        "Meeting Notes",
        "/tmp/notes.yml",
        "Discussion on architecture and next steps for BashMenu.",
    );
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 70, 20);

    // Render into narrow area to trigger wrapping
    let mut buf = Buffer::empty(area);
    let inner = viewer.render(area, &styles, &mut buf);
    assert!(inner.width > 0);
    assert!(inner.height > 0);

    // Verify key bindings
    assert_eq!(
        viewer.handle_key(KeyCode::Char('e')),
        NoteViewerAction::Edit
    );
    assert_eq!(
        viewer.handle_key(KeyCode::Char('m')),
        NoteViewerAction::Rename
    );
    assert_eq!(
        viewer.handle_key(KeyCode::Char('d')),
        NoteViewerAction::Delete
    );
    assert_eq!(viewer.handle_key(KeyCode::Esc), NoteViewerAction::Close);
}

#[test]
fn test_note_editor_modal_typing_and_saving() {
    use crossterm::event::KeyModifiers;

    let mut editor = NoteEditorModal::new("Shopping List", "/tmp/shopping.yml", "- [ ] Apples");

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Move cursor to end of first line
    editor.cursor_col = editor.lines[0].len();

    // Press Enter: should auto-continue bullet "- [ ] " on next line
    editor.handle_key(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(editor.lines.len(), 2);
    assert_eq!(editor.lines[1], "- [ ] ");

    // Type "Bananas"
    for c in "Bananas".chars() {
        editor.handle_key(KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(editor.lines[1], "- [ ] Bananas");

    // Render editor modal
    let mut buf = Buffer::empty(area);
    let inner = editor.render(area, &styles, &mut buf);
    assert!(inner.width > 0);

    // Save with Ctrl+S
    let act = editor.handle_key(KeyCode::Char('s'), KeyModifiers::CONTROL);
    match act {
        NoteEditorAction::Save(content) => {
            assert_eq!(editor.title, "Shopping List");
            assert!(content.contains("- [ ] Apples"));
            assert!(content.contains("- [ ] Bananas"));
        }
        _ => panic!("Expected Save action on Ctrl+S"),
    }
}

#[test]
fn test_note_editor_soft_wrapping_and_no_line_numbers() {
    use crossterm::event::KeyModifiers;

    // Create a note with a long line (70 characters)
    let long_line =
        "This is a very long line in a notebook note that should wrap across lines cleanly.";
    let mut editor = NoteEditorModal::new("Wrapped Note", "/tmp/wrapped.yml", long_line);
    editor.last_inner_w = 30;

    // Compute visual lines with a narrow width of 30
    let (vlines, cur_vidx) = editor.compute_visual_lines(30);
    assert!(
        vlines.len() >= 3,
        "70 chars wrapped at 30 should yield at least 3 visual lines"
    );
    assert_eq!(cur_vidx, 0);

    // Press Down key: cursor should move to second visual line within the same logical line
    editor.handle_key(KeyCode::Down, KeyModifiers::NONE);
    let (_, next_vidx) = editor.compute_visual_lines(30);
    assert_eq!(next_vidx, 1);
    assert_eq!(editor.cursor_row, 0, "Still on logical line 0");
    assert!(
        editor.cursor_col >= 30,
        "Cursor column advanced into second chunk"
    );

    // Render into buffer and verify line numbers (e.g. ' 1 ') are not rendered
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 40, 20);
    let mut buf = Buffer::empty(area);
    editor.render(area, &styles, &mut buf);
    let content = format!("{:?}", buf);
    assert!(
        !content.contains(" 1  ") && !content.contains(" 1 │"),
        "Line numbers must not be rendered"
    );
    assert!(content.contains("This is a very long"));
}

#[test]
fn test_note_viewer_markdown_code_rendering() {
    use bashmenu_tui::NoteViewerModal;

    let md_note = "\
# BashMenu Release

Run the test suite with `cargo test`:

```bash
cargo test --workspace
```

- [ ] Unfinished task
- [x] Finished task

> Documentation note
";

    let mut viewer = NoteViewerModal::new("Preview Test", "/tmp/test.yml", md_note);
    viewer.show_completed = true;
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 70, 25);
    let mut buf = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf);

    let content = format!("{:?}", buf);
    // Header rendered
    assert!(content.contains("# BashMenu Release"));
    // Code block frame and content rendered
    assert!(content.contains("┌─ [bash]"));
    assert!(content.contains("│ cargo test --workspace"));
    assert!(content.contains("└─"));
    // Checkboxes rendered
    assert!(content.contains("- [ ] Unfinished task"));
    assert!(content.contains("- [x] Finished task"));
    // Blockquote rendered
    assert!(content.contains("│ Documentation note"));
}

#[test]
fn test_note_editor_word_wrapping_and_end_key_enter() {
    use crossterm::event::KeyModifiers;

    let text = "- [ ] Appears to be some conflict with the autocomplete in the notes editors. Pressing enter at the end of an existing checkbox line, seems to grab characters from the beginning of the line and appending them to the new autocreated checkbox";
    let mut editor = NoteEditorModal::new("Bug Repro", "/tmp/repro.yml", text);
    editor.last_inner_w = 40;

    // Word wrap check: no word split
    let (vlines, _) = editor.compute_visual_lines(40);
    for vl in &vlines {
        let chunk: String = vl.chars.iter().collect();
        assert!(chunk.len() <= 40);
    }

    // Press End key: cursor MUST jump to the logical end of the line
    editor.handle_key(KeyCode::End, KeyModifiers::NONE);
    assert_eq!(editor.cursor_col, text.chars().count());

    // Press Enter at the end of the line: must create clean empty new checkbox
    editor.handle_key(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(editor.lines.len(), 2);
    assert_eq!(editor.lines[0], text);
    assert_eq!(editor.lines[1], "- [ ] ");
    assert_eq!(editor.cursor_col, 6);
}

#[test]
fn test_note_editor_mouse_click_places_cursor() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

    let text = "Line 0: First note row\nLine 1: Second note row with some words";
    let mut editor = NoteEditorModal::new("Mouse Test", "/tmp/mouse.yml", text);
    editor.last_inner_w = 60;

    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);
    let inner = editor.render(area, &styles, &mut buf);

    // Initial cursor at (0, 0)
    assert_eq!(editor.cursor_row, 0);
    assert_eq!(editor.cursor_col, 0);

    // Click on row 1, col 10
    let click_ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner.x + 2 + 10,
        row: inner.y + 1 + 1,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    editor.handle_mouse(click_ev, area);
    assert_eq!(editor.cursor_row, 1);
    assert_eq!(editor.cursor_col, 10);
}

#[test]
fn test_headings_and_viewer_no_background_artifact() {
    use bashmenu_tui::{HelpModal, NoteViewerModal};
    use ratatui::style::{Color, Modifier, Style};

    // Simulate a dark theme like alaska-mountain with background 235
    let styles = ResolvedThemeStyles {
        background: Color::Indexed(235),
        highlight: Style::default().bg(Color::Cyan),
        ..Default::default()
    };

    // 1. HelpModal ## and ### headings and text must match styles.background (not Reset/Black or Cyan)
    let help_text = "## Secondary Section\n### Sub Section\nRegular help content line";
    let help = HelpModal::new("Help Test", help_text);
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    help.render(area, &styles, &mut buf);

    // Check cells: any cell with letters must have bg == Color::Indexed(235)
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = buf.cell((x, y)).unwrap();
            let sym = cell.symbol();
            if sym == "S" || sym == "R" {
                assert_eq!(
                    cell.style().bg,
                    Some(Color::Indexed(235)),
                    "Text must have popup window background (235), not black/Reset"
                );
            }
        }
    }

    // 2. NoteViewerModal: no '►' indicator, selected item is inverted with Modifier::REVERSED
    let note = "## Task Heading\n- [ ] Yellow item with text";
    let mut viewer = NoteViewerModal::new("Viewer Test", "/tmp/v.yml", note);
    viewer.selected_line = 1;
    let mut buf2 = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf2);

    let content = format!("{:?}", buf2);
    assert!(!content.contains('►'), "► indicator must not be rendered");

    // The selected line 1 ('Yellow item with text') must have REVERSED modifier
    let mut found_reversed = false;
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = buf2.cell((x, y)).unwrap();
            if cell.symbol() == "Y" {
                assert_eq!(
                    cell.style().bg,
                    Some(Color::Indexed(235)),
                    "Background must match styles.background"
                );
                assert!(
                    cell.style().add_modifier.contains(Modifier::REVERSED),
                    "Selected item text must be inverted (REVERSED)"
                );
                found_reversed = true;
            }
        }
    }
    assert!(found_reversed, "Must find selected inverted item cell");
}

#[test]
fn test_help_modal_renders_at_90_percent_width() {
    use bashmenu_tui::HelpModal;

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 120, 30);
    let mut buf = Buffer::empty(area);

    let help = HelpModal::new("Wide Help", "Sample help text line.");
    let inner = help.render(area, &styles, &mut buf);

    // 90% of 120 is 108. Inner width is 108 - 2 borders = 106.
    assert_eq!(inner.width, 106);
}

#[test]
fn test_help_modal_renders_markdown_table() {
    use bashmenu_tui::HelpModal;
    use ratatui::style::{Color, Style};

    let styles = ResolvedThemeStyles {
        background: Color::Indexed(236),
        text: Style::default().fg(Color::White),
        accent: Style::default().fg(Color::Yellow),
        ..Default::default()
    };
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);

    let md_table = "\
# Table Title

| Syntax | Action |
| :--- | :--- |
| `F1` | Help Manual |
| `^S` | Save File |
";
    let help = HelpModal::new("Table Test", md_table);
    help.render(area, &styles, &mut buf);

    // Look for box drawing characters ┌, ┬, ┐, │, ├, ┼, ┤, └, ┴, ┘
    let mut found_top_left = false;
    let mut found_pipe = false;
    let mut found_header = false;
    let mut found_cell = false;

    for y in 0..area.height {
        let mut row_str = String::new();
        for x in 0..area.width {
            let cell = buf.cell((x, y)).unwrap();
            row_str.push_str(cell.symbol());
            if cell.symbol() == "┌" {
                found_top_left = true;
            }
            if cell.symbol() == "│" {
                found_pipe = true;
            }
        }
        if row_str.contains("Syntax") && row_str.contains("Action") {
            found_header = true;
        }
        if row_str.contains("`F1`") && row_str.contains("Help Manual") {
            found_cell = true;
        }
    }

    assert!(found_top_left, "Must render box-drawing top border ┌");
    assert!(found_pipe, "Must render vertical column divider │");
    assert!(
        found_header,
        "Must render table header row with Syntax and Action"
    );
    assert!(
        found_cell,
        "Must render table data row with `F1` and Help Manual"
    );
}

#[test]
fn test_modal_frame_close_button_rendering_and_clicking() {
    use bashmenu_tui::{is_close_button_clicked, render_modal_frame, HelpModal};
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::style::{Color, Style};

    let styles = ResolvedThemeStyles {
        border: Color::Cyan,
        window_close_button: Style::default().fg(Color::Red),
        ..Default::default()
    };
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);

    let inner = render_modal_frame(area, 60, 15, "Close Test", &styles, &mut buf);

    // Verify top border title format: ┌─[ Close Test ]─────...
    let top_y = inner.y - 1;
    let corner_x = inner.x - 1;
    assert_eq!(buf[(corner_x, top_y)].symbol(), "┌");
    assert_eq!(buf[(corner_x + 1, top_y)].symbol(), "─");
    assert_eq!(buf[(corner_x + 2, top_y)].symbol(), "[");

    // Top-right corner character is at inner.x + inner.width.
    // Close button [X] is at inner.x + inner.width - 3 .. -1.
    let close_start = inner.x + inner.width - 3;

    let cell_bracket_open = buf.cell((close_start, top_y)).unwrap();
    assert_eq!(cell_bracket_open.symbol(), "[");
    assert_eq!(cell_bracket_open.style().fg, Some(Color::Cyan));

    let cell_x = buf.cell((close_start + 1, top_y)).unwrap();
    assert_eq!(cell_x.symbol(), "X");
    assert_eq!(cell_x.style().fg, Some(Color::Red));

    let cell_bracket_close = buf.cell((close_start + 2, top_y)).unwrap();
    assert_eq!(cell_bracket_close.symbol(), "]");
    assert_eq!(cell_bracket_close.style().fg, Some(Color::Cyan));

    // Verify click detection
    assert!(is_close_button_clicked(inner, top_y, close_start + 1));
    assert!(!is_close_button_clicked(inner, top_y + 1, close_start + 1));

    // Verify HelpModal mouse click on close button dismisses modal
    let mut help = HelpModal::new("Help", "Content");
    let help_inner = help.render(area, &styles, &mut buf);
    let help_close_x = help_inner.x + help_inner.width - 2; // 'X' position
    let help_top_y = help_inner.y - 1;
    let mouse_ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: help_close_x,
        row: help_top_y,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert!(help.handle_mouse(mouse_ev, area));
}

#[test]
fn test_note_viewer_hidden_completed_items_not_selectable() {
    use bashmenu_tui::NoteViewerModal;
    use crossterm::event::KeyCode;

    let note = "- [x] Done item 1\n- [ ] Todo item 2\n- [x] Done item 3\n- [ ] Todo item 4";
    let mut viewer = NoteViewerModal::new("Viewer", "/tmp/v.yml", note);
    // Initially show_completed is false, so items 0 and 2 are hidden
    assert!(!viewer.show_completed);

    // Initial navigation should only step between index 1 and 3
    viewer.handle_key(KeyCode::Home);
    assert_eq!(viewer.selected_line, 1, "First visible item is index 1");

    viewer.handle_key(KeyCode::Down);
    assert_eq!(
        viewer.selected_line, 3,
        "Next visible item is index 3, skipping hidden index 2"
    );

    viewer.handle_key(KeyCode::Up);
    assert_eq!(viewer.selected_line, 1, "Previous visible item is index 1");
}

#[test]
fn test_note_viewer_and_editor_checkbox_margin_wrapping() {
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 40, 20);

    // 1. NoteViewerModal wraps checkbox items with margin
    let note =
        "- [ ] This is a very long checkbox note item that will wrap onto multiple visual lines";
    let mut viewer = NoteViewerModal::new("Viewer", "/tmp/v.yml", note);
    let mut buf = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf);

    // Line 1 should have "- [ ] This is a"
    // Line 2 should have "      very long" (prefixed with 6 spaces margin)
    let mut found_continuation_with_margin = false;
    for y in 0..area.height {
        let line_chars: String = (0..area.width)
            .map(|x| buf.cell((x, y)).unwrap().symbol().to_string())
            .collect();
        if line_chars.contains("      ")
            && (line_chars.contains("very")
                || line_chars.contains("checkbox")
                || line_chars.contains("wrap"))
        {
            found_continuation_with_margin = true;
            break;
        }
    }
    assert!(
        found_continuation_with_margin,
        "NoteViewer must prepend continuation lines with margin spaces"
    );

    // 2. NoteEditorModal compute_visual_lines wraps checkbox items with margin
    let editor = NoteEditorModal::new("Editor", "/tmp/e.yml", note);
    let (vlines, _) = editor.compute_visual_lines(30);
    assert!(
        vlines.len() >= 2,
        "Long line must wrap into multiple visual lines"
    );
    assert_eq!(
        vlines[0].indent_margin, 0,
        "First chunk has no extra indent margin"
    );
    assert_eq!(
        vlines[1].indent_margin, 6,
        "Continuation chunk must have 6 spaces margin"
    );
}

#[test]
fn test_note_viewer_and_editor_unordered_list_margin_wrapping() {
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 40, 20);

    // 1. NoteViewerModal wraps bullet items with indent and margin
    let note =
        "  - This is an indented bullet item that will wrap onto multiple visual lines cleanly";
    let mut viewer = NoteViewerModal::new("Viewer", "/tmp/v.yml", note);
    let mut buf = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf);

    // First visual line should have "  • " (2 spaces indent)
    // Continuation line should have "    " (2 indent + 2 marker = 4 spaces margin)
    let mut found_bullet_continuation = false;
    for y in 0..area.height {
        let line_chars: String = (0..area.width)
            .map(|x| buf.cell((x, y)).unwrap().symbol().to_string())
            .collect();
        if line_chars.contains("    ")
            && (line_chars.contains("bullet")
                || line_chars.contains("wrap")
                || line_chars.contains("lines"))
        {
            found_bullet_continuation = true;
            break;
        }
    }
    assert!(
        found_bullet_continuation,
        "NoteViewer must prepend unordered list continuation lines with margin spaces matching indentation"
    );

    // 2. NoteEditorModal compute_visual_lines wraps bullet items with margin
    let editor = NoteEditorModal::new("Editor", "/tmp/e.yml", note);
    let (vlines, _) = editor.compute_visual_lines(30);
    assert!(
        vlines.len() >= 2,
        "Long bullet item must wrap into multiple visual lines"
    );
    assert_eq!(
        vlines[0].indent_margin, 0,
        "First chunk has no extra indent margin"
    );
    assert_eq!(
        vlines[1].indent_margin, 4,
        "Continuation chunk must have 4 spaces margin (2 indent + 2 marker)"
    );
}

#[test]
fn test_note_viewer_full_edit_action() {
    use crossterm::event::KeyCode;

    let mut viewer = NoteViewerModal::new("Test Note", "/tmp/notes.yml", "# Content");

    // Pressing 'f' triggers FullEdit
    assert_eq!(
        viewer.handle_key(KeyCode::Char('f')),
        NoteViewerAction::FullEdit
    );
    // Pressing 'F' triggers FullEdit
    assert_eq!(
        viewer.handle_key(KeyCode::Char('F')),
        NoteViewerAction::FullEdit
    );
    // Pressing F3 triggers FullEdit
    assert_eq!(viewer.handle_key(KeyCode::F(3)), NoteViewerAction::FullEdit);

    // Render should include [F] Full Edit in footer
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf);

    let mut found_full_edit = false;
    for y in 0..area.height {
        let line_chars: String = (0..area.width)
            .map(|x| buf.cell((x, y)).unwrap().symbol().to_string())
            .collect();
        if line_chars.contains("[F] Full Edit") {
            found_full_edit = true;
            break;
        }
    }
    assert!(found_full_edit, "Footer must contain '[F] Full Edit'");
}

#[test]
fn test_modal_no_triangle_indicator() {
    use bashmenu_tui::{ColorGridModal, FilePickerModal, ThemePickerModal};

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // 1. ThemePickerModal
    let mut theme_picker =
        ThemePickerModal::new(vec!["theme1".to_string(), "theme2".to_string()], "theme1");
    let mut buf1 = Buffer::empty(area);
    theme_picker.render(area, &styles, &mut buf1);
    let s1 = format!("{:?}", buf1);
    assert!(!s1.contains('►'), "ThemePickerModal must not render '►'");

    // 2. FilePickerModal
    let mut file_picker = FilePickerModal::new("Pick File", &std::path::PathBuf::from("/"), false);
    let mut buf2 = Buffer::empty(area);
    file_picker.render(area, &styles, &mut buf2);
    let s2 = format!("{:?}", buf2);
    assert!(!s2.contains('►'), "FilePickerModal must not render '►'");

    // 3. ColorGridModal
    let grid_picker = ColorGridModal::new("Color Grid", 10);
    let mut buf3 = Buffer::empty(area);
    grid_picker.render(area, &styles, &mut buf3);
    let s3 = format!("{:?}", buf3);
    assert!(!s3.contains('►'), "ColorGridModal must not render '►'");
}

#[test]
fn test_toggle_modal_interaction() {
    let mut modal = ToggleModal::new(
        "Toggle Nerd Fonts",
        "Enable colorful menu emojis and Nerd Fonts?",
    );
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Initial focus is True (0)
    assert_eq!(modal.focused_idx, 0);

    // Tab moves to False (1)
    modal.handle_key(KeyCode::Tab);
    assert_eq!(modal.focused_idx, 1);

    // Tab moves to Cancel (2)
    modal.handle_key(KeyCode::Tab);
    assert_eq!(modal.focused_idx, 2);

    // Tab wraps to True (0)
    modal.handle_key(KeyCode::Tab);
    assert_eq!(modal.focused_idx, 0);

    // Enter returns Some(ToggleChoice::True)
    assert_eq!(modal.handle_key(KeyCode::Enter), Some(ToggleChoice::True));

    // Direct key shortcuts: 'f' returns False, 't' returns True, 'c' returns Cancel
    assert_eq!(
        modal.handle_key(KeyCode::Char('f')),
        Some(ToggleChoice::False)
    );
    assert_eq!(
        modal.handle_key(KeyCode::Char('t')),
        Some(ToggleChoice::True)
    );
    assert_eq!(
        modal.handle_key(KeyCode::Char('c')),
        Some(ToggleChoice::Cancel)
    );
    assert_eq!(modal.handle_key(KeyCode::Esc), Some(ToggleChoice::Cancel));

    // Rendering test
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let s = format!("{:?}", buf);
    assert!(s.contains("Toggle Nerd Fonts"));
    assert!(s.contains("True"));
    assert!(s.contains("False"));
    assert!(s.contains("Cancel"));
}

#[test]
fn test_radio_modal_interaction() {
    let options = vec![
        ("default".to_string(), "Default ($EDITOR)".to_string()),
        ("builtin".to_string(), "Built-in (BashEdit)".to_string()),
        ("vim".to_string(), "Vim".to_string()),
    ];
    let mut modal = RadioModal::new(
        "Pager Text Editor",
        "Select editor launched when pressing [e] in pager:",
        options,
        "default",
    );
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    assert_eq!(modal.selected_val, "default");
    assert_eq!(modal.cursor_idx, 0);

    // Down key moves cursor to option 1 ("builtin")
    modal.handle_key(KeyCode::Down);
    assert_eq!(modal.cursor_idx, 1);

    // Space key selects current cursor option ("builtin")
    modal.handle_key(KeyCode::Char(' '));
    assert_eq!(modal.selected_val, "builtin");

    // Number key '3' immediately selects option 3 ("vim")
    modal.handle_key(KeyCode::Char('3'));
    assert_eq!(modal.selected_val, "vim");

    // Enter confirms selection
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        Some(Some("vim".to_string()))
    );

    // Esc cancels
    assert_eq!(modal.handle_key(KeyCode::Esc), Some(None));

    // Rendering test
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let s = format!("{:?}", buf);
    assert!(s.contains("Pager Text Editor"));
    assert!(s.contains("Default ($EDITOR)"));
    assert!(s.contains("Built-in (BashEdit)"));
    assert!(s.contains("Vim"));
    assert!(s.contains("●"));
}

#[test]
fn test_radio_modal_overflow_marquee_and_ellipsis() {
    let options = vec![
        (
            "below_items".to_string(),
            "Below \"Notes [{notebooks_dir}/notes.yml]\" (as items)".to_string(),
        ),
        (
            "below_folder".to_string(),
            "Below \"Notes [{notebooks_dir}/notes.yml]\" (as subfolder)".to_string(),
        ),
    ];
    let mut modal = RadioModal::new(
        "Import Menu",
        "Import \"New submenu\" (9 items):",
        options,
        "below_items",
    );
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    let row_text = |buf: &Buffer, y: u16, x_start: u16, x_end: u16| -> String {
        (x_start..x_end)
            .map(|x| buf[(x, y)].symbol())
            .collect::<String>()
    };

    // Initial render at offset 0
    let mut buf0 = Buffer::empty(area);
    let inner = modal.render(area, &styles, &mut buf0);
    let opt0_y = inner.y + 3;
    let opt1_y = inner.y + 4;
    let right_border_x = inner.x + inner.width;

    // Unfocused overflowing row 2 should be cleanly truncated with an ellipsis
    let row1_before = row_text(&buf0, opt1_y, inner.x, right_border_x);
    assert!(
        row1_before.contains('…'),
        "Unfocused overflowing option should end with ellipsis, got: {row1_before:?}"
    );
    // Border must remain intact
    assert_eq!(buf0[(right_border_x, opt0_y)].symbol(), "│");
    assert_eq!(buf0[(right_border_x, opt1_y)].symbol(), "│");

    let row0_before = row_text(&buf0, opt0_y, inner.x, right_border_x);
    assert!(
        row0_before.contains("(●) 1. "),
        "Radio prefix must remain visible, got: {row0_before:?}"
    );

    // Tick marquee past initial pause (default 4 ticks) plus several scroll steps
    for _ in 0..12 {
        modal.tick_marquee();
    }
    assert!(modal.marquee.offset > 0);

    let mut buf1 = Buffer::empty(area);
    modal.render(area, &styles, &mut buf1);
    let row0_after = row_text(&buf1, opt0_y, inner.x, right_border_x);
    assert!(
        row0_after.contains("(●) 1. "),
        "Radio prefix must stay pinned while label marquees, got: {row0_after:?}"
    );
    assert_ne!(
        row0_before, row0_after,
        "Highlighted overflowing option must scroll via marquee"
    );
    assert_eq!(buf1[(right_border_x, opt0_y)].symbol(), "│");

    // Moving cursor resets marquee offset to 0
    modal.handle_key(KeyCode::Down);
    assert_eq!(modal.cursor_idx, 1);
    assert_eq!(modal.marquee.offset, 0);
}

#[test]
fn test_note_editor_initial_cursor_and_ctrl_word_navigation() {
    use crossterm::event::KeyModifiers;

    let content = "First line content.\nSecond line here.\nThird line ends.";
    let mut editor = NoteEditorModal::new("Test Note", "/tmp/n.yml", content).with_cursor(1, 0);

    // Initial position matches view mode selected_line (row 1, col 0)
    assert_eq!(editor.cursor_row, 1);
    assert_eq!(editor.cursor_col, 0);

    // Ctrl+Right moves word right -> "line" (col 7)
    editor.handle_key(KeyCode::Right, KeyModifiers::CONTROL);
    assert_eq!(editor.cursor_col, 7);

    // Ctrl+Right moves word right -> "here." (col 12)
    editor.handle_key(KeyCode::Right, KeyModifiers::CONTROL);
    assert_eq!(editor.cursor_col, 12);

    // Ctrl+Left moves word left -> "line" (col 7)
    editor.handle_key(KeyCode::Left, KeyModifiers::CONTROL);
    assert_eq!(editor.cursor_col, 7);

    // Ctrl+Left moves word left -> "Second" (col 0)
    editor.handle_key(KeyCode::Left, KeyModifiers::CONTROL);
    assert_eq!(editor.cursor_col, 0);
}

#[test]
fn test_input_modal_status_gutter_no_overflow_and_word_navigation() {
    use crossterm::event::KeyModifiers;

    let long_gutter = "| Theme: {theme} | {user} | Battery: {battery} ({battery_stat}) | {user.localip} | [b]{date_time_24_short}[/b]";
    let prompt = "Enter status gutter format. Available options: {user}, {battery}, {date}, {date_time_24}, {date_time_24_short}, {date_time_12}, {date_time_12_short}, {host}, {user-mode}, {version}, {utc_seconds}";
    let mut modal = InputModal::new("Configure Status Gutter", prompt, long_gutter);

    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);

    let inner = modal.render(area, &styles, &mut buf);
    assert!(inner.width > 0);

    // Verify right border is not overwritten by text:
    // Any cell to the right of the dialog right frame (inner.x + inner.width) should NOT contain input chars
    let right_boundary = inner.x + inner.width;
    for y in inner.y..inner.y + inner.height {
        for x in (right_boundary + 1)..area.width {
            let ch = buf[(x, y)].symbol();
            // Should be space or empty, not letters from input or prompt
            assert!(
                ch == " " || ch == "░",
                "Cell at ({}, {}) has unexpected character '{}' exceeding modal width",
                x,
                y,
                ch
            );
        }
    }

    // Test Ctrl+Left and Ctrl+Right word navigation in InputModal
    modal.cursor_pos = 0;
    modal.handle_key_with_modifiers(KeyCode::Right, KeyModifiers::CONTROL);
    assert!(modal.cursor_pos > 0);

    let next_pos = modal.cursor_pos;
    modal.handle_key_with_modifiers(KeyCode::Right, KeyModifiers::CONTROL);
    assert!(modal.cursor_pos > next_pos);

    modal.handle_key_with_modifiers(KeyCode::Left, KeyModifiers::CONTROL);
    assert_eq!(modal.cursor_pos, next_pos);
}

#[test]
fn test_note_viewer_and_editor_scrollbar_when_lines_exceed_window_height() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // 1. Short note: does NOT have more lines than window height -> NO scrollbar
    let short_note = "Short line 1\nShort line 2\n";
    let mut viewer_short = NoteViewerModal::new("Short Note", "/tmp/short.yml", short_note);
    let mut buf = Buffer::empty(area);
    let inner_short = viewer_short.render(area, &styles, &mut buf);
    let sb_x_short = inner_short.x + inner_short.width - 1;
    // Right border is at sb_x_short + 1
    assert_eq!(buf[(sb_x_short + 1, inner_short.y + 1)].symbol(), "│");
    // Column sb_x_short should NOT have scrollbar arrow '▲'
    assert_ne!(
        buf[(sb_x_short, inner_short.y + 1)].symbol(),
        "▲",
        "Short note should not render scrollbar arrow"
    );

    // 2. Long note: 50 lines -> HAS more lines than window height -> Renders scrollbar
    let mut long_lines = Vec::new();
    for i in 1..=50 {
        long_lines.push(format!("Note entry line number {}", i));
    }
    let long_note = long_lines.join("\n");
    let mut viewer_long = NoteViewerModal::new("Long Note", "/tmp/long.yml", &long_note);
    let mut buf_long = Buffer::empty(area);
    let inner_long = viewer_long.render(area, &styles, &mut buf_long);

    let sb_x = inner_long.x + inner_long.width - 1;
    // Right border must be at sb_x + 1
    assert_eq!(
        buf_long[(sb_x + 1, inner_long.y + 1)].symbol(),
        "│",
        "Right border must be at sb_x + 1"
    );

    // Scrollbar top arrow must be at sb_x, 1 character left of right border
    let content_start_y = inner_long.y + 1;
    assert_eq!(
        buf_long[(sb_x, content_start_y)].symbol(),
        "▲",
        "Top arrow '▲' must be rendered 1 char left of right border"
    );

    // Scrollbar thumb '█' must be rendered in column sb_x
    let mut found_thumb = false;
    let mut found_track = false;
    let mut down_arrow_y = 0;
    for y in content_start_y..inner_long.y + inner_long.height {
        let sym = buf_long[(sb_x, y)].symbol();
        if sym == "█" {
            found_thumb = true;
        } else if sym == "░" {
            found_track = true;
        } else if sym == "▼" {
            down_arrow_y = y;
        }
    }
    assert!(found_thumb, "Scrollbar thumb '█' must be rendered");
    assert!(found_track, "Scrollbar track '░' must be rendered");
    assert!(
        down_arrow_y > 0,
        "Scrollbar bottom arrow '▼' must be rendered"
    );

    // Test mouse interaction on scrollbar:
    // Clicking ▼ scrolls down
    let click_down = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: sb_x,
        row: down_arrow_y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    viewer_long.handle_mouse(click_down, area);
    assert!(
        viewer_long.scroll_offset > 0,
        "Clicking scrollbar down arrow must advance scroll_offset"
    );

    // Clicking ▲ scrolls back up
    let click_up = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: sb_x,
        row: content_start_y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    viewer_long.handle_mouse(click_up, area);
    assert_eq!(
        viewer_long.scroll_offset, 0,
        "Clicking scrollbar up arrow must reduce scroll_offset"
    );

    // 3. NoteEditorModal: long note also renders scrollbar
    let mut editor_long = NoteEditorModal::new("Edit Long Note", "/tmp/long.yml", &long_note);
    let mut buf_ed = Buffer::empty(area);
    let inner_ed = editor_long.render(area, &styles, &mut buf_ed);
    let sb_x_ed = inner_ed.x + inner_ed.width - 1;
    assert_eq!(buf_ed[(sb_x_ed + 1, inner_ed.y + 1)].symbol(), "│");
    assert_eq!(buf_ed[(sb_x_ed, inner_ed.y + 1)].symbol(), "▲");
}

#[test]
fn test_note_viewer_scrolling_when_show_done_enabled() {
    use bashmenu_tui::{NoteViewerAction, NoteViewerModal};
    use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // Create a note with 30 items: odd are completed [x], even are todo [ ]
    let mut note_lines = Vec::new();
    for i in 0..30 {
        if i % 2 == 1 {
            note_lines.push(format!("- [x] Completed task {}", i));
        } else {
            note_lines.push(format!("- [ ] Pending task {}", i));
        }
    }
    let note_content = note_lines.join("\n");
    let mut viewer = NoteViewerModal::new("Tasks Note", "/tmp/tasks.yml", &note_content);

    // Initial state: show_completed is false, only 15 pending tasks
    let mut buf = Buffer::empty(area);
    viewer.render(area, &styles, &mut buf);
    assert!(!viewer.show_completed);
    assert_eq!(viewer.scroll_offset, 0);

    // Press 'h' to enable "Show Done"
    viewer.handle_key(KeyCode::Char('h'));
    assert!(viewer.show_completed);

    // Re-render to update visible entries with completed tasks included
    viewer.render(area, &styles, &mut buf);
    assert_eq!(viewer.last_visible_raw_indices.len(), 30);

    // Arrow down through all 30 items
    for _ in 0..29 {
        viewer.handle_key(KeyCode::Down);
        viewer.render(area, &styles, &mut buf);
    }
    assert_eq!(viewer.selected_line, 29);
    assert!(
        viewer.scroll_offset > 0,
        "View window must scroll down with selection when show done is enabled, scroll_offset was {}",
        viewer.scroll_offset
    );

    // Arrow up back to the first item
    for _ in 0..29 {
        viewer.handle_key(KeyCode::Up);
        viewer.render(area, &styles, &mut buf);
    }
    assert_eq!(viewer.selected_line, 0);
    assert_eq!(
        viewer.scroll_offset, 0,
        "View window must scroll back up to 0 when navigating to the top"
    );

    // Test mouse clicking on footer
    let footer_start_y = 24 - 5;
    let click_footer = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 25,
        row: footer_start_y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    };
    viewer.handle_mouse(click_footer, area);

    // Clicking ESC exits
    let close_action = viewer.handle_key(KeyCode::Esc);
    assert_eq!(close_action, NoteViewerAction::Close);
}

#[test]
fn test_stream_output_modal_lifecycle_and_rendering() {
    use bashmenu_tui::{StreamOutputAction, StreamOutputModal};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let mut modal = StreamOutputModal::new(
        "Stream Output Test".to_string(),
        "echo 'Hello Streaming World'; echo 'Line Two'".to_string(),
        65,
        false,
    );

    assert_eq!(modal.window_percent, 65);
    assert!(!modal.is_running);

    modal.start();
    assert!(modal.is_running);

    // Poll until process completes or timeout
    let start = std::time::Instant::now();
    while modal.is_running && start.elapsed().as_secs() < 3 {
        modal.poll_output();
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    assert!(!modal.is_running);
    assert_eq!(modal.exit_code, Some(0));
    assert!(modal
        .lines
        .iter()
        .any(|l| l.contains("Hello Streaming World")));
    assert!(modal.lines.iter().any(|l| l.contains("Line Two")));

    // Rendering test
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let s = format!("{:?}", buf);
    assert!(s.contains("Stream Output Test"));
    assert!(s.contains("Hello Streaming World"));
    assert!(s.contains("Close"));

    // Enter closes when finished
    let act = modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(act, StreamOutputAction::Close);
}

#[test]
fn test_stream_output_modal_nerd_fonts_and_emoji() {
    use bashmenu_tui::{ResolvedThemeStyles, StreamOutputModal};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let mut modal = StreamOutputModal::new(
        "Glyphs Test".to_string(),
        "echo ' - [ea83] - (cod-folder)'; echo '📁 - [file folder]'".to_string(),
        75,
        false,
    );

    modal.start();
    let start = std::time::Instant::now();
    while modal.is_running && start.elapsed().as_secs() < 3 {
        modal.poll_output();
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    assert!(!modal.is_running);
    assert!(modal.lines.iter().any(|l| l.contains('')));
    assert!(modal.lines.iter().any(|l| l.contains('📁')));

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);

    let mut found_glyph = false;
    let mut found_emoji = false;
    for y in 0..area.height {
        let mut row_str = String::new();
        for x in 0..area.width {
            row_str.push_str(buf[(x, y)].symbol());
        }
        if row_str.contains('') {
            found_glyph = true;
        }
        if row_str.contains('📁') {
            found_emoji = true;
        }
    }
    assert!(found_glyph, "Nerd font glyph was not rendered into buffer");
    assert!(found_emoji, "Emoji glyph was not rendered into buffer");
}

#[test]
fn test_input_modal_selection_and_clipboard() {
    bashmenu_tui::clipboard::set_test_mode(true);
    use bashmenu_tui::InputModal;
    use crossterm::event::{KeyCode, KeyModifiers};

    let mut modal = InputModal::new("Test Input", "Enter value:", "hello world");

    // Initially cursor at end (11)
    assert_eq!(modal.cursor_pos, 11);
    assert_eq!(modal.selection_range(), None);

    // Shift+Left 5 times selects "world"
    for _ in 0..5 {
        modal.handle_key_with_modifiers(KeyCode::Left, KeyModifiers::SHIFT);
    }
    assert_eq!(modal.cursor_pos, 6);
    assert_eq!(modal.selection_range(), Some((6, 11)));

    // Ctrl+C copies "world"
    modal.handle_key_with_modifiers(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("world")
    );

    // Typing 'earth' overwrites selection
    for ch in "earth".chars() {
        modal.handle_key_with_modifiers(KeyCode::Char(ch), KeyModifiers::NONE);
    }
    assert_eq!(modal.value, "hello earth");
    assert_eq!(modal.selection_range(), None);

    // Ctrl+A selects all
    modal.handle_key_with_modifiers(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(modal.selection_range(), Some((0, 11)));

    // Ctrl+X cuts all
    modal.handle_key_with_modifiers(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert_eq!(modal.value, "");
    assert_eq!(modal.cursor_pos, 0);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("hello earth")
    );

    // Ctrl+V pastes "hello earth"
    modal.handle_key_with_modifiers(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert_eq!(modal.value, "hello earth");
    assert_eq!(modal.cursor_pos, 11);

    // Home clears selection and jumps to 0
    modal.handle_key_with_modifiers(KeyCode::Home, KeyModifiers::NONE);
    assert_eq!(modal.cursor_pos, 0);

    // Shift+End selects to end
    modal.handle_key_with_modifiers(KeyCode::End, KeyModifiers::SHIFT);
    assert_eq!(modal.selection_range(), Some((0, 11)));

    // Backspace removes selection
    modal.handle_key_with_modifiers(KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(modal.value, "");
    assert_eq!(modal.cursor_pos, 0);
}

#[test]
fn test_note_editor_selection_and_clipboard() {
    bashmenu_tui::clipboard::set_test_mode(true);
    use bashmenu_tui::NoteEditorModal;
    use crossterm::event::{KeyCode, KeyModifiers};

    let text = "Line 1: Alpha\nLine 2: Beta\nLine 3: Gamma";
    let mut editor = NoteEditorModal::new("Editor Test", "/tmp/test.md", text);

    // Move to 0,0
    editor.cursor_row = 0;
    editor.cursor_col = 0;

    // Shift+Down selects line 0 and first character of line 1
    editor.handle_key(KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(editor.cursor_row, 1);
    assert_eq!(editor.cursor_col, 0);
    assert_eq!(editor.selection_range(), Some(((0, 0), (1, 0))));

    // Ctrl+C copies selected text
    editor.handle_key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(
        bashmenu_tui::clipboard::get_clipboard_text().as_deref(),
        Some("Line 1: Alpha\n")
    );

    // Ctrl+A selects all
    editor.handle_key(KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(
        editor.selection_range(),
        Some(((0, 0), (2, "Line 3: Gamma".len())))
    );

    // Ctrl+X cuts all
    editor.handle_key(KeyCode::Char('x'), KeyModifiers::CONTROL);
    assert_eq!(editor.lines, vec![""]);
    assert_eq!(editor.cursor_row, 0);
    assert_eq!(editor.cursor_col, 0);

    // Paste back via Ctrl+V
    editor.handle_key(KeyCode::Char('v'), KeyModifiers::CONTROL);
    assert_eq!(
        editor.lines,
        vec!["Line 1: Alpha", "Line 2: Beta", "Line 3: Gamma"]
    );
}

#[test]
fn test_input_modal_masked_rendering() {
    use bashmenu_tui::InputModal;

    let modal = InputModal::new("Password Input", "Enter secret:", "secret123").with_masked(true);
    assert!(modal.masked);
    assert_eq!(modal.value, "secret123");

    let area = Rect::new(0, 0, 80, 24);
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);

    let mut rendered_text = String::new();
    for y in 0..area.height {
        for x in 0..area.width {
            rendered_text.push_str(buf[(x, y)].symbol());
        }
    }
    assert!(
        !rendered_text.contains("secret123"),
        "Plaintext value must not appear in rendered buffer when masked"
    );
    assert!(
        rendered_text.contains("*********"),
        "Asterisks matching input length must appear in rendered buffer when masked"
    );
}

#[test]
fn test_theme_picker_alphabetical_order() {
    use bashmenu_tui::ThemePickerModal;

    let unsorted = vec![
        "synthwave".to_string(),
        "Test".to_string(),
        "alaska-mountain".to_string(),
        "dracula".to_string(),
        "Cyberpunk".to_string(),
        "nord".to_string(),
        "tangyle".to_string(),
        "tokyo_night".to_string(),
    ];
    let picker = ThemePickerModal::new(unsorted, "dracula");
    assert_eq!(
        picker.themes,
        vec![
            "[ default ]",
            "alaska-mountain",
            "Cyberpunk",
            "dracula",
            "nord",
            "synthwave",
            "tangyle",
            "Test",
            "tokyo_night",
        ]
    );
    assert_eq!(picker.selected_idx, 3);
}

#[test]
fn test_color_picker_modal_truecolor_and_tabs() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::style::Color;

    // 1. Initializing with ANSI indexed color starts on Palette256 tab
    let mut modal256 = ColorPickerModal::new("Theme Color", Color::Indexed(145));
    assert_eq!(modal256.tab, ColorPickerTab::Palette256);
    assert_eq!(modal256.selected_256, 145);

    // Tab key cycles through Palette256 -> TrueColorHsv -> HexInput -> ThemePalette -> Palette256
    modal256.handle_key(KeyCode::Tab);
    assert_eq!(modal256.tab, ColorPickerTab::TrueColorHsv);
    modal256.handle_key(KeyCode::Tab);
    assert_eq!(modal256.tab, ColorPickerTab::HexInput);
    modal256.handle_key(KeyCode::Tab);
    assert_eq!(modal256.tab, ColorPickerTab::ThemePalette);
    modal256.handle_key(KeyCode::Tab);
    assert_eq!(modal256.tab, ColorPickerTab::Palette256);

    // 2. Initializing with TrueColor RGB starts on TrueColorHsv tab
    let dracula_pink = Color::Rgb(255, 121, 198);
    let mut modal_rgb = ColorPickerModal::new("Dracula Pink", dracula_pink);
    assert_eq!(modal_rgb.tab, ColorPickerTab::TrueColorHsv);
    assert_eq!(modal_rgb.current_color, dracula_pink);
    assert_eq!(modal_rgb.hex_input, "#ff79c6");

    // Pressing Enter confirms the TrueColor
    assert_eq!(
        modal_rgb.handle_key(KeyCode::Enter),
        Some(Some(dracula_pink))
    );

    // 3. TrueColor navigation adjustments
    modal_rgb.handle_key(KeyCode::Right);
    modal_rgb.handle_key(KeyCode::Up);
    modal_rgb.handle_key(KeyCode::Char(']'));
    assert!(matches!(modal_rgb.current_color, Color::Rgb(_, _, _)));

    // 4. Hex input tab interaction
    modal_rgb.tab = ColorPickerTab::HexInput;
    modal_rgb.hex_input = "#".to_string();
    for c in "00FFAA".chars() {
        modal_rgb.handle_key(KeyCode::Char(c));
    }
    assert_eq!(modal_rgb.hex_input, "#00FFAA");
    assert_eq!(modal_rgb.current_color, Color::Rgb(0, 255, 170));

    // 5. Mouse tab switching and close button [X]
    let area = Rect::new(0, 0, 80, 30);
    let inner_area = bashmenu_tui::compute_modal_inner(area, 72, 23);

    let mouse_down = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner_area.x + 25,
        row: inner_area.y,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    // Click on Tab 2 header switches tab
    modal_rgb.handle_mouse(mouse_down, area);
    assert_eq!(modal_rgb.tab, ColorPickerTab::TrueColorHsv);

    // Click on [X] close button returns Some(None) to dismiss/close
    let mouse_close = MouseEvent {
        column: inner_area.x + inner_area.width - 2,
        row: inner_area.y.saturating_sub(1),
        ..mouse_down
    };
    assert_eq!(modal_rgb.handle_mouse(mouse_close, area), Some(None));

    // 6. Buffer rendering without overflow and using configured help_text color
    let styles = ResolvedThemeStyles {
        help_text: ratatui::style::Style::default().fg(Color::Indexed(120)),
        gutter: ratatui::style::Style::default().fg(Color::Indexed(244)),
        ..Default::default()
    };
    let mut buf = Buffer::empty(area);

    let right_border_x = inner_area.x + inner_area.width;
    let badge_y = inner_area.y + inner_area.height.saturating_sub(1);

    for tab in [
        ColorPickerTab::Palette256,
        ColorPickerTab::TrueColorHsv,
        ColorPickerTab::HexInput,
    ] {
        buf.reset();
        modal_rgb.tab = tab;
        modal_rgb.render(area, &styles, &mut buf);

        for y in inner_area.y..(inner_area.y + inner_area.height) {
            assert_eq!(
                buf[(right_border_x, y)].symbol(),
                styles.borders.border_vertical_right,
                "Tab {:?} overflowed right border at row {}",
                tab,
                y
            );
        }

        let help_fg_found = (inner_area.x + 2..right_border_x).any(|x| {
            buf[(x, badge_y)].fg == Color::Indexed(120) && buf[(x, badge_y)].symbol() == "("
        });
        assert!(
            help_fg_found,
            "Tab {:?} bottom help hint must use styles.help_text color",
            tab
        );
    }

    // 7. Inherit / -1 selection via Delete key, Char('0'), and mouse click
    let mut modal_inherit = ColorPickerModal::new("Inherit Test", Color::Indexed(42));
    assert_eq!(
        modal_inherit.handle_key(KeyCode::Delete),
        Some(Some(Color::Reset))
    );
    assert_eq!(modal_inherit.current_color, Color::Reset);

    let mut modal_inherit2 = ColorPickerModal::new("Inherit Test 2", Color::Indexed(42));
    assert_eq!(
        modal_inherit2.handle_key(KeyCode::Char('0')),
        Some(Some(Color::Reset))
    );

    // Mouse click on [4: Theme] header tab (col: inner_area.x + 54, row: inner_area.y) switches to ThemePalette
    let mouse_theme_tab = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner_area.x + 54,
        row: inner_area.y,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    let mut modal_theme_tab = ColorPickerModal::new("Theme Tab Test", Color::Indexed(42))
        .with_theme_palette(vec![
            Color::Indexed(0),
            Color::Indexed(15),
            Color::Rgb(255, 85, 0),
        ]);
    assert_eq!(modal_theme_tab.handle_mouse(mouse_theme_tab, area), None);
    assert_eq!(modal_theme_tab.tab, ColorPickerTab::ThemePalette);

    // Tab header bar renders [4: Theme] and omits [Del: Inherit]
    let mut tbuf = Buffer::empty(area);
    let (tinner, _) = modal_theme_tab.render(area, &styles, &mut tbuf);
    let header_row: String = (tinner.x..tinner.x + tinner.width)
        .map(|x| tbuf[(x, tinner.y)].symbol())
        .collect();
    assert!(
        header_row.contains("[4: Theme]"),
        "Expected [4: Theme] in tab header: {header_row}"
    );
    assert!(
        !header_row.contains("Del: Inherit"),
        "Header bar must not contain [Del: Inherit]: {header_row}"
    );

    // Keyboard navigation and mouse click on 4: Theme swatches
    modal_theme_tab.handle_key(KeyCode::Home);
    assert_eq!(modal_theme_tab.current_color, Color::Indexed(0));
    modal_theme_tab.handle_key(KeyCode::Right);
    assert_eq!(modal_theme_tab.current_color, Color::Indexed(15));
    modal_theme_tab.handle_key(KeyCode::Right);
    assert_eq!(modal_theme_tab.current_color, Color::Rgb(255, 85, 0));

    // Click swatch index 1 (col = inner.x + 2 + 3, row = inner.y + 2) commits Color::Indexed(15)
    let click_swatch1 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: tinner.x + 5,
        row: tinner.y + 2,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert_eq!(
        modal_theme_tab.handle_mouse(click_swatch1, area),
        Some(Some(Color::Indexed(15)))
    );

    // Mouse click on [ Inherit (-1) ] palette button (col: inner_area.x + 54, row: inner_area.y + 12)
    let mouse_inherit_btn = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner_area.x + 54,
        row: inner_area.y + 12,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    let mut modal_inherit4 = ColorPickerModal::new("Inherit Test 4", Color::Indexed(42));
    assert_eq!(
        modal_inherit4.handle_mouse(mouse_inherit_btn, area),
        Some(Some(Color::Reset))
    );

    // 8. Hex tab interactive input, clear, paste, and select
    let mut modal_hex = ColorPickerModal::new("Hex Test", Color::Rgb(10, 20, 30));
    modal_hex.tab = ColorPickerTab::HexInput;
    modal_hex.hex_selected = true;

    // Typing a hex digit when selected starts fresh with that digit
    modal_hex.handle_key(KeyCode::Char('f'));
    assert_eq!(modal_hex.hex_input, "#F");
    for c in "F5500".chars() {
        modal_hex.handle_key(KeyCode::Char(c));
    }
    assert_eq!(modal_hex.hex_input, "#FF5500");
    assert_eq!(modal_hex.current_color, Color::Rgb(255, 85, 0));

    // Mouse click on the input box area (start_y + 2 = inner_area.y + 5, col = center_x + 3)
    let center_x = inner_area.x + (inner_area.width.saturating_sub(44)) / 2;
    let click_input_box = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: center_x + 3,
        row: inner_area.y + 5,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    modal_hex.handle_mouse(click_input_box, area);
    assert_eq!(modal_hex.hex_cursor, 1);
    assert!(!modal_hex.hex_selected);
    assert_eq!(modal_hex.hex_input, "#FF5500");

    // Replace character at cursor 1
    modal_hex.handle_key(KeyCode::Char('0'));
    assert_eq!(modal_hex.hex_input, "#0F5500");
    assert_eq!(modal_hex.hex_cursor, 2);

    // Left and Right cursor navigation
    modal_hex.handle_key(KeyCode::Left);
    assert_eq!(modal_hex.hex_cursor, 1);
    modal_hex.handle_key(KeyCode::Right);
    assert_eq!(modal_hex.hex_cursor, 2);
    modal_hex.handle_key(KeyCode::End);
    assert_eq!(modal_hex.hex_cursor, 7);
    modal_hex.handle_key(KeyCode::Home);
    assert_eq!(modal_hex.hex_cursor, 1);

    // Backspace & Delete behavior
    modal_hex.handle_key(KeyCode::Right); // cursor at 2
    modal_hex.handle_key(KeyCode::Backspace); // deletes char at 1 ('0')
    assert_eq!(modal_hex.hex_input, "#F5500");
    assert_eq!(modal_hex.hex_cursor, 1);
    modal_hex.handle_key(KeyCode::Delete); // deletes char at 1 ('F')
    assert_eq!(modal_hex.hex_input, "#5500");
    assert_eq!(modal_hex.hex_cursor, 1);

    // Click [ Clear ] button (col: center_x + 16, row: inner_area.y + 5)
    modal_hex.hex_input = "#AABBCC".to_string();
    modal_hex.hex_cursor = 7;
    let click_clear = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: center_x + 16,
        row: inner_area.y + 5,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    modal_hex.handle_mouse(click_clear, area);
    assert_eq!(modal_hex.hex_input, "#");
    assert_eq!(modal_hex.hex_cursor, 1);

    // When buffer is "#", pressing Delete inherits Color::Reset
    assert_eq!(
        modal_hex.handle_key(KeyCode::Delete),
        Some(Some(Color::Reset))
    );

    // Click [ Paste ] button (col: center_x + 28, row: inner_area.y + 5)
    bashmenu_tui::clipboard::set_clipboard_text("336699");
    let click_paste = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: center_x + 28,
        row: inner_area.y + 5,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    modal_hex.handle_mouse(click_paste, area);
    assert_eq!(modal_hex.hex_input, "#336699");
    assert_eq!(modal_hex.current_color, Color::Rgb(51, 102, 153));

    // Click [ Select ] button (col: center_x + 38, row: inner_area.y + 5) commits color
    let click_select = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: center_x + 38,
        row: inner_area.y + 5,
        modifiers: crossterm::event::KeyModifiers::empty(),
    };
    assert_eq!(
        modal_hex.handle_mouse(click_select, area),
        Some(Some(Color::Rgb(51, 102, 153)))
    );
}

#[test]
fn test_wrap_prompt_text_bounds_and_unicode() {
    use bashmenu_tui::wrap_prompt_text;

    // 0 max width returns empty
    assert!(wrap_prompt_text("Hello world", 0).is_empty());

    // Single long word chunked strictly <= max_w
    let long_word = "Supercalifragilisticexpialidocious";
    let wrapped = wrap_prompt_text(long_word, 8);
    for line in &wrapped {
        assert!(unicode_width::UnicodeWidthStr::width(line.as_str()) <= 8);
    }

    // Paragraph wrapping with preserved newlines
    let para = "First line here.\n\nSecond line with some words.";
    let wrapped_para = wrap_prompt_text(para, 12);
    for line in &wrapped_para {
        assert!(unicode_width::UnicodeWidthStr::width(line.as_str()) <= 12);
    }

    // Unicode multi-byte character width wrapping
    let cjk = "こんにちは世界皆様";
    let wrapped_cjk = wrap_prompt_text(cjk, 6);
    for line in &wrapped_cjk {
        assert!(unicode_width::UnicodeWidthStr::width(line.as_str()) <= 6);
    }
}

#[test]
fn test_all_modals_render_within_frame_bounds() {
    use bashmenu_tui::{HelpModal, NoteConflictModal, StreamOutputModal};

    let styles = ResolvedThemeStyles::default();
    let long_title = "A".repeat(120);
    let long_msg = "SuperLongWordWithoutSpaces".repeat(10);
    let viewports = [
        Rect::new(0, 0, 80, 24),
        Rect::new(0, 0, 50, 15),
        Rect::new(0, 0, 36, 12),
    ];

    for &area in &viewports {
        // 1. ConfirmModal
        let mut buf = Buffer::empty(area);
        let confirm = ConfirmModal::new(&long_title, &long_msg);
        let inner = confirm.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "ConfirmModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 2. InputModal
        let mut buf = Buffer::empty(area);
        let input = InputModal::new(&long_title, &long_msg, "InitialValue");
        let inner = input.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "InputModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 3. MessageModal
        let mut buf = Buffer::empty(area);
        let msg_modal = MessageModal::new(&long_title, &long_msg);
        let inner = msg_modal.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "MessageModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 4. RadioModal
        let mut buf = Buffer::empty(area);
        let opts = vec![
            (
                "opt1".to_string(),
                "A very long option label that exceeds window width".to_string(),
            ),
            ("opt2".to_string(), "Second option label".to_string()),
        ];
        let radio = RadioModal::new(&long_title, &long_msg, opts, "opt1");
        let inner = radio.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "RadioModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 5. ToggleModal
        let mut buf = Buffer::empty(area);
        let toggle = ToggleModal::new(&long_title, &long_msg);
        let inner = toggle.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "ToggleModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 6. NoteConflictModal
        let mut buf = Buffer::empty(area);
        let conflict = NoteConflictModal::new(
            "Task Note",
            "notes.yml",
            "local content",
            "disk content",
            "base content",
        );
        let inner = conflict.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert_eq!(
                ch, "│",
                "NoteConflictModal overwrote right border at ({}, {})",
                right_border_x, y
            );
        }

        // 7. HelpModal
        let mut buf = Buffer::empty(area);
        let help = HelpModal::new(
            &long_title,
            &format!("# Heading\n{}\n```\ncode\n```", long_msg),
        );
        let inner = help.render(area, &styles, &mut buf);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert!(
                matches!(ch, "│" | "┤"),
                "HelpModal overwrote right border at ({}, {}) with {:?}",
                right_border_x,
                y,
                ch
            );
        }

        // 8. StreamOutputModal
        let mut buf = Buffer::empty(area);
        let mut stream =
            StreamOutputModal::new(long_title.clone(), "echo hi".to_string(), 80, true);
        stream.lines.push(long_msg.clone());
        stream.render(area, &styles, &mut buf);
        let (w, h) = (
            (area.width * 80 / 100).clamp(30, area.width.saturating_sub(4)),
            (area.height * 80 / 100).clamp(10, area.height.saturating_sub(2)),
        );
        let inner = bashmenu_tui::compute_modal_inner(area, w, h);
        let right_border_x = inner.x + inner.width;
        for y in inner.y..inner.y + inner.height {
            let ch = buf[(right_border_x, y)].symbol();
            assert!(
                matches!(ch, "│" | "┤"),
                "StreamOutputModal overwrote right border at ({}, {}) with {:?}",
                right_border_x,
                y,
                ch
            );
        }
    }
}

#[test]
fn test_all_modals_close_button_and_footer_clickable() {
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    let click = |col: u16, row: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };

    // 1. ThemePickerModal
    {
        let mut modal = ThemePickerModal::new(
            vec!["default".to_string(), "monochrome".to_string()],
            "default",
        );
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None), "ThemePickerModal close [X] must cancel");

        // Click footer [Esc] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 3, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(
            res,
            Some(None),
            "ThemePickerModal footer Cancel must cancel"
        );

        // Click footer [Enter] Select
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 18, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(
            res,
            Some(Some("default".to_string())),
            "ThemePickerModal footer Select must select"
        );
    }

    // 2. HelpModal
    {
        let mut modal = HelpModal::new("Help Title", "Help content body text");
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert!(res, "HelpModal close [X] must dismiss");

        // Click footer help gutter
        let res = modal.handle_mouse(click(inner.x + 10, inner.y + inner.height - 1), area);
        assert!(res, "HelpModal footer click must dismiss");
    }

    // 3. StreamOutputModal
    {
        let mut modal = StreamOutputModal::new(
            "Process Stream".to_string(),
            "echo test".to_string(),
            80,
            false,
        );
        let mut buf = Buffer::empty(area);
        modal.render(area, &styles, &mut buf);
        let (w, h) = (
            (area.width * 80 / 100).max(30),
            (area.height * 80 / 100).max(10),
        );
        let inner = bashmenu_tui::compute_modal_inner(area, w, h);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, StreamOutputAction::Close);

        // Click status footer
        let res = modal.handle_mouse(click(inner.x + 5, inner.y + inner.height - 1), area);
        assert_eq!(res, StreamOutputAction::Close);
    }

    // 4. ConfirmModal
    {
        let mut modal = ConfirmModal::new("Confirm Dialog", "Do you wish to proceed?");
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(ConfirmChoice::Cancel));

        let start_x = inner.x + inner.width.saturating_sub(34) / 2;
        // Click [ Cancel ] button
        let res = modal.handle_mouse(click(start_x + 25, inner.y + inner.height - 2), area);
        assert_eq!(res, Some(ConfirmChoice::Cancel));

        // Click [ Yes ] button
        let res = modal.handle_mouse(click(start_x + 3, inner.y + inner.height - 2), area);
        assert_eq!(res, Some(ConfirmChoice::Yes));
    }

    // 5. ToggleModal
    {
        let mut modal = ToggleModal::new("Toggle Setting", "Enable feature?");
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(ToggleChoice::Cancel));

        // Click [ Cancel ] button
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 2),
            area,
        );
        assert_eq!(res, Some(ToggleChoice::Cancel));
    }

    // 6. RadioModal
    {
        let mut modal = RadioModal::new(
            "Options Selection",
            "Choose mode:",
            vec![("opt1".to_string(), "Option 1".to_string())],
            "opt1",
        );
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None));

        // Click Cancel button
        let res = modal.handle_mouse(
            click(inner.x + inner.width / 2 + 5, inner.y + inner.height - 2),
            area,
        );
        assert_eq!(res, Some(None));
    }

    // 7. FilePickerModal
    {
        let mut modal = FilePickerModal::new("Select File", Path::new("."), false);
        let mut buf = Buffer::empty(area);
        let inner = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None));

        // Click footer [Esc] Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 5, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, Some(None));
    }

    // 8. ColorPickerModal
    {
        let mut modal = ColorPickerModal::new("Color Selector", ratatui::style::Color::Cyan);
        let mut buf = Buffer::empty(area);
        let (inner, _) = modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area);
        assert_eq!(res, Some(None));

        // Click footer Esc: Cancel
        let res = modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 1),
            area,
        );
        assert_eq!(res, Some(None));
    }

    // 9. ColorGridModal & AsciiGridModal
    {
        let mut c_modal = ColorGridModal::new("Select 256 Color", 42);
        let mut buf = Buffer::empty(area);
        let (inner, grid_start) = c_modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = c_modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), grid_start);
        assert_eq!(res, Some(None));

        // Click footer Esc: Cancel
        let res = c_modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 1),
            grid_start,
        );
        assert_eq!(res, Some(None));

        let mut a_modal = AsciiGridModal::new("Select CP437 Glyph", 65);
        let mut buf = Buffer::empty(area);
        let (inner, grid_start) = a_modal.render(area, &styles, &mut buf);

        // Click top-right [X] close button
        let res = a_modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), grid_start);
        assert_eq!(res, Some(None));

        // Click footer Esc: Cancel
        let res = a_modal.handle_mouse(
            click(inner.x + inner.width - 4, inner.y + inner.height - 1),
            grid_start,
        );
        assert_eq!(res, Some(None));
    }
}

#[test]
fn test_message_modal_percentage_dimensions() {
    let area = Rect::new(0, 0, 100, 40);
    let modal = MessageModal::new("Custom Info", "Hello world").with_dimensions(Some(80), Some(60));
    let (w, h) = modal.dialog_dimensions(area);
    assert_eq!(w, 80);
    assert_eq!(h, 24);
}

#[test]
fn test_message_modal_scrollbar_and_keyboard_mouse_scrolling() {
    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // 1. Short MessageModal: fits inside window -> NO scrollbar
    let short_modal = MessageModal::new("Short Info", "Line 1\nLine 2");
    let mut buf_short = Buffer::empty(area);
    let inner_short = short_modal.render(area, &styles, &mut buf_short);
    let sb_x_short = inner_short.x + inner_short.width - 1;
    assert_eq!(buf_short[(sb_x_short + 1, inner_short.y + 1)].symbol(), "│");
    assert_ne!(
        buf_short[(sb_x_short, inner_short.y + 1)].symbol(),
        "▲",
        "Short MessageModal should not render scrollbar arrow"
    );

    // 2. Overflowing MessageModal: 30 lines in 50% height window -> renders scrollbar
    let long_body = (1..=30)
        .map(|i| format!("Info line {:02}", i))
        .collect::<Vec<_>>()
        .join("\n");
    let mut modal = MessageModal::new("Long Info", &long_body).with_dimensions(Some(60), Some(50));
    let mut buf = Buffer::empty(area);
    let inner = modal.render(area, &styles, &mut buf);

    let sb_x = inner.x + inner.width - 1;
    let content_start_y = inner.y + 1;
    let content_h = inner.height.saturating_sub(3);
    let down_arrow_y = content_start_y + content_h - 1;

    assert_eq!(
        buf[(sb_x + 1, content_start_y)].symbol(),
        "│",
        "Right border must remain intact next to scrollbar"
    );
    assert_eq!(buf[(sb_x, content_start_y)].symbol(), "▲");
    assert_eq!(buf[(sb_x, down_arrow_y)].symbol(), "▼");

    let mut found_thumb = false;
    let mut found_track = false;
    for y in (content_start_y + 1)..down_arrow_y {
        let sym = buf[(sb_x, y)].symbol();
        if sym == "█" {
            found_thumb = true;
        } else if sym == "░" {
            found_track = true;
        }
    }
    assert!(found_thumb, "Scrollbar thumb '█' must be rendered");
    assert!(found_track, "Scrollbar track '░' must be rendered");

    let initial_view = format!("{:?}", buf);
    assert!(initial_view.contains("Info line 01"));
    assert!(!initial_view.contains("Info line 10"));

    // 3. Keyboard scrolling updates scroll_offset without dismissing
    assert!(!modal.handle_key(KeyCode::Down));
    assert_eq!(modal.scroll_offset, 1);

    let mut buf_down = Buffer::empty(area);
    modal.render(area, &styles, &mut buf_down);
    let down_view = format!("{:?}", buf_down);
    assert!(!down_view.contains("Info line 01"));
    assert!(down_view.contains("Info line 02"));

    assert!(!modal.handle_key(KeyCode::Up));
    assert_eq!(modal.scroll_offset, 0);

    assert!(!modal.handle_key(KeyCode::PageDown));
    assert_eq!(modal.scroll_offset, content_h as usize);

    assert!(!modal.handle_key(KeyCode::PageUp));
    assert_eq!(modal.scroll_offset, 0);

    assert!(!modal.handle_key(KeyCode::End));
    let expected_max_scroll = 30 - content_h as usize;
    assert_eq!(modal.scroll_offset, expected_max_scroll);

    let mut buf_end = Buffer::empty(area);
    modal.render(area, &styles, &mut buf_end);
    let end_view = format!("{:?}", buf_end);
    assert!(end_view.contains("Info line 30"));

    assert!(!modal.handle_key(KeyCode::Home));
    assert_eq!(modal.scroll_offset, 0);

    // 4. Mouse wheel and scrollbar clicks update scroll_offset without dismissing
    let wheel_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: inner.x + 2,
        row: content_start_y,
        modifiers: KeyModifiers::NONE,
    };
    assert!(!modal.handle_mouse(wheel_down, area));
    assert_eq!(modal.scroll_offset, 2);

    let wheel_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: inner.x + 2,
        row: content_start_y,
        modifiers: KeyModifiers::NONE,
    };
    assert!(!modal.handle_mouse(wheel_up, area));
    assert_eq!(modal.scroll_offset, 0);

    let click = |col: u16, row: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };

    assert!(!modal.handle_mouse(click(sb_x, down_arrow_y), area));
    assert_eq!(modal.scroll_offset, 1);

    assert!(!modal.handle_mouse(click(sb_x, content_start_y), area));
    assert_eq!(modal.scroll_offset, 0);

    // Click bottom of scrollbar track jumps to max scroll
    assert!(!modal.handle_mouse(click(sb_x, down_arrow_y - 1), area));
    assert_eq!(modal.scroll_offset, expected_max_scroll);

    // 5. Clicking [ OK ] or [X] still dismisses the modal
    assert!(modal.handle_mouse(
        click(inner.x + inner.width / 2, inner.y + inner.height - 2),
        area
    ));
    assert!(modal.handle_mouse(click(inner.x + inner.width - 2, inner.y - 1), area));
}

#[test]
fn test_text_input_horizontal_scrolling_does_not_marquee() {
    use bashmenu_tui::TextInput;

    let mut input = TextInput::new("A very long input string that exceeds width");
    let inner_w = 10;

    // Moving cursor to start gives scroll offset 0
    input.cursor = 0;
    let scroll_0 = input.scroll_for_width(inner_w);
    assert_eq!(scroll_0, 0);

    // Navigating right advances scroll_for_width based strictly on cursor position, never marqueeing
    input.cursor = 15;
    let scroll_15 = input.scroll_for_width(inner_w);
    assert!(scroll_15 > 0);
    assert!(input.cursor >= scroll_15);
    assert!(input.cursor < scroll_15 + inner_w);
}

#[test]
fn test_confirm_modal_with_default_cancel() {
    let mut modal = ConfirmModal::new(
        "Unsaved Changes",
        "You have unsaved changes. Save before exiting?",
    )
    .with_default_cancel();

    assert_eq!(modal.selected_index, 2);
    assert!(!modal.selected_yes);
    assert_eq!(
        modal.handle_key(KeyCode::Enter),
        Some(ConfirmChoice::Cancel)
    );

    // Navigating left from Cancel selects No, then Yes
    let mut modal2 = ConfirmModal::new(
        "Unsaved Changes",
        "You have unsaved changes. Save before exiting?",
    )
    .with_default_cancel();
    assert_eq!(modal2.handle_key(KeyCode::Left), None);
    assert_eq!(modal2.selected_index, 1);
    assert_eq!(modal2.handle_key(KeyCode::Enter), Some(ConfirmChoice::No));
}

#[test]
fn test_notebook_viewer_and_editor_ui_bugfixes() {
    use crossterm::event::KeyModifiers;
    use ratatui::style::{Color, Modifier};

    let styles = ResolvedThemeStyles::default();
    let area = Rect::new(0, 0, 80, 24);

    // 1. Viewer: ## heading uses Cyan Bold, code block has closed right borders (┐/│/┘),
    //    and help gutter sits at bottom with horizontal divider + T-connectors above it
    let md = "# Top Heading\n## Sub Heading\n```rust\nlet x = 42;\n```\n";
    let mut viewer = NoteViewerModal::new("Notes", "notes.yml", md);
    // Move selection away from line 1 so REVERSED doesn't mask color
    viewer.handle_key(KeyCode::Down);
    viewer.handle_key(KeyCode::Down);
    let mut vbuf = Buffer::empty(area);
    let vinner = viewer.render(area, &styles, &mut vbuf);

    // Row 1 (## Sub Heading) at vinner.y + 2 must be Cyan + BOLD
    assert_eq!(vbuf[(vinner.x + 2, vinner.y + 2)].fg, Color::Cyan);
    assert!(vbuf[(vinner.x + 2, vinner.y + 2)]
        .modifier
        .contains(Modifier::BOLD));

    // Code block top/mid/bottom right borders must be ┐, │, ┘ within avail_w
    let avail_w = vinner.width.saturating_sub(4);
    let right_col = vinner.x + 2 + avail_w - 1;
    assert_eq!(vbuf[(right_col, vinner.y + 3)].symbol(), "┐");
    assert_eq!(vbuf[(right_col, vinner.y + 4)].symbol(), "│");
    assert_eq!(vbuf[(right_col, vinner.y + 5)].symbol(), "┘");

    // Divider with T-connectors directly above footer in viewer
    let v_footer_y = vinner.y + vinner.height - 2; // 2-line wrapped footer or 1-line; check row above footer
    let v_has_tees = (vinner.y + 1..vinner.y + vinner.height).any(|y| {
        vbuf[(vinner.x - 1, y)].symbol() == styles.borders.left_tee
            && vbuf[(vinner.x + vinner.width, y)].symbol() == styles.borders.right_tee
    });
    assert!(v_has_tees, "NoteViewerModal must render T-connector divider above help gutter (footer near y={v_footer_y})");

    // 2. Editor: trailing cursor remains visible at end of a full-width line,
    //    and T-connector divider appears above help gutter
    let mut editor = NoteEditorModal::new("Edit Test", "notes.yml", "");
    let mut ebuf = Buffer::empty(area);
    let einner = editor.render(area, &styles, &mut ebuf);
    let wrap_w = (einner.width.saturating_sub(4).max(2) as usize)
        .saturating_sub(1)
        .max(1);
    let full_line = "a".repeat(wrap_w);
    let mut editor2 = NoteEditorModal::new("Edit Test", "notes.yml", &full_line);
    // Place cursor at very end of full-width line
    editor2.handle_key(KeyCode::End, KeyModifiers::NONE);
    let mut ebuf2 = Buffer::empty(area);
    let einner2 = editor2.render(area, &styles, &mut ebuf2);
    // Trailing cursor cell at (einner2.x + 2 + wrap_w, einner2.y + 1) must have cursor bg (non-Reset/non-background)
    let cursor_cell = &ebuf2[(einner2.x + 2 + wrap_w as u16, einner2.y + 1)];
    assert!(
        cursor_cell
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
            || cursor_cell.bg == styles.text.fg.unwrap_or(Color::White),
        "Cursor at end of full-width line must remain visible (cell={:?})",
        cursor_cell
    );

    let e_has_tees = (einner2.y + 1..einner2.y + einner2.height).any(|y| {
        ebuf2[(einner2.x - 1, y)].symbol() == styles.borders.left_tee
            && ebuf2[(einner2.x + einner2.width, y)].symbol() == styles.borders.right_tee
    });
    assert!(
        e_has_tees,
        "NoteEditorModal must render T-connector divider above help gutter"
    );

    // 3. Scrollbar visible -> right margin increased by 1 (code block right corner shifts left by 1)
    let long_md = format!(
        "```rust\nlet y = 1;\n```\n{}",
        (0..40).map(|i| format!("- Line {i}\n")).collect::<String>()
    );
    let mut long_viewer = NoteViewerModal::new("Long Note", "notes.yml", &long_md);
    let mut lbuf = Buffer::empty(area);
    let linner = long_viewer.render(area, &styles, &mut lbuf);
    let sb_avail_w = linner.width.saturating_sub(5);
    let sb_right_col = linner.x + 2 + sb_avail_w - 1;
    assert_eq!(lbuf[(sb_right_col, linner.y + 1)].symbol(), "┐");
    assert_eq!(
        lbuf[(linner.x + linner.width - 1, linner.y + 1)].symbol(),
        "▲"
    );
}

#[test]
fn test_notes_modals_footer_uses_theme_help_text_and_f8_markdown_ref() {
    use bashmenu_tui::{HelpModal, NoteEditorAction, NoteEditorModal, NoteViewerModal};
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};

    let mut styles = ResolvedThemeStyles::default();
    let custom_help_fg = Color::Indexed(214);
    styles.help_text = Style::default().fg(custom_help_fg);
    let area = Rect::new(0, 0, 100, 30);

    // 1. NoteViewerModal footer uses styles.help_text
    let mut viewer = NoteViewerModal::new("Note", "notes.yml", "Hello world");
    let mut vbuf = Buffer::empty(area);
    let vinner = viewer.render(area, &styles, &mut vbuf);
    let v_footer_y = vinner.y + vinner.height - 1;
    let v_has_themed_footer = (vinner.x..vinner.x + vinner.width).any(|x| {
        vbuf[(x, v_footer_y)].symbol() == "[" && vbuf[(x, v_footer_y)].fg == custom_help_fg
    });
    assert!(
        v_has_themed_footer,
        "NoteViewerModal help gutter must use styles.help_text foreground color"
    );

    // 2. NoteEditorModal footer uses styles.help_text & exposes [F8] MD Ref
    let mut editor = NoteEditorModal::new("Note", "notes.yml", "Hello world");
    let mut ebuf = Buffer::empty(area);
    let einner = editor.render(area, &styles, &mut ebuf);
    let e_footer_y = einner.y + einner.height - 1;
    let footer_row: String = (einner.x..einner.x + einner.width)
        .map(|x| ebuf[(x, e_footer_y)].symbol())
        .collect();
    let md_pos = footer_row
        .find("[F8] MD Ref")
        .expect("NoteEditorModal footer must include '[F8] MD Ref'");
    assert_eq!(
        ebuf[(einner.x + md_pos as u16, e_footer_y)].fg,
        custom_help_fg,
        "NoteEditorModal help gutter must use styles.help_text foreground color"
    );

    // F8 keyboard shortcut triggers MarkdownReference
    assert_eq!(
        editor.handle_key(KeyCode::F(8), KeyModifiers::NONE),
        NoteEditorAction::MarkdownReference
    );

    // Clicking [F8] MD Ref in the footer triggers MarkdownReference
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: einner.x + md_pos as u16 + 2,
        row: e_footer_y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        editor.handle_mouse(click, area),
        NoteEditorAction::MarkdownReference
    );

    // 3. HelpModal footer also uses styles.help_text
    let help = HelpModal::new("Markdown Reference", "# Heading");
    let mut hbuf = Buffer::empty(area);
    let hinner = help.render(area, &styles, &mut hbuf);
    let h_footer_y = hinner.y + hinner.height - 2;
    let h_has_themed_footer = (hinner.x..hinner.x + hinner.width).any(|x| {
        hbuf[(x, h_footer_y)].symbol() == "[" && hbuf[(x, h_footer_y)].fg == custom_help_fg
    });
    assert!(
        h_has_themed_footer,
        "HelpModal help gutter must use styles.help_text foreground color"
    );
}

#[cfg(unix)]
#[test]
fn test_stream_output_modal_interactive_allocates_pty_and_handles_tty() {
    use bashmenu_tui::StreamOutputModal;
    use std::time::{Duration, Instant};

    // Interactive mode allocates a real PTY so `[ -t 1 ]` evaluates to true
    let mut interactive = StreamOutputModal::new(
        "PTY Check".to_string(),
        "if [ -t 1 ]; then echo IS_A_TTY; else echo NOT_A_TTY; fi".to_string(),
        65,
        true,
    );
    interactive.set_pty_size(80, 24);
    interactive.start();

    let deadline = Instant::now() + Duration::from_secs(5);
    while interactive.is_running && Instant::now() < deadline {
        interactive.poll_output();
        std::thread::sleep(Duration::from_millis(20));
    }
    interactive.poll_output();

    assert!(!interactive.is_running, "PTY command must finish cleanly");
    assert_eq!(interactive.exit_code, Some(0));
    assert!(
        interactive.lines.iter().any(|l| l.contains("IS_A_TTY")),
        "Interactive StreamOutputModal must allocate a PTY (got: {:?})",
        interactive.lines
    );

    // Non-interactive stream mode continues using pipes (`[ -t 1 ]` is false)
    let mut non_interactive = StreamOutputModal::new(
        "Pipe Check".to_string(),
        "if [ -t 1 ]; then echo IS_A_TTY; else echo NOT_A_TTY; fi".to_string(),
        65,
        false,
    );
    non_interactive.start();

    let deadline2 = Instant::now() + Duration::from_secs(5);
    while non_interactive.is_running && Instant::now() < deadline2 {
        non_interactive.poll_output();
        std::thread::sleep(Duration::from_millis(20));
    }
    non_interactive.poll_output();

    assert!(!non_interactive.is_running);
    assert_eq!(non_interactive.exit_code, Some(0));
    assert!(
        non_interactive
            .lines
            .iter()
            .any(|l| l.contains("NOT_A_TTY")),
        "Non-interactive StreamOutputModal must remain piped (got: {:?})",
        non_interactive.lines
    );
}

#[cfg(unix)]
#[test]
fn test_stream_output_modal_vt100_interactive_input_and_cursor() {
    use bashmenu_tui::StreamOutputModal;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Modifier;
    use std::time::{Duration, Instant};

    let mut modal = StreamOutputModal::new(
        "Interactive Prompt".to_string(),
        "printf 'Name: '; read -r name; echo \"HELLO_${name}\"".to_string(),
        65,
        true,
    );
    let area = Rect::new(0, 0, 100, 30);
    modal.resize_for_area(area);
    modal.start();

    // Wait for prompt "Name: " to appear on the VT100 screen
    let prompt_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < prompt_deadline {
        modal.poll_output();
        if modal.lines.iter().any(|l| l.contains("Name:")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        modal.lines.iter().any(|l| l.contains("Name:")),
        "Prompt must appear before user hits Enter (got: {:?})",
        modal.lines
    );

    // Render while running and verify a visible REVERSED cursor cell is drawn
    let styles = ResolvedThemeStyles::default();
    let mut buf = Buffer::empty(area);
    modal.render(area, &styles, &mut buf);
    let (dw, dh) = modal.calculate_dialog_dimensions(area);
    let inner = bashmenu_tui::compute_modal_inner(area, dw, dh);
    let has_cursor = (inner.x + 1..inner.x + inner.width - 2)
        .any(|x| buf[(x, inner.y)].modifier.contains(Modifier::REVERSED));
    assert!(
        has_cursor,
        "Interactive VT100 modal must render a visible block cursor at the prompt"
    );

    // Type "jack" (including 'j' and 'k' to verify they aren't hijacked by scroll!) + Enter
    for ch in ['j', 'a', 'c', 'k'] {
        modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    let finish_deadline = Instant::now() + Duration::from_secs(5);
    while modal.is_running && Instant::now() < finish_deadline {
        modal.poll_output();
        std::thread::sleep(Duration::from_millis(20));
    }
    modal.poll_output();

    assert!(
        !modal.is_running,
        "Interactive command must exit after Enter"
    );
    assert_eq!(modal.exit_code, Some(0));
    assert!(
        modal.lines.iter().any(|l| l.contains("HELLO_jack")),
        "Typed interactive input must reach PTY child and echo result (got: {:?})",
        modal.lines
    );
}

#[cfg(unix)]
#[test]
fn test_stream_output_modal_answers_dsr_and_osc_queries() {
    use bashmenu_tui::StreamOutputModal;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Modifier;
    use std::time::{Duration, Instant};

    // Simulate `gh issue create` / Go `survey` + `termenv` startup handshake:
    // 1. Query OSC 11 background color, wait for ST reply
    // 2. Hide cursor, save cursor, move to bottom-right (999;999), query DSR 6n
    // 3. Restore cursor, show cursor, print prompt, and read interactive input
    let script = concat!(
        "stty -echo -icanon; ",
        "printf '\\033]11;?\\033\\\\'; ",
        "IFS= read -r -d '\\\\' osc_reply; ",
        "printf 'Prompt: \\033[?25l\\0337\\033[999;999f\\033[6n'; ",
        "IFS= read -r -d 'R' cpr_reply; ",
        "printf '\\0338\\033[?25h'; ",
        "stty echo icanon; ",
        "read -r title; ",
        "echo \"SIZE=${cpr_reply#*[} TITLE=${title}\""
    );

    let mut modal =
        StreamOutputModal::new("Survey Handshake".to_string(), script.to_string(), 65, true);
    let area = Rect::new(0, 0, 100, 30);
    modal.resize_for_area(area);
    modal.start();

    // Wait for the prompt to appear AND cursor to be restored/visible after DSR reply
    let prompt_deadline = Instant::now() + Duration::from_secs(5);
    let styles = ResolvedThemeStyles::default();
    let (dw, dh) = modal.calculate_dialog_dimensions(area);
    let inner = bashmenu_tui::compute_modal_inner(area, dw, dh);
    let mut cursor_visible = false;
    while Instant::now() < prompt_deadline {
        modal.poll_output();
        if modal.lines.iter().any(|l| l.contains("Prompt:")) {
            let mut buf = Buffer::empty(area);
            modal.render(area, &styles, &mut buf);
            cursor_visible = (inner.x + 1..inner.x + inner.width - 2)
                .any(|x| buf[(x, inner.y)].modifier.contains(Modifier::REVERSED));
            if cursor_visible {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        cursor_visible,
        "After answering OSC 11 and DSR 6n queries, cursor must be visible at prompt (lines: {:?})",
        modal.lines
    );

    // Send title input and Enter
    for ch in "bugfix".chars() {
        modal.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    modal.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    let finish_deadline = Instant::now() + Duration::from_secs(5);
    while modal.is_running && Instant::now() < finish_deadline {
        modal.poll_output();
        std::thread::sleep(Duration::from_millis(20));
    }
    modal.poll_output();

    assert!(!modal.is_running, "Script must finish after input");
    assert_eq!(modal.exit_code, Some(0));
    let joined = modal.lines.join("\n");
    assert!(
        joined.contains("TITLE=bugfix"),
        "Interactive input after DSR handshake must be received (got: {:?})",
        modal.lines
    );
    assert!(
        joined.contains("SIZE=16;60"),
        "DSR 6n cursor position reply must report exact VT100 dimensions 16;60 (got: {:?})",
        modal.lines
    );
}

#[test]
fn test_stream_output_modal_show_command_header() {
    use bashmenu_tui::StreamOutputModal;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;

    let area = Rect::new(0, 0, 100, 30);
    let styles = ResolvedThemeStyles::default();

    // 1. Default (show_command = false): first row inside modal shows output directly
    let mut hidden = StreamOutputModal::new(
        "GitHub Issues".to_string(),
        "gh issue list".to_string(),
        65,
        false,
    );
    hidden.lines.push("no open issues".to_string());
    let mut buf_hidden = Buffer::empty(area);
    hidden.render(area, &styles, &mut buf_hidden);
    let (dw, dh) = hidden.calculate_dialog_dimensions(area);
    let inner = bashmenu_tui::compute_modal_inner(area, dw, dh);
    let row0_hidden: String = (inner.x..inner.x + inner.width)
        .map(|x| buf_hidden[(x, inner.y)].symbol())
        .collect();
    assert!(
        row0_hidden.contains("no open issues") && !row0_hidden.contains("$ gh issue list"),
        "When show_command is false, command header must not render (row0: {:?})",
        row0_hidden
    );

    // 2. Enabled (show_command = true): top row shows `$ gh issue list`, output moves to row 1
    let mut shown = StreamOutputModal::new(
        "GitHub Issues".to_string(),
        "gh issue list".to_string(),
        65,
        true,
    );
    shown.set_show_command(true);
    shown.lines.push("no open issues".to_string());
    let mut buf_shown = Buffer::empty(area);
    shown.render(area, &styles, &mut buf_shown);
    let row0_shown: String = (inner.x..inner.x + inner.width)
        .map(|x| buf_shown[(x, inner.y)].symbol())
        .collect();
    let row1_shown: String = (inner.x..inner.x + inner.width)
        .map(|x| buf_shown[(x, inner.y + 1)].symbol())
        .collect();
    assert!(
        row0_shown.contains("$ gh issue list"),
        "When show_command is true, top row must display `$ <command>` (row0: {:?})",
        row0_shown
    );
    assert!(
        row1_shown.contains("no open issues"),
        "Output must render immediately below the command header (row1: {:?})",
        row1_shown
    );
}

#[test]
fn test_color_picker_derive_from_background_image_swatches() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color;

    let area = Rect::new(0, 0, 100, 30);
    let styles = ResolvedThemeStyles::default();

    // 1. Without a background palette, the Derive checkbox is hidden and F3 is a no-op
    let mut no_bg = ColorPickerModal::new("Pick Color", Color::Indexed(42));
    let mut buf0 = Buffer::empty(area);
    let (inner0, _) = no_bg.render(area, &styles, &mut buf0);
    let cb_y = inner0.y + inner0.height - 2;
    let cb_row0: String = (inner0.x..inner0.x + inner0.width)
        .map(|x| buf0[(x, cb_y)].symbol())
        .collect();
    assert!(!cb_row0.contains("Derive From Background"));
    assert_eq!(no_bg.handle_key(KeyCode::F(3)), None);
    assert!(!no_bg.derive_from_bg);

    // 2. With a background palette attached, checkbox appears on 256 and TrueColor tabs, hidden on Hex
    let bg_256 = vec![24u8, 196, 46];
    let bg_rgb = vec![(10u8, 20, 30), (220, 40, 50), (30, 190, 90)];
    let mut picker = ColorPickerModal::new("Pick Color", Color::Indexed(42))
        .with_apply_to_base_option(true)
        .with_background_palette(bg_256.clone(), bg_rgb.clone());

    let mut buf1 = Buffer::empty(area);
    let (inner1, _) = picker.render(area, &styles, &mut buf1);
    let cb_row1: String = (inner1.x..inner1.x + inner1.width)
        .map(|x| buf1[(x, cb_y)].symbol())
        .collect();
    assert!(
        cb_row1.contains("[ ] Apply to Base (1:Menu) [F2]")
            && cb_row1.contains("[ ] Derive From Background [F3]"),
        "Both checkboxes must fit cleanly without clipping on the checkbox row (got: {:?})",
        cb_row1
    );

    // Toggle Derive ON via F3 -> Palette256 now navigates derived 256 swatches
    assert_eq!(picker.handle_key(KeyCode::F(3)), None);
    assert!(picker.derive_from_bg);
    picker.handle_key(KeyCode::Home);
    assert_eq!(picker.current_color, Color::Indexed(24));
    picker.handle_key(KeyCode::Right);
    assert_eq!(picker.current_color, Color::Indexed(196));

    // Switch to TrueColor tab -> navigates derived TrueColor RGB swatches
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.tab, ColorPickerTab::TrueColorHsv);
    picker.handle_key(KeyCode::Home);
    assert_eq!(picker.current_color, Color::Rgb(10, 20, 30));
    picker.handle_key(KeyCode::Right);
    assert_eq!(picker.current_color, Color::Rgb(220, 40, 50));

    // Clicking swatch #2 (col 2, row 0) in TrueColor derived grid picks (30, 190, 90)
    let click_swatch = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner1.x + 2 + (2 * 3),
        row: inner1.y + 2,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(
        picker.handle_mouse(click_swatch, area),
        Some(Some(Color::Rgb(30, 190, 90)))
    );

    // Switch to Hex tab -> Derive checkbox must be hidden
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.tab, ColorPickerTab::HexInput);
    let mut buf_hex = Buffer::empty(area);
    picker.render(area, &styles, &mut buf_hex);
    let cb_row_hex: String = (inner1.x..inner1.x + inner1.width)
        .map(|x| buf_hex[(x, cb_y)].symbol())
        .collect();
    assert!(
        !cb_row_hex.contains("Derive From Background"),
        "Derive checkbox must be hidden on Hex tab (got: {:?})",
        cb_row_hex
    );

    // Switch to 4: Theme tab -> Derive checkbox must also be hidden
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.tab, ColorPickerTab::ThemePalette);
    let mut buf_theme = Buffer::empty(area);
    picker.render(area, &styles, &mut buf_theme);
    let cb_row_theme: String = (inner1.x..inner1.x + inner1.width)
        .map(|x| buf_theme[(x, cb_y)].symbol())
        .collect();
    assert!(
        !cb_row_theme.contains("Derive From Background"),
        "Derive checkbox must be hidden on Theme tab (got: {:?})",
        cb_row_theme
    );

    // Switch back to 256 tab and toggle Derive OFF via mouse click on checkbox
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.tab, ColorPickerTab::Palette256);
    let click_derive_cb = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: inner1.x + 36,
        row: cb_y,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(picker.handle_mouse(click_derive_cb, area), None);
    assert!(!picker.derive_from_bg);

    // 3. RGB-only background palette still exposes the checkbox row on Palette256/TrueColorHsv
    let rgb_only = ColorPickerModal::new("Pick RGB", Color::Rgb(10, 20, 30))
        .with_background_palette(vec![], vec![(10, 20, 30), (200, 100, 50)]);
    let mut buf_rgb = Buffer::empty(area);
    let (inner_rgb, _) = rgb_only.render(area, &styles, &mut buf_rgb);
    let cb_y_rgb = inner_rgb.y + inner_rgb.height - 2;
    let cb_row_rgb: String = (inner_rgb.x..inner_rgb.x + inner_rgb.width)
        .map(|x| buf_rgb[(x, cb_y_rgb)].symbol())
        .collect();
    assert!(
        cb_row_rgb.contains("[ ] Derive From Background  [F3]"),
        "RGB-only background palette must show Derive checkbox (got: {:?})",
        cb_row_rgb
    );
}

#[test]
fn test_issue_88_theme_picker_footer_uses_help_text_color() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Style};

    let area = Rect::new(0, 0, 80, 24);
    let custom_help_fg = Color::Indexed(214);
    let styles = ResolvedThemeStyles {
        help_text: Style::default().fg(custom_help_fg),
        gutter: Style::default().fg(Color::Indexed(240)),
        background: Color::Indexed(235),
        ..Default::default()
    };

    let mut picker =
        ThemePickerModal::new(vec!["dracula".to_string(), "nord".to_string()], "dracula");
    let mut buf = Buffer::empty(area);
    let inner = picker.render(area, &styles, &mut buf);
    let footer_y = inner.y + inner.height.saturating_sub(1);

    let has_help_color = (inner.x..inner.x + inner.width).any(|x| {
        let cell = &buf[(x, footer_y)];
        cell.symbol() == "[" && cell.fg == custom_help_fg && cell.bg == Color::Indexed(235)
    });
    assert!(
        has_help_color,
        "ThemePickerModal help footer must use styles.help_text foreground and styles.background"
    );
}

#[test]
fn test_note_viewer_and_editor_use_theme_syntax_palette() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Modifier, Style};

    let custom_heading = Color::Indexed(199);
    let custom_attr = Color::Indexed(208);
    let custom_code = Color::Indexed(118);
    let custom_emph = Color::Indexed(220);
    let custom_link = Color::Indexed(81);
    let custom_quote = Color::Indexed(147);
    let custom_punct = Color::Indexed(244);

    let mut styles = ResolvedThemeStyles::default();
    styles.syntax.heading = Style::default().fg(custom_heading);
    styles.syntax.heading_2 = Style::default().fg(custom_heading);
    styles.syntax.heading_3 = Style::default().fg(custom_attr);
    styles.syntax.attribute = Style::default().fg(custom_attr);
    styles.syntax.code = Style::default().fg(custom_code);
    styles.syntax.emphasis = Style::default().fg(custom_emph);
    styles.syntax.link = Style::default().fg(custom_link);
    styles.syntax.quote = Style::default().fg(custom_quote);
    styles.syntax.punctuation = Style::default().fg(custom_punct);

    let md = "\
# Main Title
### Sub Title
**Bold** *Italic* ~~Old~~ `inline()` [Docs](https://example.com)
> Quoted note
1. Ordered item

| Col A | Col B |
| --- | --- |
| val1 | val2 |
";

    let mut viewer = NoteViewerModal::new("Theme Test", "notes.yml", md);
    // Select last line so heading/inline lines are rendered without REVERSED
    viewer.selected_line = 8;
    viewer.follow_selection = false;
    let area = Rect::new(0, 0, 78, 24);
    let mut buf = Buffer::empty(area);
    let inner = viewer.render(area, &styles, &mut buf);

    let find_cell_fg = |row_offset: u16, ch: &str| -> Option<(Color, Modifier)> {
        let y = inner.y + 1 + row_offset;
        (inner.x..inner.x + inner.width).find_map(|x| {
            let cell = &buf[(x, y)];
            if cell.symbol() == ch {
                Some((cell.fg, cell.modifier))
            } else {
                None
            }
        })
    };

    // Row 0: `# Main Title` uses syntax.heading + BOLD
    let (h1_fg, h1_mod) = find_cell_fg(0, "#").expect("H1 '#' rendered");
    assert_eq!(h1_fg, custom_heading);
    assert!(h1_mod.contains(Modifier::BOLD));

    // Row 1: `### Sub Title` uses syntax.attribute + BOLD (same as bmpager)
    let (h3_fg, h3_mod) = find_cell_fg(1, "#").expect("H3 '#' rendered");
    assert_eq!(h3_fg, custom_attr);
    assert!(h3_mod.contains(Modifier::BOLD));

    // Row 2: bold, italic, strikethrough, inline code, link
    let (b_fg, b_mod) = find_cell_fg(2, "B").expect("Bold 'B' rendered");
    assert_eq!(b_fg, custom_emph);
    assert!(b_mod.contains(Modifier::BOLD));
    let (i_fg, i_mod) = find_cell_fg(2, "I").expect("Italic 'I' rendered");
    assert_eq!(i_fg, custom_emph);
    assert!(i_mod.contains(Modifier::ITALIC));
    let (c_fg, _) = find_cell_fg(2, "(").expect("Inline code '(' rendered");
    assert_eq!(c_fg, custom_code);
    let (l_fg, l_mod) = find_cell_fg(2, "D").expect("Link 'D' rendered");
    assert_eq!(l_fg, custom_link);
    assert!(l_mod.contains(Modifier::UNDERLINED));

    // Row 3: blockquote bar uses syntax.quote
    let (q_fg, _) = find_cell_fg(3, "│").expect("Blockquote bar rendered");
    assert_eq!(q_fg, custom_quote);

    // Row 6..10: GFM table renders with box borders (syntax.punctuation) and header (syntax.heading)
    let (top_fg, _) = find_cell_fg(6, "┌").expect("Table top-left box border rendered");
    assert_eq!(top_fg, custom_punct);
    let (p_fg, _) = find_cell_fg(7, "│").expect("Table header vertical border rendered");
    assert_eq!(p_fg, custom_punct);
    let (th_fg, _) = find_cell_fg(7, "C").expect("Table header 'C' rendered");
    assert_eq!(th_fg, custom_heading);
    let (mid_fg, _) = find_cell_fg(8, "├").expect("Table header divider rendered");
    assert_eq!(mid_fg, custom_punct);
    let (bot_fg, _) = find_cell_fg(10, "└").expect("Table bottom-left box border rendered");
    assert_eq!(bot_fg, custom_punct);

    // InteractiveMarkdownModal renders GFM tables with box borders and theme syntax colors
    let imd_doc = bashmenu_core::parse_interactive_markdown_doc(
        "# Test Table\n\n| Col 1 | Col 2 |\n| :--- | ---: |\n| alpha | 42 |\n\n{button: type=\"ok\"}\n",
    );
    let imd_modal = bashmenu_tui::InteractiveMarkdownModal::from_pages("Table Form", imd_doc.pages);
    let mut ibuf = Buffer::empty(area);
    let iinner = imd_modal.render(area, &styles, &mut ibuf);
    let imd_text: String = (iinner.y..iinner.y + iinner.height)
        .map(|y| {
            (iinner.x..iinner.x + iinner.width)
                .map(|x| ibuf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(imd_text.contains('┌') && imd_text.contains('┬') && imd_text.contains('┐'));
    assert!(imd_text.contains("Col 1") && imd_text.contains("Col 2"));
    assert!(imd_text.contains('├') && imd_text.contains('┼') && imd_text.contains('┤'));
    assert!(imd_text.contains("alpha") && imd_text.contains("42"));
    assert!(imd_text.contains('└') && imd_text.contains('┴') && imd_text.contains('┘'));

    // Monochrome styles must keep monochrome syntax palette
    let mono = ResolvedThemeStyles::monochrome();
    assert_eq!(mono.syntax.heading.fg, Some(Color::White));
    assert_eq!(mono.syntax.code.fg, Some(Color::Gray));

    // NoteEditorModal heading must use syntax.heading instead of hardcoded Cyan
    let mut editor = NoteEditorModal::new("Edit Test", "notes.yml", "# Heading\nBody");
    editor.cursor_row = 1;
    let mut ebuf = Buffer::empty(area);
    let einner = editor.render(area, &styles, &mut ebuf);
    let head_cell = &ebuf[(einner.x + 2, einner.y + 1)];
    assert_eq!(head_cell.symbol(), "#");
    assert_eq!(head_cell.fg, custom_heading);
}

#[test]
fn test_input_modal_tab_and_arrow_focus_flow_and_toggle_width() {
    use bashmenu_tui::{InputFocus, InputModal, ToggleModal};
    use crossterm::event::{KeyCode, KeyModifiers};

    // 1. InputModal Tab/Down/Left/Right focus flow between Text, Ok, Cancel
    let mut inp = InputModal::new("Find", "Search term:", "hello");
    assert_eq!(inp.focused_control, InputFocus::Text);
    assert_eq!(
        inp.handle_key_with_modifiers(KeyCode::Tab, KeyModifiers::NONE),
        None
    );
    assert_eq!(inp.focused_control, InputFocus::Ok);
    assert_eq!(
        inp.handle_key_with_modifiers(KeyCode::Right, KeyModifiers::NONE),
        None
    );
    assert_eq!(inp.focused_control, InputFocus::Cancel);
    assert_eq!(
        inp.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE),
        Some(None)
    );

    // Down -> Ok -> Enter submits value
    let mut inp2 = InputModal::new("Find", "Search term:", "world");
    inp2.handle_key_with_modifiers(KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(inp2.focused_control, InputFocus::Ok);
    assert_eq!(
        inp2.handle_key_with_modifiers(KeyCode::Enter, KeyModifiers::NONE),
        Some(Some("world".to_string()))
    );

    // 2. ToggleModal with short text ("Continue Test?") fits all 3 buttons cleanly
    let toggle = ToggleModal::new("Continue Test?", "Continue Test?");
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    let styles = ResolvedThemeStyles::default();
    toggle.render(area, &styles, &mut buf);
    let rendered: String = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        rendered.contains("True"),
        "True button must not clip:\n{rendered}"
    );
    assert!(
        rendered.contains("False"),
        "False button must not clip:\n{rendered}"
    );
    assert!(
        rendered.contains("Cancel"),
        "Cancel button must not clip:\n{rendered}"
    );
}

#[test]
fn test_color_picker_background_and_help_modal_mouse_hit_testing() {
    use bashmenu_tui::{
        active_modal_layout, solve_modal_in_area, BackgroundConfigAction, BackgroundConfigModal,
        ColorPickerModal, HelpModal, ModalEvalFlags, ModalLayoutKind,
    };
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::style::Color;

    let area = Rect::new(0, 0, 100, 30);
    let click = |col: u16, row: u16| MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    };

    // 1. ColorPickerModal: swatch (0, 0) must align with geom.inner_rect.x + 2 (respecting padding)
    let mut cp = ColorPickerModal::new("Pick Color", Color::Indexed(15));
    let cp_layout = active_modal_layout(ModalLayoutKind::ColorPicker);
    let cp_geom = solve_modal_in_area(area, 72, 23, &cp_layout, &ModalEvalFlags::default());
    let cp_gx = cp_geom.inner_rect.x + 2;
    let cp_gy = cp_geom.inner_rect.y + 2;
    // Clicking 1 col left of geom.inner_rect.x + 2 (old unpadded coordinate) must NOT select swatch 0
    assert_eq!(cp.handle_mouse(click(cp_gx - 1, cp_gy), area), None);
    // Clicking exact swatch (0, 0) selects Color::Indexed(0)
    assert_eq!(
        cp.handle_mouse(click(cp_gx, cp_gy), area),
        Some(Some(Color::Indexed(0)))
    );

    // 2. BackgroundConfigModal: buttons on solved modal-buttons slot & out-of-bounds clicks ignored
    let mut bg = BackgroundConfigModal::new(None);
    let bg_layout = active_modal_layout(ModalLayoutKind::Background);
    let bg_geom = solve_modal_in_area(area, 68, 18, &bg_layout, &ModalEvalFlags::default());
    let img_rect = bg_geom.slot("bg-image").expect("bg-image");
    // Out-of-bounds click on scaling row (row y_start + 3, col 0) must not mutate scaling
    assert_eq!(
        bg.handle_mouse(click(0, img_rect.y + 3), area),
        BackgroundConfigAction::None
    );
    // Clicking [ Cancel ] on solved modal-buttons slot returns Cancel
    let btn_rect = bg_geom.slot("modal-buttons").expect("modal-buttons");
    assert_eq!(
        bg.handle_mouse(
            click(btn_rect.x + btn_rect.width.saturating_sub(4), btn_rect.y),
            area
        ),
        BackgroundConfigAction::Cancel
    );

    // 3. HelpModal: clicking outside horizontal bounds on footer row must NOT close modal
    let mut help = HelpModal::new("Help", "Some help text");
    let dialog_w = ((area.width as f32 * 0.90) as u16)
        .min(area.width.saturating_sub(4))
        .max(20);
    let dialog_h = (area.height.saturating_sub(2)).max(10);
    let help_layout = active_modal_layout(ModalLayoutKind::Universal);
    let help_flags = ModalEvalFlags::default()
        .with_flag("has_footer", true)
        .with_height("footer", 2);
    let help_geom = solve_modal_in_area(area, dialog_w, dialog_h, &help_layout, &help_flags);
    let footer_rect = help_geom.slot("modal-footer").expect("modal-footer");
    assert!(!help.handle_mouse(click(0, footer_rect.y), area));
    assert!(help.handle_mouse(click(footer_rect.x + 2, footer_rect.y), area));
}
