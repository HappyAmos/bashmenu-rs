//! Visual menu tree hierarchy, node traversal, and structural tree mutations.

use bashmenu_core::{MenuItem, MenuItemType, MenuSchema, Submenu};
use std::collections::HashSet;

/// A flattened visible row in the menu editor tree
#[derive(Debug, Clone)]
pub struct VisibleNode {
    /// Index path in the menu hierarchy (e.g. `[1, 0]` = second root item's first child)
    pub path: Vec<usize>,
    /// Indentation depth
    pub depth: usize,
    /// Whether this node represents a submenu container
    pub has_children: bool,
    /// Whether this submenu is currently expanded
    pub is_expanded: bool,
    /// Menu item snapshot
    pub item: MenuItem,
}

/// Recursively flattens the menu tree into visible rows based on expanded state
pub fn flatten_tree(menu: &MenuSchema, expanded: &HashSet<Vec<usize>>) -> Vec<VisibleNode> {
    let mut visible = Vec::new();
    flatten_items(&menu.items, &[], 0, expanded, &mut visible);
    visible
}

/// Recursively walks menu items to populate a flat list of visible rows
/// taking expanded submenu paths into account.
fn flatten_items(
    items: &[MenuItem],
    parent_path: &[usize],
    depth: usize,
    expanded: &HashSet<Vec<usize>>,
    out: &mut Vec<VisibleNode>,
) {
    for (idx, item) in items.iter().enumerate() {
        let mut path = parent_path.to_vec();
        path.push(idx);

        let has_children = item.r#type == MenuItemType::Submenu || item.submenu.is_some();
        let is_expanded = has_children && expanded.contains(&path);

        out.push(VisibleNode {
            path: path.clone(),
            depth,
            has_children,
            is_expanded,
            item: item.clone(),
        });

        if is_expanded {
            if let Some(sub) = &item.submenu {
                flatten_items(&sub.items, &path, depth + 1, expanded, out);
            }
        }
    }
}

/// Toggles expansion for all submenu nodes across the tree
pub fn toggle_all_nodes(menu: &MenuSchema, expanded: &mut HashSet<Vec<usize>>) {
    let all_paths = collect_all_submenu_paths(&menu.items, &[]);
    let all_expanded = all_paths.iter().all(|p| expanded.contains(p));
    if all_expanded {
        expanded.clear();
    } else {
        for p in all_paths {
            expanded.insert(p);
        }
    }
}

/// Collects index paths of every submenu container within the item hierarchy.
fn collect_all_submenu_paths(items: &[MenuItem], parent_path: &[usize]) -> Vec<Vec<usize>> {
    let mut paths = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let mut path = parent_path.to_vec();
        path.push(idx);
        if item.r#type == MenuItemType::Submenu || item.submenu.is_some() {
            paths.push(path.clone());
            if let Some(sub) = &item.submenu {
                paths.extend(collect_all_submenu_paths(&sub.items, &path));
            }
        }
    }
    paths
}

/// Retrieves a reference to an item by index path
pub fn find_item<'a>(menu: &'a MenuSchema, path: &[usize]) -> Option<&'a MenuItem> {
    if path.is_empty() {
        return None;
    }
    let mut current_items = &menu.items;
    for (i, &idx) in path.iter().enumerate() {
        let item = current_items.get(idx)?;
        if i == path.len() - 1 {
            return Some(item);
        }
        if let Some(sub) = &item.submenu {
            current_items = &sub.items;
        } else {
            return None;
        }
    }
    None
}

/// Finds the hierarchical index path for a target item based on path, title, or title chain.
pub fn find_node_path(
    menu: &MenuSchema,
    select_path: Option<&str>,
    select_title: Option<&str>,
    title_chain: Option<&str>,
) -> Option<Vec<usize>> {
    // 1. Try select_path if provided
    if let Some(path_str) = select_path {
        let parsed: Result<Vec<usize>, _> = path_str
            .split(',')
            .map(|s| s.trim().parse::<usize>())
            .collect();
        if let Ok(path) = parsed {
            if !path.is_empty() && find_item(menu, &path).is_some() {
                // If select_title is also provided, check if it matches
                if let Some(target_t) = select_title {
                    if let Some(item) = find_item(menu, &path) {
                        let clean_item = bashmenu_tui::strip_bbcode(&item.label)
                            .trim()
                            .to_lowercase();
                        let clean_target =
                            bashmenu_tui::strip_bbcode(target_t).trim().to_lowercase();
                        if clean_item == clean_target || item.label.eq_ignore_ascii_case(target_t) {
                            return Some(path);
                        }
                    }
                } else {
                    return Some(path);
                }
            }
        }
    }

    // 2. Try title_chain if provided (e.g. "Options & Settings > Bashmenu Settings")
    if let Some(chain_str) = title_chain {
        let sep = if chain_str.contains('>') { '>' } else { ',' };
        let segments: Vec<&str> = chain_str
            .split(sep)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !segments.is_empty() {
            let mut curr_path = Vec::new();
            let mut curr_items = &menu.items;
            let mut matched_all = true;

            for seg in &segments {
                let clean_seg = bashmenu_tui::strip_bbcode(seg).trim().to_lowercase();
                let found = curr_items.iter().enumerate().find(|(_, it)| {
                    let clean_it = bashmenu_tui::strip_bbcode(&it.label).trim().to_lowercase();
                    clean_it == clean_seg || it.label.eq_ignore_ascii_case(seg)
                });

                if let Some((idx, item)) = found {
                    curr_path.push(idx);
                    if let Some(sub) = &item.submenu {
                        curr_items = &sub.items;
                    }
                } else {
                    matched_all = false;
                    break;
                }
            }

            if matched_all && !curr_path.is_empty() {
                return Some(curr_path);
            }
        }
    }

    // 3. Fallback to select_title across the entire tree
    if let Some(target_t) = select_title {
        let clean_target = bashmenu_tui::strip_bbcode(target_t).trim().to_lowercase();
        if !clean_target.is_empty() {
            // Pass 1: exact / clean match
            if let Some(p) = find_by_title_recursive(&menu.items, &[], &clean_target, false) {
                return Some(p);
            }
            // Pass 2: substring contains match
            if let Some(p) = find_by_title_recursive(&menu.items, &[], &clean_target, true) {
                return Some(p);
            }
        }
    }

    // 4. Fallback to select_path without title verification if path was valid
    if let Some(path_str) = select_path {
        let parsed: Result<Vec<usize>, _> = path_str
            .split(',')
            .map(|s| s.trim().parse::<usize>())
            .collect();
        if let Ok(path) = parsed {
            if !path.is_empty() && find_item(menu, &path).is_some() {
                return Some(path);
            }
        }
    }

    None
}

/// Recursively locates an item by clean stripped title, matching either exact equality or substring.
fn find_by_title_recursive(
    items: &[MenuItem],
    parent_path: &[usize],
    target_clean: &str,
    substring: bool,
) -> Option<Vec<usize>> {
    for (idx, item) in items.iter().enumerate() {
        let mut path = parent_path.to_vec();
        path.push(idx);

        let clean_it = bashmenu_tui::strip_bbcode(&item.label)
            .trim()
            .to_lowercase();
        let matches = if substring {
            clean_it.contains(target_clean) || target_clean.contains(&clean_it)
        } else {
            clean_it == target_clean || item.label.trim().eq_ignore_ascii_case(target_clean)
        };

        if matches {
            return Some(path);
        }

        if let Some(sub) = &item.submenu {
            if let Some(res) = find_by_title_recursive(&sub.items, &path, target_clean, substring) {
                return Some(res);
            }
        }
    }
    None
}

/// Retrieves a mutable reference to an item by index path
pub fn find_item_mut<'a>(menu: &'a mut MenuSchema, path: &[usize]) -> Option<&'a mut MenuItem> {
    if path.is_empty() {
        return None;
    }
    let mut current_items = &mut menu.items;
    for (i, &idx) in path.iter().enumerate() {
        if i == path.len() - 1 {
            return current_items.get_mut(idx);
        }
        let item = current_items.get_mut(idx)?;
        if let Some(sub) = &mut item.submenu {
            current_items = &mut sub.items;
        } else {
            return None;
        }
    }
    None
}

/// Swaps an item with its preceding sibling
pub fn move_up_sibling(menu: &mut MenuSchema, path: &[usize]) -> Option<Vec<usize>> {
    if path.is_empty() {
        return None;
    }
    let last_idx = *path.last()?;
    if last_idx == 0 {
        return None;
    }

    let parent_path = &path[..path.len() - 1];
    let items = get_container_items_mut(menu, parent_path)?;
    items.swap(last_idx, last_idx - 1);

    let mut new_path = parent_path.to_vec();
    new_path.push(last_idx - 1);
    Some(new_path)
}

/// Swaps an item with its subsequent sibling
pub fn move_down_sibling(menu: &mut MenuSchema, path: &[usize]) -> Option<Vec<usize>> {
    if path.is_empty() {
        return None;
    }
    let last_idx = *path.last()?;
    let parent_path = &path[..path.len() - 1];
    let items = get_container_items_mut(menu, parent_path)?;
    if last_idx + 1 >= items.len() {
        return None;
    }

    items.swap(last_idx, last_idx + 1);
    let mut new_path = parent_path.to_vec();
    new_path.push(last_idx + 1);
    Some(new_path)
}

/// Duplicates the menu item at `path`, inserting the cloned copy directly below
/// it (`last_idx + 1`) in the same parent container.
///
/// Non-divider items receive a `" (Copy)"` suffix on their label (and submenu
/// title if present), while dividers are cloned verbatim. Any `expanded` tree
/// paths referencing siblings after `last_idx` in the same parent container are
/// shifted by `+1` so expanded submenus remain attached to their original nodes.
pub fn duplicate_item(
    menu: &mut MenuSchema,
    path: &[usize],
    expanded: &mut HashSet<Vec<usize>>,
) -> Option<Vec<usize>> {
    let last_idx = *path.last()?;
    let parent_path = &path[..path.len() - 1];
    let items = get_container_items_mut(menu, parent_path)?;
    let original = items.get(last_idx)?;

    let mut cloned = original.clone();
    if !cloned.is_divider() {
        cloned.label = format!("{} (Copy)", cloned.label);
        if let Some(ref mut sub) = cloned.submenu {
            if !sub.title.is_empty() {
                sub.title = format!("{} (Copy)", sub.title);
            }
        }
    }

    let insert_idx = last_idx + 1;
    items.insert(insert_idx, cloned);

    let parent_len = parent_path.len();
    let shifted: HashSet<Vec<usize>> = expanded
        .drain()
        .map(|mut p| {
            if p.len() > parent_len
                && p[..parent_len] == *parent_path
                && p[parent_len] >= insert_idx
            {
                p[parent_len] += 1;
            }
            p
        })
        .collect();
    *expanded = shifted;

    let mut new_path = parent_path.to_vec();
    new_path.push(insert_idx);
    Some(new_path)
}

/// Indents an item into the preceding sibling submenu
pub fn indent_item(
    menu: &mut MenuSchema,
    path: &[usize],
    expanded: &mut HashSet<Vec<usize>>,
) -> Option<Vec<usize>> {
    if path.is_empty() {
        return None;
    }
    let last_idx = *path.last()?;
    if last_idx == 0 {
        return None;
    }

    let parent_path = &path[..path.len() - 1];
    let items = get_container_items_mut(menu, parent_path)?;

    // Check if preceding sibling is a submenu
    let prev_idx = last_idx - 1;
    if items[prev_idx].r#type != MenuItemType::Submenu && items[prev_idx].submenu.is_none() {
        return None;
    }

    let item_to_move = items.remove(last_idx);
    let prev_item = &mut items[prev_idx];
    let sub = prev_item.submenu.get_or_insert_with(|| Submenu {
        title: prev_item.label.clone(),
        items: Vec::new(),
    });
    sub.items.push(item_to_move);
    let new_child_idx = sub.items.len() - 1;

    let mut target_parent = parent_path.to_vec();
    target_parent.push(prev_idx);
    expanded.insert(target_parent.clone());

    let mut new_path = target_parent;
    new_path.push(new_child_idx);
    Some(new_path)
}

/// Outdents an item from a child submenu back into its parent container
pub fn outdent_item(menu: &mut MenuSchema, path: &[usize]) -> Option<Vec<usize>> {
    if path.len() < 2 {
        return None; // Cannot outdent root-level items
    }

    let item_idx = *path.last()?;
    let sub_path = &path[..path.len() - 1];
    let parent_idx = *sub_path.last()?;
    let grandparent_path = &sub_path[..sub_path.len() - 1];

    // Remove from child submenu
    let item_to_move = {
        let sub_items = get_container_items_mut(menu, sub_path)?;
        if item_idx >= sub_items.len() {
            return None;
        }
        sub_items.remove(item_idx)
    };

    // Insert into grandparent container directly after the parent submenu
    let grand_items = get_container_items_mut(menu, grandparent_path)?;
    let insert_pos = (parent_idx + 1).min(grand_items.len());
    grand_items.insert(insert_pos, item_to_move);

    let mut new_path = grandparent_path.to_vec();
    new_path.push(insert_pos);
    Some(new_path)
}

/// Deletes an item by path
pub fn delete_item(menu: &mut MenuSchema, path: &[usize]) -> Option<MenuItem> {
    if path.is_empty() {
        return None;
    }
    let last_idx = *path.last()?;
    let parent_path = &path[..path.len() - 1];
    let items = get_container_items_mut(menu, parent_path)?;
    if last_idx < items.len() {
        Some(items.remove(last_idx))
    } else {
        None
    }
}

/// Inserts a new item as the first child inside the submenu at `path` (falls back
/// to `insert_item_after` if `path` is not a submenu).
pub fn insert_item_into_submenu(
    menu: &mut MenuSchema,
    path: &[usize],
    new_item: MenuItem,
) -> Vec<usize> {
    if let Some(target) = find_item_mut(menu, path) {
        if let Some(ref mut sub) = target.submenu {
            sub.items.insert(0, new_item);
            let mut new_path = path.to_vec();
            new_path.push(0);
            return new_path;
        }
    }
    insert_item_after(menu, path, new_item)
}

/// Inserts a new item directly after the current node
pub fn insert_item_after(menu: &mut MenuSchema, path: &[usize], new_item: MenuItem) -> Vec<usize> {
    let Some(&last_idx) = path.last() else {
        menu.items.push(new_item);
        return vec![menu.items.len() - 1];
    };
    let parent_path = &path[..path.len() - 1];
    if let Some(items) = get_container_items_mut(menu, parent_path) {
        let insert_idx = (last_idx + 1).min(items.len());
        items.insert(insert_idx, new_item);
        let mut new_path = parent_path.to_vec();
        new_path.push(insert_idx);
        new_path
    } else {
        menu.items.push(new_item);
        vec![menu.items.len() - 1]
    }
}

/// Mutates an item's type, migrating payloads and initializing/removing containers
pub fn mutate_item_type(item: &mut MenuItem, new_type_str: &str) {
    let old_type = item.r#type.clone();

    if new_type_str == "{divider}" || new_type_str == "divider" {
        item.r#type = MenuItemType::Divider;
        item.label = "{divider}".to_string();
        item.command = None;
        item.action = None;
        item.script = None;
        item.file = None;
        item.submenu = None;
        return;
    }

    let target_type = match new_type_str {
        "submenu" => MenuItemType::Submenu,
        "menu" => MenuItemType::Menu,
        "command" => MenuItemType::Command,
        "script" => MenuItemType::Script,
        "config" => MenuItemType::Config,
        "toggle" => MenuItemType::Toggle,
        "radio" => MenuItemType::Radio,
        "editor" => MenuItemType::Editor,
        "notebook" => MenuItemType::Notebook,
        "exit" => MenuItemType::Exit,
        "back" => MenuItemType::Back,
        "theme_selector" => MenuItemType::ThemeSelector,
        "layout_picker" => MenuItemType::LayoutPicker,
        "python" => MenuItemType::Python,
        other => MenuItemType::Other(other.to_string()),
    };

    // Migrate payload
    match &target_type {
        MenuItemType::Submenu => {
            if item.submenu.is_none() {
                item.submenu = Some(Submenu {
                    title: item.label.clone(),
                    items: Vec::new(),
                });
            }
        }
        MenuItemType::Command => {
            if item.command.is_none() {
                item.command = item
                    .action
                    .take()
                    .or(item.script.take())
                    .or(item.file.take());
            }
            if old_type == MenuItemType::Submenu {
                item.submenu = None;
            }
        }
        MenuItemType::Script => {
            if item.script.is_none() {
                item.script = item
                    .action
                    .take()
                    .or(item.command.take())
                    .or(item.file.take());
            }
            if old_type == MenuItemType::Submenu {
                item.submenu = None;
            }
        }
        MenuItemType::Editor | MenuItemType::Notebook | MenuItemType::Menu => {
            if item.file.is_none() {
                item.file = item
                    .action
                    .take()
                    .or(item.command.take())
                    .or(item.script.take());
            }
            if old_type == MenuItemType::Submenu {
                item.submenu = None;
            }
        }
        _ => {
            if old_type == MenuItemType::Submenu {
                item.submenu = None;
            }
        }
    }

    item.r#type = target_type;
}

/// Scope for `menuedit` `F7` Export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportScope {
    /// Export only the currently selected submenu folder or leaf item.
    SelectedNode,
    /// Export the entire root menu.
    EntireMenu,
}

/// Target placement for `menuedit` `F6` Import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPlacement {
    /// Append imported entries inside the currently selected submenu folder.
    IntoSubmenu,
    /// Insert imported entries immediately below the currently selected item.
    BelowSelected,
}

/// Wrapping mode for `menuedit` `F6` Import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportWrapMode {
    /// Insert the imported `.mnu` file's top-level items directly.
    UnwrapItems,
    /// Wrap the imported `.mnu` file as a new submenu folder named after its title.
    WrapAsSubmenu,
}

/// Builds a standalone valid [`MenuSchema`] for export from `root` using
/// `selected_path` and `scope`.
pub fn export_menu_schema(
    root: &MenuSchema,
    selected_path: &[usize],
    scope: ExportScope,
) -> MenuSchema {
    match scope {
        ExportScope::EntireMenu => root.clone(),
        ExportScope::SelectedNode => {
            if let Some(item) = find_item(root, selected_path) {
                if let Some(ref sub) = item.submenu {
                    let sub_t = sub.title.trim();
                    let label_t = item.label.trim();
                    let title = if sub_t.is_empty()
                        || (sub_t.eq_ignore_ascii_case("new submenu")
                            && !label_t.is_empty()
                            && !label_t.eq_ignore_ascii_case("new submenu"))
                    {
                        item.label.clone()
                    } else {
                        sub.title.clone()
                    };
                    let mut schema = MenuSchema {
                        title,
                        items: sub.items.clone(),
                        ..MenuSchema::default()
                    };
                    schema.set_icon(item.icon.clone());
                    schema
                } else {
                    let mut schema = MenuSchema {
                        title: item.label.clone(),
                        items: vec![item.clone()],
                        ..MenuSchema::default()
                    };
                    schema.set_icon(item.icon.clone());
                    schema
                }
            } else {
                root.clone()
            }
        }
    }
}

/// Imports `imported` into `root` at `selected_path` according to `placement`
/// and `wrap`. Returns `(path_to_first_imported_item, inserted_item_count)`.
pub fn import_menu_schema(
    root: &mut MenuSchema,
    selected_path: &[usize],
    imported: MenuSchema,
    placement: ImportPlacement,
    wrap: ImportWrapMode,
) -> (Vec<usize>, usize) {
    let items_to_insert: Vec<MenuItem> = match wrap {
        ImportWrapMode::UnwrapItems => imported.items,
        ImportWrapMode::WrapAsSubmenu => {
            let icon = imported.icon().map(ToOwned::to_owned);
            let title = if imported.title.trim().is_empty() {
                "Imported".to_string()
            } else {
                imported.title
            };
            vec![MenuItem {
                label: title.clone(),
                icon,
                r#type: MenuItemType::Submenu,
                submenu: Some(Submenu {
                    title,
                    items: imported.items,
                }),
                ..MenuItem::default()
            }]
        }
    };

    let count = items_to_insert.len();
    if count == 0 {
        return (selected_path.to_vec(), 0);
    }

    if selected_path.is_empty() {
        let start_idx = root.items.len();
        root.items.extend(items_to_insert);
        return (vec![start_idx], count);
    }

    if placement == ImportPlacement::IntoSubmenu {
        if let Some(target_item) = find_item_mut(root, selected_path) {
            if let Some(ref mut sub) = target_item.submenu {
                let start_idx = sub.items.len();
                sub.items.extend(items_to_insert);
                let mut new_path = selected_path.to_vec();
                new_path.push(start_idx);
                return (new_path, count);
            }
        }
    }

    // BelowSelected (or fallback when IntoSubmenu targeted a non-submenu)
    let parent_path = &selected_path[..selected_path.len() - 1];
    let target_idx = selected_path[selected_path.len() - 1];
    if let Some(container) = get_container_items_mut(root, parent_path) {
        let insert_idx = (target_idx + 1).min(container.len());
        for (offset, item) in items_to_insert.into_iter().enumerate() {
            container.insert(insert_idx + offset, item);
        }
        let mut new_path = parent_path.to_vec();
        new_path.push(insert_idx);
        return (new_path, count);
    }

    let start_idx = root.items.len();
    root.items.extend(items_to_insert);
    (vec![start_idx], count)
}

/// Converts an arbitrary menu/folder title into a clean `.mnu` export filename
/// (e.g. `"Applications [Apps]"` -> `"applications.mnu"`).
pub fn slugify_export_filename(name: &str) -> String {
    // Strip trailing bracketed tag like " [Apps]" before slugifying
    let base = name.split('[').next().unwrap_or(name).trim();
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "menu-export.mnu".to_string()
    } else {
        format!("{trimmed}.mnu")
    }
}

/// Left-truncates `text` with `"..."` when its character count exceeds `max_w`,
/// keeping the rightmost characters (such as the filename at the end of a path) visible.
pub fn truncate_left_with_ellipsis(text: &str, max_w: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_w {
        return text.to_string();
    }
    if max_w <= 3 {
        return ".".repeat(max_w);
    }
    let keep = max_w - 3;
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("...{}", tail)
}

/// Traverses the menu hierarchy down to `parent_path` and returns a mutable reference to the containing item vector.
fn get_container_items_mut<'a>(
    menu: &'a mut MenuSchema,
    parent_path: &[usize],
) -> Option<&'a mut Vec<MenuItem>> {
    if parent_path.is_empty() {
        return Some(&mut menu.items);
    }
    let mut current_items = &mut menu.items;
    for &idx in parent_path {
        let item = current_items.get_mut(idx)?;
        let sub = item.submenu.as_mut()?;
        current_items = &mut sub.items;
    }
    Some(current_items)
}
