//! Integration tests for BashEdit text buffer, swap file lifecycle, and
//! recovery invariants.

use bashedit_cli::{
    compute_file_sha256, compute_visual_lines, cursor_to_visual, get_swap_path, is_pid_running,
    move_visual_down, move_visual_end, move_visual_home, move_visual_up, page_visual_down,
    page_visual_up, read_swap_file, remove_swap_file, wrap_line_ranges, write_swap_file,
    EditorBuffer, SWAP_MAGIC,
};
use std::fs;
use std::path::PathBuf;

#[test]
fn test_compute_file_sha256() {
    assert_eq!(
        compute_file_sha256(&PathBuf::from("/nonexistent/file.txt")),
        ""
    );

    let tmp_dir = std::env::temp_dir().join(format!("bashedit_sha_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let sample = tmp_dir.join("sample.txt");
    fs::write(&sample, "Hello World\n").unwrap();

    let sha = compute_file_sha256(&sample);
    assert_eq!(sha.len(), 64);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_get_swap_path_colocated() {
    let target = PathBuf::from("/tmp/my_project/code.sh");
    let swp = get_swap_path(&target);
    assert_eq!(swp, PathBuf::from("/tmp/my_project/.code.sh.swp"));
}

#[test]
fn test_is_pid_running() {
    assert!(!is_pid_running(0));
    assert!(is_pid_running(std::process::id()));
    assert!(!is_pid_running(99999999));
}

#[test]
fn test_write_and_read_swap_file() {
    let tmp_dir = std::env::temp_dir().join(format!("bashedit_swp_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let target = tmp_dir.join("test.txt");
    fs::write(&target, "Original Line 1\nOriginal Line 2\n").unwrap();

    let swp_path = get_swap_path(&target);
    let lines = vec![
        "Recovered Line A".to_string(),
        "Recovered Line B".to_string(),
    ];

    let ok = write_swap_file(&swp_path, &target, &lines, 12345.0, "dummy_sha");
    assert!(ok);
    assert!(swp_path.exists());

    let (header, read_lines) = read_swap_file(&swp_path).expect("Must read swap file");
    assert_eq!(header.magic, SWAP_MAGIC);
    assert_eq!(header.pid, std::process::id());
    assert_eq!(header.line_count, 2);
    assert_eq!(read_lines, lines);

    // Remove swap
    assert!(remove_swap_file(&swp_path));
    assert!(!swp_path.exists());
    assert!(!remove_swap_file(&swp_path));

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_editor_buffer_typing_and_save() {
    let tmp_dir = std::env::temp_dir().join(format!("bashedit_buf_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let target = tmp_dir.join("buffer_test.txt");

    let mut buf = EditorBuffer::open(&target).unwrap();
    assert_eq!(buf.lines.len(), 1);
    assert_eq!(buf.lines[0], "");

    // Type "echo hello"
    for ch in "echo hello".chars() {
        buf.insert_char(ch);
    }
    assert_eq!(buf.lines[0], "echo hello");
    assert!(buf.is_modified);

    // Insert newline and type "exit 0"
    buf.insert_newline();
    for ch in "exit 0".chars() {
        buf.insert_char(ch);
    }
    assert_eq!(buf.lines.len(), 2);
    assert_eq!(buf.lines[1], "exit 0");

    // Save to disk
    buf.save_to_disk().unwrap();
    assert!(!buf.is_modified);

    // Verify content on disk
    let disk_content = fs::read_to_string(&target).unwrap();
    assert_eq!(disk_content, "echo hello\nexit 0");

    buf.cleanup_swap();
    assert!(!buf.swap_path.exists());

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_read_only_mode_prevents_saving() {
    let tmp_dir = std::env::temp_dir().join(format!("bashedit_ro_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let target = tmp_dir.join("ro_test.txt");
    fs::write(&target, "Read only content\n").unwrap();

    let mut buf = EditorBuffer::open(&target).unwrap();
    buf.is_read_only = true;

    // Typing in read only mode has no effect
    buf.insert_char('x');
    assert_eq!(buf.lines[0], "Read only content");

    // Saving in read only mode returns Err
    let save_res = buf.save_to_disk();
    assert!(save_res.is_err());

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_editor_buffer_empty_and_save_as() {
    let mut buf = EditorBuffer::new_empty();
    assert!(buf.file_path.is_none());
    assert_eq!(buf.lines.len(), 1);
    assert_eq!(buf.lines[0], "");

    // Saving without path fails
    assert!(buf.save_to_disk().is_err());

    // Type text
    for ch in "hello empty buffer".chars() {
        buf.insert_char(ch);
    }
    assert!(buf.is_modified);

    let tmp_dir = std::env::temp_dir().join(format!("bashedit_empty_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let target = tmp_dir.join("save_as.txt");

    buf.set_file_path(target.clone());
    assert!(buf.file_path.is_some());
    assert!(buf.save_to_disk().is_ok());

    let disk_content = fs::read_to_string(&target).unwrap();
    assert_eq!(disk_content, "hello empty buffer");

    buf.cleanup_swap();
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_editor_buffer_word_navigation() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec![
        "The quick brown fox jumps.".to_string(),
        "Second line here.".to_string(),
    ];

    // Initial position: row 0, col 0
    assert_eq!(buf.cursor_row, 0);
    assert_eq!(buf.cursor_col, 0);

    // Move word right -> "quick" (index 4)
    buf.move_word_right();
    assert_eq!(buf.cursor_col, 4);

    // Move word right -> "brown" (index 10)
    buf.move_word_right();
    assert_eq!(buf.cursor_col, 10);

    // Move word left -> "quick" (index 4)
    buf.move_word_left();
    assert_eq!(buf.cursor_col, 4);

    // Move word left -> "The" (index 0)
    buf.move_word_left();
    assert_eq!(buf.cursor_col, 0);
}

#[test]
fn test_editor_buffer_tilde_expansion() {
    let home = std::env::var("HOME").unwrap();
    let buf = EditorBuffer::open("~/.bashrc").expect("open ~/.bashrc");
    assert!(buf.file_path.is_some());
    let path = buf.file_path.unwrap();
    assert_eq!(path, PathBuf::from(&home).join(".bashrc"));
}

#[test]
fn test_editor_buffer_undo_redo() {
    let mut buf = EditorBuffer::new_empty();
    buf.insert_char('a');
    buf.insert_char('b');
    buf.insert_char('c');
    assert_eq!(buf.lines[0], "abc");

    assert!(buf.undo());
    assert_eq!(buf.lines[0], "ab");

    assert!(buf.undo());
    assert_eq!(buf.lines[0], "a");

    assert!(buf.redo());
    assert_eq!(buf.lines[0], "ab");

    assert!(buf.redo());
    assert_eq!(buf.lines[0], "abc");
}

#[test]
fn test_editor_buffer_cut_copy_paste() {
    let mut buf = EditorBuffer::new_empty();
    for ch in "hello world".chars() {
        buf.insert_char(ch);
    }
    assert_eq!(buf.lines[0], "hello world");

    let mut cutbuffer = Vec::new();
    // Mark selection of "world" (col 6..11)
    buf.cursor_col = 6;
    buf.toggle_mark();
    buf.cursor_col = 11;
    assert!(buf.get_selection_range().is_some());

    // Cut selection
    assert!(buf.cut(&mut cutbuffer));
    assert_eq!(cutbuffer, vec!["world"]);
    assert_eq!(buf.lines[0], "hello ");

    // Move to beginning and paste
    buf.cursor_col = 0;
    assert!(buf.paste(&cutbuffer));
    assert_eq!(buf.lines[0], "worldhello ");
}

#[test]
fn test_editor_buffer_search() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec![
        "First line".to_string(),
        "Second target line".to_string(),
        "Third line".to_string(),
    ];
    buf.cursor_row = 0;
    buf.cursor_col = 0;

    assert!(buf.search("target"));
    assert_eq!(buf.cursor_row, 1);
    assert_eq!(buf.cursor_col, 7);

    assert!(!buf.search("nonexistent"));
}

#[test]
fn test_editor_buffer_paragraph_navigation() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec![
        "Para 1 line 1".to_string(),
        "Para 1 line 2".to_string(),
        "".to_string(),
        "Para 2 line 1".to_string(),
    ];
    buf.cursor_row = 0;
    buf.cursor_col = 0;

    buf.move_paragraph_down();
    assert_eq!(buf.cursor_row, 3);

    buf.move_paragraph_up();
    assert_eq!(buf.cursor_row, 0);
}

#[test]
fn test_editor_legend_row_spread() {
    let items_r1 = [
        "F1 Help",
        "F2 Whitespace",
        "F3 ASCII",
        "F4 Colors",
        "F5 Macros",
        "F6 MD",
        "F7 Lineno",
        "F8 MD Ref",
        "F9 Wrap",
    ];
    let items_r2 = [
        "^N Tab",
        "^O Open",
        "^S Save",
        "^⇧S SaveAs",
        "^F Find",
        "Alt+| Ruler",
        "^Z Undo",
        "Alt+←/→ Tab",
        "^Q/ESC Exit",
    ];

    let avail_w = 110;
    let (line_r1, ranges_r1) = bashmenu_tui::spread_gutter_line_layout(&items_r1, avail_w);
    let (line_r2, ranges_r2) = bashmenu_tui::spread_gutter_line_layout(&items_r2, avail_w);

    assert_eq!(bashmenu_tui::gutter_text_width(&line_r1), avail_w);
    assert_eq!(bashmenu_tui::gutter_text_width(&line_r2), avail_w);

    assert_eq!(ranges_r1.len(), 9);
    assert_eq!(ranges_r2.len(), 9);

    assert_eq!(ranges_r1[0].0, 0);
    assert_eq!(ranges_r1[8].1, avail_w);
    assert_eq!(ranges_r2[0].0, 0);
    assert_eq!(ranges_r2[8].1, avail_w);
}

#[test]
fn test_save_as_file_picker_workflow() {
    use bashmenu_tui::FilePickerModal;
    use crossterm::event::KeyCode;

    let tmp_dir = std::env::temp_dir().join(format!("bashedit_saveas_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);

    // Create an untitled buffer
    let mut buf = EditorBuffer::new_empty();
    assert!(buf.file_path.is_none());
    buf.insert_char('H');
    buf.insert_char('i');

    // Simulate opening FilePickerModal for Save As
    let mut picker = FilePickerModal::new("Save File As", &tmp_dir, false).with_allow_new(true);

    // User presses 'n' to enter new filename
    assert!(picker.handle_key(KeyCode::Char('n')).is_none());
    assert!(picker.creating_new);

    // User types "saved_note.txt"
    for c in "saved_note.txt".chars() {
        assert!(picker.handle_key(KeyCode::Char(c)).is_none());
    }

    // User presses Enter
    let res = picker.handle_key(KeyCode::Enter);
    let chosen_path = res
        .expect("Should return some result")
        .expect("Should have chosen a path");
    assert_eq!(chosen_path, tmp_dir.join("saved_note.txt"));

    // Buffer saves to that chosen path
    buf.set_file_path(chosen_path.clone());
    assert_eq!(buf.file_path, Some(chosen_path.clone()));
    buf.save_to_disk().unwrap();
    assert!(chosen_path.exists());
    assert_eq!(fs::read_to_string(&chosen_path).unwrap(), "Hi");

    // Clean up
    let _ = fs::remove_file(&chosen_path);
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_bashedit_save_as_dialog_with_input_box_and_buttons() {
    use bashmenu_tui::{FilePickerFocus, FilePickerModal};
    use crossterm::event::{KeyCode, KeyModifiers};

    let tmp_dir = std::env::temp_dir().join(format!("bashedit_saveas_gui_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();

    let sub_folder = tmp_dir.join("docs");
    fs::create_dir_all(&sub_folder).unwrap();

    let mut buf = EditorBuffer::new_empty();
    buf.insert_char('A');
    buf.insert_char('B');
    buf.insert_char('C');

    // Simulate opening Save As modal via with_save_as
    let mut picker = FilePickerModal::new("Save File As", &tmp_dir, false)
        .with_save_as(true)
        .with_file_name("untitled.txt");

    assert!(picker.is_save_as);
    // Dialog loads with focus on top control: List
    assert_eq!(picker.focused_control, FilePickerFocus::List);
    assert_eq!(picker.file_name_input, "untitled.txt");

    // Hit Tab to jump immediately to "File name:" input field
    picker.handle_key(KeyCode::Tab);
    assert_eq!(picker.focused_control, FilePickerFocus::FileNameInput);

    // Clear file name and enter "my_script.sh"
    picker.handle_key_with_modifiers(KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!(picker.file_name_input, "");

    for c in "my_script.sh".chars() {
        picker.handle_key(KeyCode::Char(c));
    }
    assert_eq!(picker.file_name_input, "my_script.sh");

    // Select the "docs" folder in the file browser area
    picker.focused_control = FilePickerFocus::List;
    while picker.selected_item_name() != Some("docs")
        && picker.selected_idx + 1 < picker.item_count()
    {
        picker.handle_key(KeyCode::Down);
    }
    assert_eq!(picker.selected_item_name(), Some("docs"));

    // Switch focus back to the text input box and press Enter to confirm saving
    picker.focused_control = FilePickerFocus::FileNameInput;
    let chosen = picker.handle_key(KeyCode::Enter);
    assert_eq!(chosen, Some(Some(sub_folder.join("my_script.sh"))));

    let final_path = chosen.unwrap().unwrap();
    buf.set_file_path(final_path.clone());
    buf.save_to_disk().unwrap();
    assert!(final_path.exists());
    assert_eq!(fs::read_to_string(&final_path).unwrap(), "ABC");

    // Clean up
    let _ = fs::remove_file(&final_path);
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_editor_buffer_shift_directional_selection() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec!["Line 1: abc".to_string(), "Line 2: def".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 0;

    // Simulate Shift+Right 4 times
    buf.mark_active = true;
    buf.mark_row = 0;
    buf.mark_col = 0;
    for _ in 0..4 {
        buf.move_right();
    }
    assert_eq!(buf.cursor_col, 4);
    assert_eq!(buf.get_selection_range(), Some(((0, 0), (0, 4))));

    // Simulate Shift+Down
    buf.move_down();
    assert_eq!(buf.cursor_row, 1);
    assert_eq!(buf.get_selection_range(), Some(((0, 0), (1, 4))));

    // Delete selection
    assert!(buf.delete_selection());
    assert_eq!(buf.lines.len(), 1);
    assert_eq!(buf.lines[0], " 2: def");
    assert!(!buf.mark_active);
}

#[test]
fn test_bashedit_cli_whitespace_and_tab_flags() {
    let bin = env!("CARGO_BIN_EXE_bashedit");
    let output = std::process::Command::new(bin)
        .arg("--help")
        .output()
        .expect("bashedit --help must run");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--show-whitespace"));
    assert!(stdout.contains("--tab-to-spaces"));
    assert!(stdout.contains("--wrap"));
}

#[test]
fn test_bashedit_cli_locale_flag() {
    let bin = env!("CARGO_BIN_EXE_bashedit");
    let output = std::process::Command::new(bin)
        .arg("--help")
        .output()
        .expect("bashedit --help must run");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("-L, --locale") || stdout.contains("--locale <LOCALE>"),
        "Help output must document -L / --locale flag: {}",
        stdout
    );
}

#[test]
fn test_wrap_line_ranges() {
    // Empty line
    let empty: Vec<char> = "".chars().collect();
    assert_eq!(wrap_line_ranges(&empty, 20), vec![(0, 0)]);

    // Short line within width
    let short: Vec<char> = "hello world".chars().collect();
    assert_eq!(wrap_line_ranges(&short, 20), vec![(0, 11)]);

    // Word wrap at whitespace
    let text: Vec<char> = "alpha beta gamma delta".chars().collect();
    // "alpha beta " is 11 chars
    // "gamma delta" is 11 chars
    let ranges = wrap_line_ranges(&text, 11);
    assert_eq!(ranges, vec![(0, 11), (11, 22)]);
    assert_eq!(
        &text[ranges[0].0..ranges[0].1],
        &"alpha beta ".chars().collect::<Vec<_>>()[..]
    );
    assert_eq!(
        &text[ranges[1].0..ranges[1].1],
        &"gamma delta".chars().collect::<Vec<_>>()[..]
    );

    // Long word exceeding line width breaks at boundary
    let long_word: Vec<char> = "abcdefghijklmnopqrstuvwxyz".chars().collect();
    let ranges_long = wrap_line_ranges(&long_word, 10);
    assert_eq!(ranges_long, vec![(0, 10), (10, 20), (20, 26)]);
}

#[test]
fn test_compute_visual_lines() {
    let lines = vec![
        "First short line".to_string(),
        "Second very long line that will certainly wrap across multiple rows in bashedit"
            .to_string(),
        "Third line".to_string(),
    ];
    let v_lines = compute_visual_lines(&lines, 30);

    // Line 0 is short, exactly 1 chunk
    assert_eq!(v_lines[0].doc_row, 0);
    assert!(v_lines[0].is_first_chunk);
    assert!(v_lines[0].is_last_chunk);

    // Line 1 is long and wraps
    let line1_chunks: Vec<_> = v_lines.iter().filter(|v| v.doc_row == 1).collect();
    assert!(line1_chunks.len() >= 3);
    assert!(line1_chunks[0].is_first_chunk);
    assert!(!line1_chunks[0].is_last_chunk);
    assert!(!line1_chunks[1].is_first_chunk);
    assert!(!line1_chunks[1].is_last_chunk);
    assert!(line1_chunks.last().unwrap().is_last_chunk);

    // Line 2 is short, exactly 1 chunk
    let line2_chunks: Vec<_> = v_lines.iter().filter(|v| v.doc_row == 2).collect();
    assert_eq!(line2_chunks.len(), 1);
    assert!(line2_chunks[0].is_first_chunk);
    assert!(line2_chunks[0].is_last_chunk);
}

#[test]
fn test_cursor_to_visual_mapping() {
    let lines = vec![
        "0123456789".to_string(),
        "abcdefghij 0123456789 extra".to_string(),
    ];
    // With width 11:
    // doc_row 0: (0, 10) -> v_idx 0
    // doc_row 1: "abcdefghij " (0..11) -> v_idx 1, "0123456789 " (11..22) -> v_idx 2, "extra" (22..27) -> v_idx 3
    let v_lines = compute_visual_lines(&lines, 11);

    // Document 0, col 5
    assert_eq!(cursor_to_visual(&v_lines, 0, 5), (0, 5));

    // Document 1, col 3 -> visual row 1, col 3
    assert_eq!(cursor_to_visual(&v_lines, 1, 3), (1, 3));

    // Document 1, col 14 -> visual row 2, col 3
    assert_eq!(cursor_to_visual(&v_lines, 1, 14), (2, 3));

    // Document 1, col 24 -> visual row 3, col 2
    assert_eq!(cursor_to_visual(&v_lines, 1, 24), (3, 2));
}

#[test]
fn test_visual_vertical_navigation() {
    let lines = vec![
        "Short header".to_string(),
        "First segment of wrapped text. Second segment of wrapped text. Third segment.".to_string(),
        "Short footer".to_string(),
    ];
    let v_lines = compute_visual_lines(&lines, 32);

    let mut row = 0;
    let mut col = 5;

    // Move down from doc_row 0 into first chunk of doc_row 1
    move_visual_down(&v_lines, &mut row, &mut col);
    assert_eq!(row, 1);
    assert_eq!(col, 5);

    // Move down into second chunk of doc_row 1
    move_visual_down(&v_lines, &mut row, &mut col);
    assert_eq!(row, 1);
    let (v_idx, col_off) = cursor_to_visual(&v_lines, row, col);
    assert_eq!(v_idx, 2);
    assert_eq!(col_off, 5);

    // Move up back into first chunk of doc_row 1
    move_visual_up(&v_lines, &mut row, &mut col);
    assert_eq!(row, 1);
    assert_eq!(cursor_to_visual(&v_lines, row, col).0, 1);

    // Move up back to doc_row 0
    move_visual_up(&v_lines, &mut row, &mut col);
    assert_eq!(row, 0);
    assert_eq!(cursor_to_visual(&v_lines, row, col).0, 0);

    // Move up at top boundary doesn't panic or change
    move_visual_up(&v_lines, &mut row, &mut col);
    assert_eq!(row, 0);
}

#[test]
fn test_visual_home_and_end_navigation() {
    let lines = vec![
        "First segment of wrapped line. Second segment of wrapped line. Third segment.".to_string(),
    ];
    let v_lines = compute_visual_lines(&lines, 32);

    // Place cursor in middle of chunk 1 (visual row 1)
    let chunk1_start = v_lines[1].start_col;
    let mut col = chunk1_start + 10;
    assert_ne!(col, chunk1_start);

    // First Home moves to start of visual chunk
    move_visual_home(&v_lines, 0, &mut col);
    assert_eq!(col, chunk1_start);

    // Second Home moves to start of entire document line (0)
    move_visual_home(&v_lines, 0, &mut col);
    assert_eq!(col, 0);

    // First End moves to end of first visual chunk
    let line_len = lines[0].chars().count();
    move_visual_end(&v_lines, 0, &mut col, line_len);
    assert_eq!(col, v_lines[0].end_col.saturating_sub(1));

    // Second End moves to end of full document line
    move_visual_end(&v_lines, 0, &mut col, line_len);
    assert_eq!(col, line_len);
}

#[test]
fn test_visual_page_navigation() {
    let mut lines = Vec::new();
    for i in 0..20 {
        lines.push(format!("Line {} with some text", i));
    }
    let v_lines = compute_visual_lines(&lines, 40);

    let mut row = 0;
    let mut col = 0;

    // Page down by 5
    page_visual_down(&v_lines, &mut row, &mut col, 5);
    assert_eq!(row, 5);

    // Page down by 10
    page_visual_down(&v_lines, &mut row, &mut col, 10);
    assert_eq!(row, 15);

    // Page up by 7
    page_visual_up(&v_lines, &mut row, &mut col, 7);
    assert_eq!(row, 8);

    // Page up past top clamps to 0
    page_visual_up(&v_lines, &mut row, &mut col, 20);
    assert_eq!(row, 0);
}

#[test]
fn test_bracketed_paste_cr_normalization_and_single_undo() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec!["hello world".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 6;
    // Select "world"
    buf.mark_active = true;
    buf.mark_row = 0;
    buf.mark_col = 6;
    buf.cursor_col = 11;

    // Simulate Linux terminal Bracketed Paste (<Ctrl+Shift+V>) sending bare '\r'
    assert!(buf.paste_text("line1\r  indented\rline3"));
    assert_eq!(
        buf.lines,
        vec![
            "hello line1".to_string(),
            "  indented".to_string(),
            "line3".to_string(),
        ]
    );
    assert!(buf.lines.iter().all(|l| !l.contains('\r')));
    assert_eq!(buf.cursor_row, 2);
    assert_eq!(buf.cursor_col, 5);

    // Single undo must restore original buffer and replaced selection in one step
    assert!(buf.undo());
    assert_eq!(buf.lines, vec!["hello world".to_string()]);

    // Also verify CRLF (\r\n) normalization
    buf.mark_active = false;
    buf.cursor_row = 0;
    buf.cursor_col = 11;
    assert!(buf.paste_text("\r\nsecond\r\nthird"));
    assert_eq!(
        buf.lines,
        vec![
            "hello world".to_string(),
            "second".to_string(),
            "third".to_string(),
        ]
    );
    assert!(buf.lines.iter().all(|l| !l.contains('\r')));
}

#[test]
fn test_auto_indent_on_enter_and_disabled_mode() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec!["    let x = 1;".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 14;

    // Default auto-indent preserves 4 leading spaces
    buf.insert_newline();
    assert_eq!(buf.lines, vec!["    let x = 1;", "    "]);
    assert_eq!((buf.cursor_row, buf.cursor_col), (1, 4));

    // Splitting mid-line preserves leading indent before remainder
    buf.lines = vec!["\tkey: value".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 6; // right before "value"
    buf.insert_newline();
    assert_eq!(buf.lines, vec!["\tkey: ", "\tvalue"]);
    assert_eq!((buf.cursor_row, buf.cursor_col), (1, 1));

    // Pressing Enter inside leading whitespace only copies up to cursor_col
    buf.lines = vec!["      code".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 2;
    buf.insert_newline();
    assert_eq!(buf.lines, vec!["  ", "      code"]);
    assert_eq!((buf.cursor_row, buf.cursor_col), (1, 2));

    // Disabled auto-indent drops to column 0
    buf.lines = vec!["    indented".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 12;
    buf.insert_newline_with_indent(false);
    assert_eq!(buf.lines, vec!["    indented", ""]);
    assert_eq!((buf.cursor_row, buf.cursor_col), (1, 0));

    // Bracketed paste bypasses auto-indent (no staircase double-indentation)
    buf.lines = vec!["    ".to_string()];
    buf.cursor_row = 0;
    buf.cursor_col = 4;
    assert!(buf.paste_text("line1\n    line2\n        line3"));
    assert_eq!(buf.lines, vec!["    line1", "    line2", "        line3"]);
}

#[test]
fn test_unindent_single_line_and_multiline_selection() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec![
        "      alpha".to_string(),
        "\tbeta".to_string(),
        "  gamma".to_string(),
    ];
    buf.cursor_row = 0;
    buf.cursor_col = 8;

    // Single-line unindent with tabstop=4 removes 4 spaces and shifts cursor
    buf.unindent(4);
    assert_eq!(buf.lines[0], "  alpha");
    assert_eq!(buf.cursor_col, 4);

    // Multi-line selection unindent removes up to tabstop spaces or 1 tab per line
    buf.mark_active = true;
    buf.mark_row = 0;
    buf.mark_col = 2;
    buf.cursor_row = 2;
    buf.cursor_col = 5;
    buf.unindent(4);
    assert_eq!(buf.lines, vec!["alpha", "beta", "gamma"]);
    assert_eq!(buf.mark_col, 0);
    assert_eq!(buf.cursor_col, 3);

    // Single undo restores all three lines
    buf.undo();
    assert_eq!(buf.lines, vec!["  alpha", "\tbeta", "  gamma"]);
}

#[test]
fn test_select_all_and_no_auto_indent_flag_and_help() {
    let mut buf = EditorBuffer::new_empty();
    buf.lines = vec![
        "first".to_string(),
        "second".to_string(),
        "third".to_string(),
    ];
    buf.cursor_row = 1;
    buf.cursor_col = 2;

    buf.select_all();
    assert!(buf.mark_active);
    assert_eq!((buf.mark_row, buf.mark_col), (0, 0));
    assert_eq!((buf.cursor_row, buf.cursor_col), (2, 5));

    let mut cutbuf = Vec::new();
    buf.copy_selection(&mut cutbuf);
    assert_eq!(cutbuf, vec!["first", "second", "third"]);

    // Verify `--no-auto-indent` appears in `bashedit --help`
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_bashedit"))
        .arg("--help")
        .output()
        .expect("Failed to execute bashedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--no-auto-indent"));

    // Verify F1 help manual loads assets/docs/bashedit.md cleanly
    let help = bashmenu_core::load_tool_doc_markdown("bashedit.md");
    assert!(help.contains("# bashedit"));
    assert!(help.contains("Alt+I"));
    assert!(help.contains("Alt+H"));
    assert!(help.contains("Shift+Tab"));
    assert!(help.contains("Ctrl+Shift+S"));
}

#[test]
fn test_bashedit_syntax_detection_highlighting_and_cli_flags() {
    let dir = std::env::temp_dir().join(format!("bashedit_syntax_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rs_file = dir.join("sample.rs");
    std::fs::write(&rs_file, "fn hello() {\n    // greet\n    let n = 42;\n}\n")
        .expect("write sample.rs");

    let mut buf = EditorBuffer::open(&rs_file).expect("open sample.rs");
    assert_eq!(buf.syntax_name(), Some("Rust"));

    let spans = buf.highlight_visible_lines(0, buf.lines.len());
    assert_eq!(spans.len(), 4);
    assert!(spans[0]
        .iter()
        .any(|s| s.token == bashmenu_core::SyntaxToken::Keyword));
    assert!(spans[1]
        .iter()
        .any(|s| s.token == bashmenu_core::SyntaxToken::Comment));
    assert!(spans[2]
        .iter()
        .any(|s| s.token == bashmenu_core::SyntaxToken::Number));

    // Explicit override to plain disables syntax
    buf.set_syntax_override(Some("plain".to_string()));
    assert_eq!(buf.syntax_name(), None);

    // Verify `--syntax` and `--no-syntax` appear in `bashedit --help`
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_bashedit"))
        .arg("--help")
        .output()
        .expect("Failed to execute bashedit --help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--syntax"));
    assert!(stdout.contains("--no-syntax"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_bashedit_permanent_status_badges_option2_and_compact() {
    use bashedit_cli::{
        build_bashedit_status_badges, EditorStatusSnapshot, KeyboardLockState, StatusBadgeKind,
    };

    let snap = EditorStatusSnapshot {
        show_whitespace: false,
        auto_indent: true,
        soft_wrap: true,
        syntax_enabled: true,
        syntax_name: Some("Rust"),
        locks: KeyboardLockState {
            caps: Some(true),
            num: Some(false),
            scroll: Some(false),
        },
        is_read_only: false,
        is_modified: true,
    };

    let full = build_bashedit_status_badges(snap, false);
    let full_texts: Vec<&str> = full.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        full_texts,
        vec![
            "WS:Off",
            "AI:On",
            "Wrap:On",
            "Syn:Rust",
            "CAPS",
            "num",
            "scrl",
            "[Modified]"
        ]
    );
    assert_eq!(full[0].kind, StatusBadgeKind::Inactive);
    assert_eq!(full[1].kind, StatusBadgeKind::Active);
    assert_eq!(full[4].kind, StatusBadgeKind::Active);
    assert_eq!(full[5].kind, StatusBadgeKind::Inactive);
    assert_eq!(full[7].kind, StatusBadgeKind::FileModified);

    let compact = build_bashedit_status_badges(snap, true);
    let compact_texts: Vec<&str> = compact.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        compact_texts,
        vec!["ws", "AI", "WRP", "SYN:Rust", "CAPS", "num", "scrl", "[Mod]"]
    );
}

#[test]
fn test_swap_idle_flush_and_paste_immediate_flush() {
    use bashedit_cli::{read_swap_file, EditorBuffer};
    use std::time::Duration;

    let tmp_dir = std::env::temp_dir().join(format!("bashedit_idle_swp_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let file_path = tmp_dir.join("notes.txt");
    std::fs::write(&file_path, "initial").unwrap();

    let mut buf = EditorBuffer::open(&file_path).expect("open file");
    buf.cursor_col = 7;

    // 1. Type fewer than 20 chars -> idle flush persists them to .swp
    for ch in " + short".chars() {
        buf.insert_char(ch);
    }
    assert!(buf.keystroke_counter > 0 && buf.keystroke_counter < 20);
    assert!(buf.flush_swap_if_idle(Duration::ZERO));
    assert_eq!(buf.keystroke_counter, 0);
    let (_, recovered) = read_swap_file(&buf.swap_path).expect("read swap after idle flush");
    assert_eq!(recovered, vec!["initial + short".to_string()]);

    // 2. Paste flushes immediately without waiting for 20 edits or idle timeout
    assert!(buf.paste_text("\npasted line"));
    assert_eq!(buf.keystroke_counter, 0);
    let (_, recovered2) = read_swap_file(&buf.swap_path).expect("read swap after paste");
    assert_eq!(
        recovered2,
        vec!["initial + short".to_string(), "pasted line".to_string()]
    );

    buf.cleanup_swap();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
