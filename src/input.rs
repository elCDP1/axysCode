use crate::{
    app::{App, AppMode, Focus, PendingAction, PromptKind},
    editor::Buffer,
    fs_ops,
};
use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tui_textarea::{CursorMove, Input, Key};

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
        KeyCode::Char('y') | KeyCode::Char('Y') => match if action == PendingAction::Quit {
            app.editor.save_all()
        } else {
            app.editor.save_current()
        } {
            Ok(()) => apply_pending_action(app, action),
            Err(e) => {
                app.mode = AppMode::Normal;
                app.status_msg = Some(format!("Could not save: {e}"));
                Ok(false)
            }
        },
        KeyCode::Char('n') | KeyCode::Char('N') => {
            if matches!(action, PendingAction::OpenFile(_)) {
                app.editor.close_active();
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
            app.editor.close_active();
            if !app.editor.is_open() {
                app.focus = Focus::Tree;
            }
            Ok(false)
        }
        PendingAction::OpenFile(path) => {
            match app.editor.open_file(path) {
                Ok(()) => app.focus = Focus::Editor,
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
                        app.editor.select_path(&path);
                        app.focus = Focus::Editor;
                    } else {
                        match Buffer::open(path.clone()) {
                            Ok(buffer) if app.editor.active_has_unsaved() => {
                                drop(buffer);
                                app.mode = AppMode::ConfirmDiscard(PendingAction::OpenFile(path));
                            }
                            Ok(buffer) => {
                                app.editor.add_buffer(buffer);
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
                app.focus = Focus::Editor;
            } else {
                app.status_msg = Some("No document open".to_string());
            }
        }
        (KeyModifiers::NONE, KeyCode::F(6)) => {
            if app.editor.is_open() {
                app.focus = Focus::Editor;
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
            app.focus = Focus::Tree;
        }
        (KeyModifiers::NONE, KeyCode::F(6)) => {
            app.focus = Focus::Tree;
        }

        (KeyModifiers::CONTROL, KeyCode::Char('w')) => {
            if app.editor.active_has_unsaved() {
                app.mode = AppMode::ConfirmDiscard(PendingAction::CloseEditor);
            } else {
                app.editor.close_active();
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

        (KeyModifiers::NONE, KeyCode::Char('[')) => app.editor.cycle_buffer(false),
        (KeyModifiers::NONE, KeyCode::Char(']')) => app.editor.cycle_buffer(true),

        (KeyModifiers::CONTROL, KeyCode::Char('z')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.undo();
            }
        }
        (KeyModifiers::CONTROL, KeyCode::Char('y')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.redo();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('c')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.copy();
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('x')) => {
            if let Some(buf) = app.editor.buf_mut() {
                buf.textarea.copy();
                let modified = buf.textarea.input(Input {
                    key: Key::Delete,
                    ctrl: false,
                    alt: false,
                    shift: false,
                });
                buf.dirty |= modified;
            }
        }

        (KeyModifiers::CONTROL, KeyCode::Char('v')) => {
            if let Some(buf) = app.editor.buf_mut() {
                let modified = buf.textarea.paste();
                if modified {
                    buf.dirty = true;
                }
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
                    buf.dirty = true;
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
    use crossterm::event::KeyEvent;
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
