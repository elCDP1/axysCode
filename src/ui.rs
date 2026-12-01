use crate::app::{App, AppMode, Focus, PendingAction, PromptKind};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Widget},
    Frame,
};

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // Top area: content. Bottom area: per-panel status bar (Help for the
    // tree, Ln/Col for the editor) or a global status message.
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(area);
    let body = root[0];
    let status = root[1];

    // Panels: tree (with a gap in the middle when the editor is open).
    let panels = if app.editor.is_open() {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Length(2), // central gap, like a Hyprland gap
                Constraint::Percentage(50),
            ])
            .split(body)
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(body)
    };

    let tree_area = panels[0];
    render_tree(frame, app, tree_area);

    if let Some(editor_area) = panels.get(2) {
        render_editor(frame, app, *editor_area);
    }

    // Status bars below each panel.
    if let Some(msg) = &app.status_msg {
        let bar = Paragraph::new(format!(" {}", msg))
            .style(Style::default().bg(Color::Rgb(30, 30, 40)).fg(Color::Gray));
        frame.render_widget(bar, status);
    } else {
        render_help_bar(frame, tree_area);
        if let Some(editor_area) = panels.get(2) {
            render_cursor_bar(frame, app, *editor_area);
        }
    }

    if let AppMode::ConfirmDiscard(action) = &app.mode {
        render_confirm_dialog(frame, area, action);
    }
    if let AppMode::ConfirmDelete(path) = &app.mode {
        render_delete_dialog(frame, area, path);
    }
    if let AppMode::Prompt(kind) = &app.mode {
        render_prompt(frame, area, app, kind);
    }
    if let AppMode::Info(info) = &app.mode {
        render_file_info(frame, area, info);
    }
    if app.mode == AppMode::Help {
        render_help_popup(frame, area);
    }
}

// ─── Panel: tree ─────────────────────────────────────────────────────────────

fn render_tree(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Tree;

    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let location_label = if let Some(query) = &app.tree.search_query {
        format!("Search: {query}")
    } else if !app.tree.filter.is_empty() {
        format!("{} [filter: {}]", app.tree.root.display(), app.tree.filter)
    } else {
        app.tree.root.display().to_string()
    };
    let title = format!(" {} {} ", if focused { "▌" } else { " " }, location_label);

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let selected_style = if focused {
        Style::default()
            .bg(Color::Blue)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(Color::DarkGray).fg(Color::Gray)
    };

    let items: Vec<ListItem> = app
        .tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let text = node.display();
            let style = if i == app.tree.cursor {
                selected_style
            } else if node.is_dir {
                Style::default().fg(Color::Cyan)
            } else {
                Style::default().fg(Color::White)
            };
            ListItem::new(text).style(style)
        })
        .collect();

    let list = List::new(items);
    let mut state = ListState::default();
    state.select(if app.tree.nodes.is_empty() {
        None
    } else {
        Some(app.tree.cursor)
    });

    frame.render_stateful_widget(list, inner, &mut state);
}

// ─── Panel: editor ───────────────────────────────────────────────────────────

fn render_editor(frame: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Editor;

    let border_style = if focused {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let Some(buf) = app.editor.buf() else {
        let block = Block::default()
            .title(" Editor ")
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(border_style);
        frame.render_widget(block, area);
        return;
    };

    let dirty_mark = if buf.dirty { " ●" } else { "" };
    let title = format!(
        " {} {}{} ",
        if focused { "▌" } else { " " },
        buf.file_name(),
        dirty_mark
    );

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let editor_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);
    let tabs = app
        .editor
        .buffers
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let dirty = if tab.dirty { " ●" } else { "" };
            let style = if index == app.editor.active {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            };
            Span::styled(format!(" {}{} ", tab.file_name(), dirty), style)
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(Line::from(tabs)), editor_layout[0]);

    if app.mode == AppMode::Search {
        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Length(1)])
            .split(editor_layout[1]);

        frame.render_widget(&buf.textarea, layout[0]);

        let search_bar = Paragraph::new(format!(" 🔍 {}▌", app.editor.search_query)).style(
            Style::default()
                .bg(Color::Rgb(30, 30, 45))
                .fg(Color::Yellow),
        );
        frame.render_widget(search_bar, layout[1]);
    } else {
        frame.render_widget(&buf.textarea, editor_layout[1]);
    }
}

// ─── Status bars ─────────────────────────────────────────────────────────────

/// "?: Help" bar below the tree panel. In split view it only occupies the
/// tree's column; on its own it spans the full width.
fn render_help_bar(frame: &mut Frame, tree_area: Rect) {
    let text_width = tree_area.width.saturating_sub(1) as usize;
    let text = format!(
        "{:<width$}",
        "?: Help  a: New  d: Delete  /: Filter  s: Sort",
        width = text_width
    );
    let bar =
        Paragraph::new(text).style(Style::default().bg(Color::Rgb(30, 30, 40)).fg(Color::Cyan));
    frame.render_widget(
        bar,
        Rect {
            x: tree_area.x,
            y: tree_area.y + tree_area.height,
            width: tree_area.width,
            height: 1,
        },
    );
}

/// "Ln X  Col Y" bar below the editor panel.
fn render_cursor_bar(frame: &mut Frame, app: &App, editor_area: Rect) {
    let Some(buf) = app.editor.buf() else {
        return;
    };
    let (row, col) = buf.textarea.cursor();
    let text_width = editor_area.width.saturating_sub(1) as usize;
    let text = format!(
        "{:<width$}",
        format!("Ln {}  Col {}", row + 1, col + 1),
        width = text_width
    );
    let bar =
        Paragraph::new(text).style(Style::default().bg(Color::Rgb(30, 30, 40)).fg(Color::Gray));
    frame.render_widget(
        bar,
        Rect {
            x: editor_area.x,
            y: editor_area.y + editor_area.height,
            width: editor_area.width,
            height: 1,
        },
    );
}

// ─── Help popup ──────────────────────────────────────────────────────────────

fn render_help_popup(frame: &mut Frame, area: Rect) {
    let width: u16 = 72;
    let height: u16 = 24;
    let dialog = Rect {
        x: area.width.saturating_sub(width) / 2,
        y: area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    };

    frame.render_widget(Clear, dialog);

    let block = Block::default()
        .title(" Help ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(dialog);
    block.render(dialog, frame.buffer_mut());

    let text: Vec<Line> = vec![
        Line::from(Span::styled(
            "Tree",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  ↑/↓ move; Enter expand/collapse; →/Backspace enter/parent"),
        Line::from("  h hidden; / filter here; f search tree; s sort; R refresh"),
        Line::from("  a/A create file/dir; r rename; c copy; m move; d delete"),
        Line::from("  i               Show selected entry information"),
        Line::from("  F6/Ctrl+Tab focus editor; q/Esc quit"),
        Line::from(""),
        Line::from(Span::styled(
            "Editor",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  Arrows move; Shift+arrows select; Home/End line ends"),
        Line::from("  Ctrl+C/X/V copy/cut/paste; Ctrl+Z/Y undo/redo"),
        Line::from("  Ctrl+S save; Ctrl+F search; F4/Ctrl+H replace literal"),
        Line::from("  F6/Ctrl+Tab tree; [/] tabs; Ctrl+W close; Esc quit"),
        Line::from(""),
        Line::from(Span::styled(
            "Press any key to close",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    let help = Paragraph::new(text).style(Style::default().fg(Color::White));
    frame.render_widget(help, inner);
}

fn render_file_info(frame: &mut Frame, area: Rect, info: &crate::fs_ops::FileInfo) {
    let width = 72.min(area.width);
    let height = 10.min(area.height);
    let dialog = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, dialog);
    let block = Block::default()
        .title(" Entry information ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let modified = info
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| format!("{} seconds since Unix epoch", duration.as_secs()))
        .unwrap_or_else(|| "unavailable".to_owned());
    let mut lines = vec![
        Line::from(format!("Path: {}", info.path.display())),
        Line::from(format!("Type: {}   Size: {} bytes", info.kind, info.size)),
        Line::from(format!(
            "Writable: {}   Modified: {modified}",
            info.permissions
        )),
    ];
    if let Some(count) = info.child_count {
        lines.push(Line::from(format!("Immediate entries: {count}")));
    }
    if let Some(size) = info.recursive_size {
        lines.push(Line::from(format!("Recursive file size: {size} bytes")));
    }
    if let Some(target) = &info.symlink_target {
        lines.push(Line::from(format!("Link target: {}", target.display())));
    }
    lines.push(Line::from("Press any key to close"));
    frame.render_widget(Paragraph::new(lines), inner);
}

// ─── Confirm dialog (save / don't save / cancel) ────────────────────────────

fn render_confirm_dialog(frame: &mut Frame, area: Rect, action: &PendingAction) {
    let width: u16 = 64;
    let height: u16 = 6;
    let dialog = Rect {
        x: area.width.saturating_sub(width) / 2,
        y: area.height.saturating_sub(height) / 2,
        width: width.min(area.width),
        height: height.min(area.height),
    };

    frame.render_widget(Clear, dialog);

    let (confirm_label, discard_label) = match action {
        PendingAction::Quit => ("Save and quit", "Discard changes and quit"),
        PendingAction::CloseEditor => ("Save and close", "Discard changes and close"),
        PendingAction::OpenFile(_) => ("Save and open another", "Discard changes and open"),
    };

    let block = Block::default()
        .title(" Unsaved changes ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);

    let msg = Paragraph::new(vec![
        Line::from(Span::styled(
            "Do you want to save your changes before continuing?",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "[Y] ",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("{}   ", confirm_label)),
            Span::styled(
                "[N] ",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("{}   ", discard_label)),
            Span::styled(
                "[C] ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("Cancel"),
        ]),
    ]);
    frame.render_widget(msg, inner);
}

fn render_prompt(frame: &mut Frame, area: Rect, app: &App, kind: &PromptKind) {
    let width = 72.min(area.width);
    let height = 5.min(area.height);
    let dialog = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, dialog);
    let title = match kind {
        PromptKind::CreateFile => " Create file ",
        PromptKind::CreateDirectory => " Create directory ",
        PromptKind::Rename(_) => " Rename (new name) ",
        PromptKind::Copy(_) => " Copy to path ",
        PromptKind::Move(_) => " Move to directory ",
        PromptKind::Filter => " Filter current directory ",
        PromptKind::FindFiles => " Find name in directory tree ",
        PromptKind::ReplaceFind => " Find text to replace ",
        PromptKind::ReplaceWith => " Replace with ",
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let text = Paragraph::new(format!("{}▌", app.prompt)).style(Style::default().fg(Color::White));
    frame.render_widget(text, inner);
}

fn render_delete_dialog(frame: &mut Frame, area: Rect, path: &std::path::Path) {
    let width = 72.min(area.width);
    let height = 6.min(area.height);
    let dialog = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, dialog);
    let block = Block::default()
        .title(" Confirm deletion ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let text = Paragraph::new(vec![
        Line::from(format!("Delete {}?", path.display())),
        Line::from("[Y] Delete    [N] Cancel"),
    ]);
    frame.render_widget(text, inner);
}
