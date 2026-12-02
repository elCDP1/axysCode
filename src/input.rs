use crate::{
    app::{App, AppMode, Focus, PendingAction, PromptKind},
    editor::Buffer,
    fs_ops,
};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};
use tui_textarea::CursorMove;

/// Returns `true` to signal the app should close.
pub fn handle_key(app: &mut App, key: KeyEvent) -> Result<bool> {
    app.status_msg = None;

    match app.mode.clone() {
        AppMode::Help => {
            app.mode = AppMode::Normal;
            Ok(false)
        }
        AppMode::ConfirmDiscard(action) => handle_confirm(app, key, action),
        AppMode::ConfirmDelete(path) => handle_delete_confirm(app, key, path),
        AppMode::Prompt(kind) => handle_prompt(app, key, kind),
        AppMode::Info(_) => {
            app.mode = AppMode::Normal;
            Ok(false)
        }
        AppMode::Search => handle_search(app, key),
        AppMode::Normal => match app.focus {
            Focus::Tree => handle_tree(app, key),
            Focus::Editor => handle_editor(app, key),
        },
    }
}

pub fn cancel_mouse_drag(app: &mut App) {
    restore_dragged_text(app);
    app.mouse_dragging = false;
}

pub fn sync_viewport_for_screen(app: &mut App, screen: Rect) {
    let areas = crate::ui::areas(screen, app.editor.is_open());
    if let Some(editor_area) = areas.editor {
        let text_area = crate::ui::editor_text_area(editor_area, app.mode == AppMode::Search);
        sync_editor_viewport(app, text_area);
    }
}

#[cfg(test)]
mod viewport_tests {
    use super::*;

    #[test]
    fn resize_recalculates_viewport_from_current_editor_cursor() {
        let root = std::env::temp_dir().join(format!("axyscode-resize-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("long.txt");
        std::fs::write(
            &path,
            (0..80).map(|i| format!("line {i}\n")).collect::<String>(),
        )
        .unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(path).unwrap();
        app.focus = Focus::Editor;
        app.editor
            .buf_mut()
            .unwrap()
            .textarea
            .move_cursor(CursorMove::Jump(60, 0));

        sync_viewport_for_screen(&mut app, Rect::new(0, 0, 80, 14));

        assert!(app.editor_viewport.0 > 0);
        let compact_viewport = app.editor_viewport.0;
        sync_viewport_for_screen(&mut app, Rect::new(0, 0, 80, 40));
        assert!(app.editor_viewport.0 <= compact_viewport);

        std::fs::remove_dir_all(root).unwrap();
    }
}

pub fn handle_mouse(app: &mut App, mouse: MouseEvent, screen: Rect) -> Result<()> {
    if !matches!(app.mode, AppMode::Normal | AppMode::Search) {
        cancel_mouse_drag(app);
        return Ok(());
    }
    app.status_msg = None;
    let areas = crate::ui::areas(screen, app.editor.is_open());
    if let Some(editor_area) = areas.editor {
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && contains(areas.footer, mouse.column, mouse.row)
            && mouse.column >= editor_area.x
            && mouse.column < editor_area.x.saturating_add(editor_area.width)
        {
            app.focus = Focus::Editor;
            if let Some(action) = toolbar_action(
                mouse.row.saturating_sub(areas.footer.y),
                mouse.column.saturating_sub(editor_area.x) as usize,
            ) {
                run_toolbar_action(app, action);
            }
            return Ok(());
        }
        let text_area = crate::ui::editor_text_area(editor_area, app.mode == AppMode::Search);
        let is_drag =
            app.mouse_dragging && matches!(mouse.kind, MouseEventKind::Drag(MouseButton::Left));
        if contains(text_area, mouse.column, mouse.row) || is_drag {
            app.focus = Focus::Editor;
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some((row, col)) =
                        mouse_text_position(app, text_area, mouse.column, mouse.row)
                    {
                        if let Some(buffer) = app.editor.buf_mut() {
                            let selected = buffer.textarea.selection_range();
                            if let Some((start, _end)) = selected
                                .filter(|(start, end)| (row, col) >= *start && (row, col) <= *end)
                            {
                                buffer.textarea.cut();
                                let text = buffer.textarea.yank_text().to_owned();
                                buffer.update_dirty();
                                app.mouse_drag_text = Some((text, start.0, start.1));
                            } else {
                                buffer.textarea.cancel_selection();
                                buffer
                                    .textarea
                                    .move_cursor(CursorMove::Jump(row as u16, col as u16));
                                buffer.textarea.start_selection();
                            }
                        }
                        app.mouse_dragging = true;
                        sync_editor_viewport(app, text_area);
                    }
                }
                MouseEventKind::Drag(MouseButton::Left) if app.mouse_dragging => {
                    let scroll = if mouse.row < text_area.y {
                        -1
                    } else if mouse.row >= text_area.y.saturating_add(text_area.height) {
                        1
                    } else {
                        0
                    };
                    if scroll != 0 {
                        if let Some(buffer) = app.editor.buf_mut() {
                            buffer.textarea.scroll((scroll, 0));
                        }
                        app.editor_viewport.0 = if scroll > 0 {
                            app.editor_viewport.0.saturating_add(scroll as usize)
                        } else {
                            app.editor_viewport.0.saturating_sub((-scroll) as usize)
                        };
                        sync_editor_viewport(app, text_area);
                    }
                    let x = mouse.column.clamp(
                        text_area.x,
                        text_area
                            .x
                            .saturating_add(text_area.width.saturating_sub(1)),
                    );
                    let y = mouse.row.clamp(
                        text_area.y,
                        text_area
                            .y
                            .saturating_add(text_area.height.saturating_sub(1)),
                    );
                    if let Some((row, col)) = mouse_text_position(app, text_area, x, y) {
                        if let Some(buffer) = app.editor.buf_mut() {
                            buffer
                                .textarea
                                .move_cursor(CursorMove::Jump(row as u16, col as u16));
                        }
                        sync_editor_viewport(app, text_area);
                    }
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    if let Some((row, col)) =
                        mouse_text_position(app, text_area, mouse.column, mouse.row)
                    {
                        let dragged_text = app.mouse_drag_text.take();
                        if let Some(buffer) = app.editor.buf_mut() {
                            if let Some((text, _, _)) = dragged_text {
                                buffer.textarea.cancel_selection();
                                buffer
                                    .textarea
                                    .move_cursor(CursorMove::Jump(row as u16, col as u16));
                                buffer.textarea.insert_str(text);
                                buffer.update_dirty();
                            } else {
                                buffer
                                    .textarea
                                    .move_cursor(CursorMove::Jump(row as u16, col as u16));
                            }
                        }
                        sync_editor_viewport(app, text_area);
                    }
                    app.mouse_dragging = false;
                }
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    let delta = if matches!(mouse.kind, MouseEventKind::ScrollUp) {
                        -3
                    } else {
                        3
                    };
                    if let Some(buffer) = app.editor.buf_mut() {
                        buffer.textarea.scroll((delta, 0));
                    }
                    app.editor_viewport.0 = if delta > 0 {
                        app.editor_viewport.0.saturating_add(delta as usize)
                    } else {
                        app.editor_viewport.0.saturating_sub((-delta) as usize)
                    };
                    sync_editor_viewport(app, text_area);
                }
                _ => {}
            }
            return Ok(());
        }
    }

    if matches!(mouse.kind, MouseEventKind::Up(MouseButton::Left)) {
        restore_dragged_text(app);
        app.mouse_dragging = false;
    }

    let tree_inner = Rect {
        x: areas.tree.x.saturating_add(1),
        y: areas.tree.y.saturating_add(1),
        width: areas.tree.width.saturating_sub(2),
        height: areas.tree.height.saturating_sub(2),
    };
    if contains(tree_inner, mouse.column, mouse.row) {
        app.focus = Focus::Tree;
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let visible_rows = tree_inner.height.max(1) as usize;
                let first = app
                    .tree
                    .cursor
                    .saturating_sub(visible_rows.saturating_sub(1));
                let selected = first + mouse.row.saturating_sub(tree_inner.y) as usize;
                if selected < app.tree.nodes.len() {
                    app.tree.cursor = selected;
                    let now = Instant::now();
                    let double_click = app.last_tree_click.is_some_and(|(x, y, then)| {
                        x == mouse.column
                            && y == mouse.row
                            && now.duration_since(then) <= Duration::from_millis(450)
                    });
                    app.last_tree_click = Some((mouse.column, mouse.row, now));
                    if double_click {
                        handle_tree(app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))?;
                        app.last_tree_click = None;
                    }
                }
            }
            MouseEventKind::ScrollUp => app.tree.move_up(),
            MouseEventKind::ScrollDown => app.tree.move_down(),
            _ => {}
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ToolbarAction {
    Save,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    Search,
}

fn toolbar_action(row: u16, x: usize) -> Option<ToolbarAction> {
    let actions: &[(ToolbarAction, &str)] = match row {
        0 => &[
            (ToolbarAction::Save, " Guardar ^S "),
            (ToolbarAction::Copy, " Copiar ^C "),
            (ToolbarAction::Cut, " Cortar ^X "),
            (ToolbarAction::Paste, " Pegar ^V "),
        ],
        1 => &[
            (ToolbarAction::Undo, " Deshacer ^Z "),
            (ToolbarAction::Redo, " Rehacer ^Y "),
            (ToolbarAction::Search, " Buscar ^F "),
        ],
        _ => return None,
    };
    let mut left = 0;
    for (action, label) in actions {
        let right = left + label.chars().count();
        if (left..right).contains(&x) {
            return Some(*action);
        }
        left = right;
    }
    None
}

fn run_toolbar_action(app: &mut App, action: ToolbarAction) {
    match action {
        ToolbarAction::Save => {
            app.status_msg = match app.editor.save_current() {
                Ok(()) => Some("Guardado".to_owned()),
                Err(error) => Some(format!("No se pudo guardar: {error}")),
            };
        }
        ToolbarAction::Copy => {
            if let Some(buffer) = app.editor.buf_mut() {
                buffer.textarea.copy();
            }
        }
        ToolbarAction::Cut => {
            if let Some(buffer) = app.editor.buf_mut() {
                buffer.textarea.cut();
                buffer.update_dirty();
            }
        }
        ToolbarAction::Paste => {
            if let Some(buffer) = app.editor.buf_mut() {
                buffer.textarea.paste();
                buffer.update_dirty();
            }
        }
        ToolbarAction::Undo => {
            if let Some(buffer) = app.editor.buf_mut() {
                buffer.textarea.undo();
                buffer.update_dirty();
            }
        }
        ToolbarAction::Redo => {
            if let Some(buffer) = app.editor.buf_mut() {
                buffer.textarea.redo();
                buffer.update_dirty();
            }
        }
        ToolbarAction::Search => {
            app.mode = AppMode::Search;
            app.editor.search_query.clear();
        }
    }
}

fn restore_dragged_text(app: &mut App) {
    let Some((text, row, col)) = app.mouse_drag_text.take() else {
        return;
    };
    if let Some(buffer) = app.editor.buf_mut() {
        buffer
            .textarea
            .move_cursor(CursorMove::Jump(row as u16, col as u16));
        buffer.textarea.insert_str(text);
        buffer.update_dirty();
    }
}

fn contains(rect: Rect, x: u16, y: u16) -> bool {
    x >= rect.x
        && x < rect.x.saturating_add(rect.width)
        && y >= rect.y
        && y < rect.y.saturating_add(rect.height)
}

fn mouse_text_position(app: &App, area: Rect, x: u16, y: u16) -> Option<(usize, usize)> {
    let buffer = app.editor.buf()?;
    let row = app.editor_viewport.0 + y.saturating_sub(area.y) as usize;
    let line_count = buffer.textarea.lines().len();
    let row = row.min(line_count.saturating_sub(1));
    let gutter = line_count.to_string().len() + 2;
    let display_col = app.editor_viewport.1 + x.saturating_sub(area.x) as usize;
    let col = display_col
        .saturating_sub(gutter)
        .min(buffer.textarea.lines()[row].chars().count());
    Some((row, col))
}

fn sync_editor_viewport(app: &mut App, area: Rect) {
    let Some(buffer) = app.editor.buf() else {
        return;
    };
    let (row, col) = buffer.textarea.cursor();
    let (top, left) = app.editor_viewport;
    let height = area.height.max(1) as usize;
    let width = area.width.max(1) as usize;
    let top = if row < top {
        row
    } else if top + height <= row {
        row + 1 - height
    } else {
        top
    };
    let gutter = buffer.textarea.lines().len().to_string().len() + 2;
    let display_col = if col <= gutter {
        col.saturating_mul(2)
    } else {
        col + gutter
    };
    let left = if display_col < left {
        display_col
    } else if left + width <= display_col {
        display_col + 1 - width
    } else {
        left
    };
    app.editor_viewport = (top, left);
}

fn handle_delete_confirm(app: &mut App, key: KeyEvent, path: std::path::PathBuf) -> Result<bool> {
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            app.mode = AppMode::Normal;
            let result = if app.editor.has_open_under(&path) {
                Err(anyhow::anyhow!(
                    "close open document(s) under this path before deleting it"
                ))
            } else {
                fs_ops::remove(&path)
            };
            match result.and_then(|()| app.tree.refresh()) {
                Ok(()) => app.status_msg = Some(format!("Deleted {}", path.display())),
                Err(error) => app.status_msg = Some(format!("Could not delete: {error}")),
            }
        }
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => app.mode = AppMode::Normal,
        _ => {}
    }
    Ok(false)
}

fn handle_prompt(app: &mut App, key: KeyEvent, kind: PromptKind) -> Result<bool> {
    match key.code {
        KeyCode::Esc => {
            app.mode = AppMode::Normal;
            app.prompt.clear();
        }
        KeyCode::Enter => {
            let input = std::mem::take(&mut app.prompt);
            app.mode = AppMode::Normal;
            if input.is_empty()
                && !matches!(
                    kind,
                    PromptKind::Filter | PromptKind::FindFiles | PromptKind::ReplaceWith
                )
            {
                return Ok(false);
            }
            if matches!(kind, PromptKind::ReplaceFind) {
                app.replace_query = input;
                app.prompt.clear();
                app.mode = AppMode::Prompt(PromptKind::ReplaceWith);
                return Ok(false);
            }
            if matches!(kind, PromptKind::ReplaceWith) {
                let count = app.editor.replace_all_literal(&app.replace_query, &input);
                app.replace_query.clear();
                app.status_msg = Some(format!("Replaced {count} occurrence(s)"));
                return Ok(false);
            }
            let root = app.tree.root.clone();
            let is_filter = matches!(&kind, PromptKind::Filter | PromptKind::FindFiles);
            let success_message = match &kind {
                PromptKind::CreateFile => "File created".to_owned(),
                PromptKind::CreateDirectory => "Directory created".to_owned(),
                PromptKind::Rename(_) => "Renamed".to_owned(),
                PromptKind::Copy(_) => "Copied".to_owned(),
                PromptKind::Move(_) => "Moved".to_owned(),
                PromptKind::Filter => format!(
                    "Filter: {}",
                    if input.is_empty() {
                        "off"
                    } else {
                        input.as_str()
                    }
                ),
                PromptKind::FindFiles => format!("Search results for: {input}"),
                PromptKind::ReplaceFind | PromptKind::ReplaceWith => unreachable!(),
            };
            let result = match kind {
                PromptKind::CreateFile => fs_ops::create_file(&fs_ops::resolve_from(&root, &input)),
                PromptKind::CreateDirectory => {
                    fs_ops::create_directory(&fs_ops::resolve_from(&root, &input))
                }
                PromptKind::Rename(source) => {
                    let destination = fs_ops::resolve_from(&root, &input);
                    fs_ops::rename(&source, &destination)
                        .and_then(|()| app.editor.relocate_paths(&source, &destination))
                }
                PromptKind::Copy(source) => {
                    fs_ops::copy(&source, &fs_ops::resolve_from(&root, &input))
                }
                PromptKind::Move(source) => {
                    let destination_dir = fs_ops::resolve_from(&root, &input);
                    let destination = destination_dir.join(source.file_name().unwrap_or_default());
                    fs_ops::move_entry(&source, &destination)
                        .and_then(|()| app.editor.relocate_paths(&source, &destination))
                }
                PromptKind::Filter => app.tree.set_filter(input.clone()),
                PromptKind::FindFiles => app.tree.search_names(input.clone()),
                PromptKind::ReplaceFind | PromptKind::ReplaceWith => unreachable!(),
            };
            match result {
                Ok(()) => {
                    if !is_filter {
                        if let Err(error) = app.tree.refresh() {
                            app.status_msg =
                                Some(format!("Operation succeeded; refresh failed: {error}"));
                            return Ok(false);
                        }
                    }
                    app.status_msg = Some(success_message);
                }
                Err(error) => app.status_msg = Some(format!("File operation failed: {error}")),
            }
        }
        KeyCode::Backspace => {
            app.prompt.pop();
        }
        KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.prompt.push(character)
        }
        _ => {}
    }
    Ok(false)
}

fn start_prompt(app: &mut App, kind: PromptKind, initial: String) {
    app.prompt = initial;
    app.mode = AppMode::Prompt(kind);
}

// ─── ConfirmDiscard mode ────────────────────────────────────────────────────

fn handle_confirm(app: &mut App, key: KeyEvent, action: PendingAction) -> Result<bool> {
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') => match app.editor.save_current() {
            Ok(()) => apply_pending_action(app, action),
            Err(e) => {
                app.mode = AppMode::Normal;
                app.status_msg = Some(format!("Could not save: {e}"));
                Ok(false)
            }
        },
        KeyCode::Char('n') | KeyCode::Char('N') => {
            if matches!(action, PendingAction::OpenFile(_)) {
                app.editor.close_document();
            }
            apply_pending_action(app, action)
        }
        KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc => {
            app.mode = AppMode::Normal;
            Ok(false)
        }
        _ => Ok(false),
    }
}

/// Executes the pending action (either after saving, or after the user
/// decided to discard changes).
fn apply_pending_action(app: &mut App, action: PendingAction) -> Result<bool> {
    app.mode = AppMode::Normal;
    match action {
        PendingAction::Quit => Ok(true),
        PendingAction::CloseEditor => {
            app.editor.close_document();
            app.editor_viewport = (0, 0);
            if !app.editor.is_open() {
                app.focus = Focus::Tree;
            }
            Ok(false)
        }
        PendingAction::OpenFile(path) => {
            match app.editor.open_file(path) {
                Ok(()) => {
                    app.focus = Focus::Editor;
                    app.editor_viewport = (0, 0);
                }
                Err(e) => app.status_msg = Some(format!("Could not open file: {e}")),
            }
            Ok(false)
        }
    }
}

// ─── Search mode ────────────────────────────────────────────────────────────

fn handle_search(app: &mut App, key: KeyEvent) -> Result<bool> {
    match key.code {
        KeyCode::Esc => {
            app.mode = AppMode::Normal;
            app.editor.search_query.clear();
            if let Some(buf) = app.editor.buf_mut() {
                if let Err(error) = buf.textarea.set_search_pattern("") {
                    app.status_msg = Some(format!("Could not clear search: {error}"));
                }
            }
        }
        KeyCode::Enter => {
            if let Some(buf) = app.editor.buf_mut() {
                if !buf.textarea.search_forward(false) {
                    app.status_msg = Some("No more matches".to_string());
                }
            }
        }
        KeyCode::Backspace => {
            app.editor.search_query.pop();
            apply_search_pattern(app);
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.editor.search_query.push(c);
            apply_search_pattern(app);
        }
        _ => {}
    }
    Ok(false)
}

fn apply_search_pattern(app: &mut App) {
    let query = app.editor.search_query.clone();
    let result = app
        .editor
        .buf_mut()
        .map(|buf| buf.textarea.set_search_pattern(&query));
    if let Some(Err(error)) = result {
        app.status_msg = Some(format!("Invalid search pattern: {error}"));
    }
}

// ─── Focus: Tree ────────────────────────────────────────────────────────────

fn handle_tree(app: &mut App, key: KeyEvent) -> Result<bool> {
    match (key.modifiers, key.code) {
        (KeyModifiers::NONE, KeyCode::Up) => {
            app.tree.move_up();
        }
        (KeyModifiers::NONE, KeyCode::Down) => {
            app.tree.move_down();
        }
        (KeyModifiers::NONE, KeyCode::PageUp) => app.tree.move_page(-1),
        (KeyModifiers::NONE, KeyCode::PageDown) => app.tree.move_page(1),
        (KeyModifiers::NONE, KeyCode::Home) => app.tree.cursor = 0,
        (KeyModifiers::NONE, KeyCode::End) => {
            app.tree.cursor = app.tree.nodes.len().saturating_sub(1);
        }
        (KeyModifiers::NONE, KeyCode::Left) => {
            let expanded = app
                .tree
                .current_node()
                .is_some_and(|node| node.is_dir && node.expanded);
            if expanded {
                if let Err(error) = app.tree.toggle_node() {
                    app.status_msg = Some(format!("Could not collapse directory: {error}"));
                }
            } else if let Err(error) = app.tree.parent_directory() {
                app.status_msg = Some(format!("Could not open parent: {error}"));
            }
        }
        (KeyModifiers::NONE, KeyCode::Right) => match app.tree.enter_directory() {
            Ok(true) => {}
            Ok(false) => app.status_msg = Some("Select a directory to enter".to_owned()),
            Err(error) => app.status_msg = Some(format!("Could not enter directory: {error}")),
        },
        (KeyModifiers::NONE, KeyCode::Backspace) => match app.tree.parent_directory() {
            Ok(true) => {}
            Ok(false) => app.status_msg = Some("Already at the top-level directory".to_owned()),
            Err(error) => app.status_msg = Some(format!("Could not open parent: {error}")),
        },
        (KeyModifiers::NONE, KeyCode::Enter) => {
            if let Some(node) = app.tree.current_node() {
                if node.is_dir {
                    if app.tree.search_query.is_some() {
                        app.status_msg = Some("Press → to enter a matching directory".to_owned());
                    } else if let Err(e) = app.tree.toggle_node() {
                        app.status_msg = Some(format!("Could not open directory: {e}"));
                    }
                } else {
                    let path = node.path.clone();
                    if app.editor.is_open_path(&path) {
                        app.editor.search_query.clear();
                        app.focus = Focus::Editor;
                    } else {
                        match Buffer::open(path.clone()) {
                            Ok(buffer) if app.editor.has_unsaved() => {
                                drop(buffer);
                                app.mode = AppMode::ConfirmDiscard(PendingAction::OpenFile(path));
                            }
                            Ok(buffer) => {
                                app.editor.replace_document(buffer);
                                app.editor_viewport = (0, 0);
                                app.focus = Focus::Editor;
                            }
                            Err(error) => {
                                app.status_msg = Some(format!("Could not open file: {error}"))
                            }
                        }
                    }
                }
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('h')) => {
            if let Err(e) = app.tree.toggle_hidden() {
                app.status_msg = Some(format!("Could not read directory: {e}"));
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('/')) => {
            start_prompt(app, PromptKind::Filter, app.tree.filter.clone());
        }
        (KeyModifiers::NONE, KeyCode::Char('f')) => {
            start_prompt(app, PromptKind::FindFiles, String::new());
        }
        (KeyModifiers::NONE, KeyCode::Char('s')) => match app.tree.cycle_sort() {
            Ok(()) => app.status_msg = Some(format!("Sorted by {:?}", app.tree.sort)),
            Err(error) => app.status_msg = Some(format!("Could not sort entries: {error}")),
        },
        (KeyModifiers::NONE, KeyCode::Char('R')) => match app.tree.refresh() {
            Ok(()) => app.status_msg = Some("Directory refreshed".to_owned()),
            Err(error) => app.status_msg = Some(format!("Could not refresh directory: {error}")),
        },
        (KeyModifiers::NONE, KeyCode::Char('a')) => {
            start_prompt(app, PromptKind::CreateFile, String::new())
        }
        (KeyModifiers::SHIFT, KeyCode::Char('A')) => {
            start_prompt(app, PromptKind::CreateDirectory, String::new())
        }
        (KeyModifiers::NONE, KeyCode::Char('r')) => {
            if let Some(node) = app.tree.current_node() {
                let path = node.path.clone();
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned);
                if let Some(name) = name {
                    start_prompt(app, PromptKind::Rename(path), name);
                } else {
                    app.status_msg = Some(
                        "This name is not valid UTF-8; rename it outside the prompt".to_owned(),
                    );
                }
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('c')) => {
            if let Some(node) = app.tree.current_node() {
                let path = node.path.clone();
                let initial = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(|name| format!("{name}.copy"))
                    .unwrap_or_default();
                start_prompt(app, PromptKind::Copy(path), initial);
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('m')) => {
            if let Some(node) = app.tree.current_node() {
                start_prompt(app, PromptKind::Move(node.path.clone()), String::from("."));
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('d')) => {
            if let Some(node) = app.tree.current_node() {
                app.mode = AppMode::ConfirmDelete(node.path.clone());
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('i')) => {
            if let Some(node) = app.tree.current_node() {
                match fs_ops::inspect(&node.path) {
                    Ok(info) => app.mode = AppMode::Info(info),
                    Err(error) => {
                        app.status_msg = Some(format!("Could not inspect entry: {error}"))
                    }
                }
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('?')) => {
            app.mode = AppMode::Help;
        }
        (KeyModifiers::CONTROL, KeyCode::Tab) => {
            if app.editor.is_open() {
                toggle_focus(app);
            } else {
                app.status_msg = Some("No document open".to_string());
            }
        }
        (KeyModifiers::NONE, KeyCode::F(6)) => {
            if app.editor.is_open() {
                toggle_focus(app);
            } else {
                app.status_msg = Some("No document open".to_string());
            }
        }
        (KeyModifiers::NONE, KeyCode::Char('q')) | (KeyModifiers::NONE, KeyCode::Esc) => {
            return trigger_quit(app);
        }
        _ => {}
    }
    Ok(false)
}

// ─── Focus: Editor ──────────────────────────────────────────────────────────

fn handle_editor(app: &mut App, key: KeyEvent) -> Result<bool> {
    match (key.modifiers, key.code) {
        (KeyModifiers::CONTROL, KeyCode::Tab) => {
            toggle_focus(app);
        }
        (KeyModifiers::NONE, KeyCode::F(6)) => {
            toggle_focus(app);
        }

        (KeyModifiers::CONTROL, KeyCode::Char('w')) => {
            if app.editor.has_unsaved() {
                app.mode = AppMode::ConfirmDiscard(PendingAction::CloseEditor);
            } else {
                app.editor.close_document();
                app.editor_viewport = (0, 0);
                if !app.editor.is_open() {
                    app.focus = Focus::Tree;
                }
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('s')) => {
            app.status_msg = match app.editor.save_current() {
                Ok(()) => Some("Saved.".to_string()),
                Err(e) => Some(format!("Could not save: {e}")),
            };
        }

        (KeyModifiers::CONTROL, KeyCode::Char('f')) => {
            app.mode = AppMode::Search;
            app.editor.search_query.clear();
        }

        (KeyModifiers::CONTROL, KeyCode::Char('h')) => {
            start_prompt(app, PromptKind::ReplaceFind, String::new());
        }
        (KeyModifiers::CONTROL, KeyCode::Char('r')) | (KeyModifiers::NONE, KeyCode::F(4)) => {
            start_prompt(app, PromptKind::ReplaceFind, String::new());
        }

        (KeyModifiers::CONTROL, KeyCode::Char('z')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.undo();
                buf.update_dirty();
            }
        }
        (KeyModifiers::CONTROL, KeyCode::Char('y')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.redo();
                buf.update_dirty();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('a')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.select_all();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Left) => move_cursor(app, CursorMove::WordBack, false),
        (KeyModifiers::CONTROL, KeyCode::Right) => move_cursor(app, CursorMove::WordForward, false),
        (KeyModifiers::CONTROL, KeyCode::Backspace) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.delete_word();
                buf.update_dirty();
            }
        }
        (KeyModifiers::CONTROL, KeyCode::Delete) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.delete_next_word();
                buf.update_dirty();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('c')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.copy();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('x')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.cut();
                buf.update_dirty();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('v')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.paste();
                buf.update_dirty();
            }
        }

        (KeyModifiers::NONE, KeyCode::Esc) => {
            return trigger_quit(app);
        }

        (KeyModifiers::NONE, KeyCode::Left) => move_cursor(app, CursorMove::Back, false),
        (KeyModifiers::NONE, KeyCode::Right) => move_cursor(app, CursorMove::Forward, false),
        (KeyModifiers::NONE, KeyCode::Up) => move_cursor(app, CursorMove::Up, false),
        (KeyModifiers::NONE, KeyCode::Down) => move_cursor(app, CursorMove::Down, false),
        (KeyModifiers::NONE, KeyCode::Home) => move_cursor(app, CursorMove::Head, false),
        (KeyModifiers::NONE, KeyCode::End) => move_cursor(app, CursorMove::End, false),

        (KeyModifiers::SHIFT, KeyCode::Left) => move_cursor(app, CursorMove::Back, true),
        (KeyModifiers::SHIFT, KeyCode::Right) => move_cursor(app, CursorMove::Forward, true),
        (KeyModifiers::SHIFT, KeyCode::Up) => move_cursor(app, CursorMove::Up, true),
        (KeyModifiers::SHIFT, KeyCode::Down) => move_cursor(app, CursorMove::Down, true),
        (KeyModifiers::SHIFT, KeyCode::Home) => move_cursor(app, CursorMove::Head, true),
        (KeyModifiers::SHIFT, KeyCode::End) => move_cursor(app, CursorMove::End, true),

        _ => {
            if let Some(buf) = app.editor.buf_mut() {
                let modified = buf.textarea.input_without_shortcuts(key);
                if modified {
                    buf.update_dirty();
                }
            }
        }
    }
    Ok(false)
}

fn move_cursor(app: &mut App, m: CursorMove, extend_selection: bool) {
    if let Some(buf) = app.editor.buf_mut() {
        if extend_selection {
            if !buf.textarea.is_selecting() {
                buf.textarea.start_selection();
            }
        } else {
            buf.textarea.cancel_selection();
        }
        buf.textarea.move_cursor(m);
    }
}

fn toggle_focus(app: &mut App) {
    if app.editor.is_open() {
        app.focus = match app.focus {
            Focus::Tree => Focus::Editor,
            Focus::Editor => Focus::Tree,
        };
    }
}

// ─── Helpers ────────────────────────────────────────────────────────────────

fn trigger_quit(app: &mut App) -> Result<bool> {
    if app.editor.has_unsaved() {
        app.mode = AppMode::ConfirmDiscard(PendingAction::Quit);
        Ok(false)
    } else {
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEvent, MouseEvent};
    use std::{fs, time::SystemTime};

    fn key(app: &mut App, code: KeyCode) {
        handle_key(app, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
    }

    fn root() -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("axyscode-input-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn open_from_tree(app: &mut App, path: &std::path::Path) {
        app.tree.cursor = app
            .tree
            .nodes
            .iter()
            .position(|node| node.path == path)
            .expect("file should be listed");
        key(app, KeyCode::Enter);
    }

    #[test]
    fn opening_another_file_offers_save_discard_and_cancel() {
        let root = root();
        let first = root.join("a.txt");
        let second = root.join("b.txt");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(first.clone()).unwrap();
        app.editor
            .buf_mut()
            .unwrap()
            .textarea
            .move_cursor(CursorMove::End);
        app.editor
            .buf_mut()
            .unwrap()
            .textarea
            .insert_str(" changed");
        app.editor.buf_mut().unwrap().update_dirty();
        open_from_tree(&mut app, &second);
        assert!(matches!(
            app.mode,
            AppMode::ConfirmDiscard(PendingAction::OpenFile(_))
        ));

        key(&mut app, KeyCode::Char('c'));
        assert_eq!(app.editor.buf().unwrap().path, first);
        assert!(app.editor.is_open());

        open_from_tree(&mut app, &second);
        key(&mut app, KeyCode::Char('y'));
        assert_eq!(fs::read_to_string(&first).unwrap(), "first changed");
        assert_eq!(app.editor.buf().unwrap().path, second);
        assert!(app.editor.is_open());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ctrl_tab_toggles_editor_and_file_browser_focus() {
        let root = root();
        let file = root.join("note.txt");
        fs::write(&file, "hello").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file).unwrap();
        app.focus = Focus::Editor;
        handle_key(&mut app, KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL)).unwrap();
        assert_eq!(app.focus, Focus::Tree);
        handle_key(&mut app, KeyEvent::new(KeyCode::Tab, KeyModifiers::CONTROL)).unwrap();
        assert_eq!(app.focus, Focus::Editor);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mouse_drag_selects_editor_text() {
        let root = root();
        let file = root.join("note.txt");
        fs::write(&file, "hello world").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file).unwrap();
        app.focus = Focus::Editor;
        let screen = Rect::new(0, 0, 100, 30);
        let areas = crate::ui::areas(screen, true);
        let text = crate::ui::editor_text_area(areas.editor.unwrap(), false);
        let start = text.x + 3; // one-digit line number, padding, separator
        let y = text.y;
        for (kind, column) in [
            (MouseEventKind::Down(MouseButton::Left), start),
            (MouseEventKind::Drag(MouseButton::Left), start + 5),
            (MouseEventKind::Up(MouseButton::Left), start + 5),
        ] {
            handle_mouse(
                &mut app,
                MouseEvent {
                    kind,
                    column,
                    row: y,
                    modifiers: KeyModifiers::NONE,
                },
                screen,
            )
            .unwrap();
        }
        let buffer = app.editor.buf_mut().unwrap();
        buffer.textarea.copy();
        assert_eq!(buffer.textarea.yank_text(), "hello");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelling_a_mouse_move_restores_temporarily_cut_text() {
        let root = root();
        let file = root.join("note.txt");
        fs::write(&file, "hello world").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file).unwrap();
        app.focus = Focus::Editor;
        let screen = Rect::new(0, 0, 100, 30);
        let areas = crate::ui::areas(screen, true);
        let text = crate::ui::editor_text_area(areas.editor.unwrap(), false);
        let start = text.x + 3;
        let y = text.y;
        for column in [start, start + 5] {
            let buffer = app.editor.buf_mut().unwrap();
            buffer
                .textarea
                .move_cursor(CursorMove::Jump(0, column - start));
            if column == start {
                buffer.textarea.start_selection();
            }
        }
        handle_mouse(
            &mut app,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: start + 2,
                row: y,
                modifiers: KeyModifiers::NONE,
            },
            screen,
        )
        .unwrap();
        assert_eq!(app.editor.buf().unwrap().textarea.lines(), &[" world"]);

        cancel_mouse_drag(&mut app);

        assert_eq!(app.editor.buf().unwrap().textarea.lines(), &["hello world"]);
        assert!(!app.mouse_dragging);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dragging_a_selection_moves_text_to_the_new_position() {
        let root = root();
        let file = root.join("note.txt");
        fs::write(&file, "hello world").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file).unwrap();
        app.focus = Focus::Editor;
        let screen = Rect::new(0, 0, 100, 30);
        let areas = crate::ui::areas(screen, true);
        let text = crate::ui::editor_text_area(areas.editor.unwrap(), false);
        let first_text_col = text.x + 3;
        let y = text.y;
        let events = [
            (MouseEventKind::Down(MouseButton::Left), first_text_col),
            (MouseEventKind::Drag(MouseButton::Left), first_text_col + 5),
            (MouseEventKind::Up(MouseButton::Left), first_text_col + 5),
            // Press inside "hello", then drag the cut text to the end.
            (MouseEventKind::Down(MouseButton::Left), first_text_col + 1),
            (MouseEventKind::Drag(MouseButton::Left), first_text_col + 6),
            (MouseEventKind::Up(MouseButton::Left), first_text_col + 6),
        ];
        for (kind, column) in events {
            handle_mouse(
                &mut app,
                MouseEvent {
                    kind,
                    column,
                    row: y,
                    modifiers: KeyModifiers::NONE,
                },
                screen,
            )
            .unwrap();
        }
        let buffer = app.editor.buf().unwrap();
        assert_eq!(buffer.textarea.lines(), &[" worldhello"]);
        assert!(buffer.dirty);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn editor_toolbar_save_button_saves_the_document() {
        let root = root();
        let file = root.join("save.txt");
        fs::write(&file, "text").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file.clone()).unwrap();
        let buffer = app.editor.buf_mut().unwrap();
        buffer.textarea.insert_char('x');
        buffer.update_dirty();
        let screen = Rect::new(0, 0, 100, 30);
        let areas = crate::ui::areas(screen, true);
        handle_mouse(
            &mut app,
            MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: areas.editor.unwrap().x + 1,
                row: areas.footer.y,
                modifiers: KeyModifiers::NONE,
            },
            screen,
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "xtext");
        assert!(!app.editor.buf().unwrap().dirty);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn create_filter_and_confirm_delete_flow_works() {
        let root = root();
        let mut app = App::new(root.clone()).unwrap();
        key(&mut app, KeyCode::Char('a'));
        for character in "created.txt".chars() {
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        let file = root.join("created.txt");
        assert!(file.is_file());

        key(&mut app, KeyCode::Char('/'));
        for character in "created".chars() {
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.tree.nodes.len(), 1);

        key(&mut app, KeyCode::Char('d'));
        key(&mut app, KeyCode::Char('n'));
        assert!(file.exists());
        key(&mut app, KeyCode::Char('d'));
        key(&mut app, KeyCode::Char('y'));
        assert!(!file.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replace_prompt_edits_open_document() {
        let root = root();
        let file = root.join("text.txt");
        fs::write(&file, "cat cat").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file.clone()).unwrap();
        app.focus = Focus::Editor;
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL),
        )
        .unwrap();
        for character in "cat".chars() {
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        for character in "fox".chars() {
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.buf().unwrap().textarea.lines(), &["fox fox"]);
        assert!(app.editor.has_unsaved());
        fs::remove_file(file).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replace_prompt_accepts_empty_replacement() {
        let root = root();
        let file = root.join("text.txt");
        fs::write(&file, "remove this").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file.clone()).unwrap();
        app.focus = Focus::Editor;
        handle_key(&mut app, KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE)).unwrap();
        for character in "remove ".chars() {
            key(&mut app, KeyCode::Char(character));
        }
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.buf().unwrap().textarea.lines(), &["this"]);
        fs::remove_file(file).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delete_refuses_to_remove_open_document() {
        let root = root();
        let file = root.join("open.txt");
        fs::write(&file, "keep me").unwrap();
        let mut app = App::new(root.clone()).unwrap();
        app.editor.open_file(file.clone()).unwrap();
        app.tree.cursor = app
            .tree
            .nodes
            .iter()
            .position(|node| node.path == file)
            .unwrap();
        key(&mut app, KeyCode::Char('d'));
        key(&mut app, KeyCode::Char('y'));
        assert!(file.is_file());
        assert!(app.status_msg.as_deref().unwrap().contains("close open"));
        fs::remove_dir_all(root).unwrap();
    }
}
