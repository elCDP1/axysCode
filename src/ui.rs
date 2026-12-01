use crate::app::{App, AppMode, Focus, PendingAction, PromptKind};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Widget},
    Frame,
};

#[derive(Clone, Copy, Debug)]
pub struct Areas {
    pub header: Rect,
    pub footer: Rect,
    pub tree: Rect,
    pub editor: Option<Rect>,
}

pub fn areas(area: Rect, editor_open: bool) -> Areas {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(2),
        ])
        .split(area);
    let panels = if editor_open && rows[1].width >= 60 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(45),
                Constraint::Length(1),
                Constraint::Percentage(55),
            ])
            .split(rows[1])
    } else if editor_open {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
            .split(rows[1])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(rows[1])
    };
    Areas {
        header: rows[0],
        footer: rows[2],
        tree: panels[0],
        editor: if editor_open {
            Some(if panels.len() == 3 {
                panels[2]
            } else {
                panels[1]
            })
        } else {
            None
        },
    }
}

pub fn editor_text_area(editor_area: Rect, search_active: bool) -> Rect {
    let inner = Block::default().borders(Borders::ALL).inner(editor_area);
    if search_active && inner.height > 1 {
        Rect {
            height: inner.height - 1,
            ..inner
        }
    } else {
        inner
    }
}

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let areas = areas(area, app.editor.is_open());
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!(" axysCode v{} ", env!("CARGO_PKG_VERSION")),
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  Navega · edita · guarda",
                Style::default().fg(Color::Gray),
            ),
        ]))
        .style(Style::default().bg(Color::Rgb(22, 27, 38))),
        areas.header,
    );

    render_tree(frame, app, areas.tree);
    if let Some(editor_area) = areas.editor {
        render_editor(frame, app, editor_area);
    }
    render_tree_footer(frame, app, areas.tree, areas.footer);
    if let Some(editor_area) = areas.editor {
        render_editor_footer(frame, app, editor_area, areas.footer);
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
    frame.render_widget(block, area);

    if app.mode == AppMode::Search {
        let text_area = editor_text_area(area, true);
        frame.render_widget(&buf.textarea, text_area);
        let search_bar = Paragraph::new(format!(" 🔍 {}▌", app.editor.search_query)).style(
            Style::default()
                .bg(Color::Rgb(30, 30, 45))
                .fg(Color::Yellow),
        );
        frame.render_widget(
            search_bar,
            Rect {
                y: text_area.y + text_area.height,
                height: 1,
                ..text_area
            },
        );
    } else {
        frame.render_widget(&buf.textarea, editor_text_area(area, false));
    }
}

// ─── Status bars ─────────────────────────────────────────────────────────────

/// "?: Help" bar below the tree panel. In split view it only occupies the
/// tree's column; on its own it spans the full width.
fn render_tree_footer(frame: &mut Frame, app: &App, tree_area: Rect, footer: Rect) {
    let message = app
        .status_msg
        .as_deref()
        .unwrap_or("↑↓ Mover   Enter Abrir   ←/Backspace Atrás");
    let text = vec![
        Line::from("Ctrl+Tab Navegador/Editor   ? Ayuda"),
        Line::from(message),
    ];
    frame.render_widget(
        Paragraph::new(text).style(Style::default().bg(Color::Rgb(30, 30, 40)).fg(
            if app.focus == Focus::Tree {
                Color::Cyan
            } else {
                Color::DarkGray
            },
        )),
        Rect {
            width: tree_area.width,
            x: tree_area.x,
            ..footer
        },
    );
}

fn render_editor_footer(frame: &mut Frame, app: &App, editor_area: Rect, footer: Rect) {
    let Some(buf) = app.editor.buf() else {
        return;
    };
    let (row, col) = buf.textarea.cursor();
    let second = app.status_msg.clone().unwrap_or_else(|| {
        format!(
            "Línea {} · Col. {}   Ctrl+Tab Navegador   ? Más funciones",
            row + 1,
            col + 1
        )
    });
    let bar = Paragraph::new(vec![
        Line::from(vec![
            Span::styled(
                " Guardar ^S ",
                Style::default().fg(Color::Black).bg(Color::Cyan),
            ),
            Span::styled(
                " Copiar ^C ",
                Style::default().fg(Color::White).bg(Color::Rgb(50, 58, 72)),
            ),
            Span::styled(
                " Cortar ^X ",
                Style::default().fg(Color::White).bg(Color::Rgb(50, 58, 72)),
            ),
            Span::styled(
                " Pegar ^V ",
                Style::default().fg(Color::White).bg(Color::Rgb(50, 58, 72)),
            ),
        ]),
        Line::from(vec![
            Span::styled(
                " Deshacer ^Z ",
                Style::default().fg(Color::White).bg(Color::Rgb(38, 44, 58)),
            ),
            Span::styled(
                " Rehacer ^Y ",
                Style::default().fg(Color::White).bg(Color::Rgb(38, 44, 58)),
            ),
            Span::styled(
                " Buscar ^F ",
                Style::default().fg(Color::White).bg(Color::Rgb(38, 44, 58)),
            ),
            Span::styled(format!(" {second}"), Style::default().fg(Color::Gray)),
        ]),
    ])
    .style(Style::default().bg(Color::Rgb(30, 30, 40)));
    frame.render_widget(
        bar,
        Rect {
            x: editor_area.x,
            y: footer.y,
            width: editor_area.width,
            height: footer.height,
        },
    );
}

// ─── Help popup ──────────────────────────────────────────────────────────────

fn render_help_popup(frame: &mut Frame, area: Rect) {
    let width: u16 = 78;
    let height: u16 = 25;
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
            "Archivos",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  ↑/↓ mover · Enter abrir/expandir · → entrar · ←/Backspace volver"),
        Line::from("  h ocultos · / filtrar · f buscar nombres · s ordenar · R actualizar"),
        Line::from("  a/A crear archivo/carpeta · r renombrar · c copiar · m mover · d borrar"),
        Line::from("  i información · doble clic abrir · Ctrl+Tab cambiar panel"),
        Line::from(""),
        Line::from(Span::styled(
            "Edición",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  Flechas mover · Mayús+flechas seleccionar · ratón clic y arrastrar"),
        Line::from("  Ctrl+A todo · Ctrl+C/X/V copiar/cortar/pegar · Ctrl+Z/Y deshacer/rehacer"),
        Line::from("  Ctrl+S guardar · Ctrl+F buscar · Ctrl+H reemplazar texto"),
        Line::from("  Ctrl+←/→ saltar palabra · Ctrl+Backspace borrar palabra · Ctrl+W cerrar"),
        Line::from(""),
        Line::from(Span::styled(
            "Pulsa una tecla para cerrar · Escape en el editor sale de axysCode",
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
        .title(" Información ")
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
        PendingAction::Quit => ("Guardar y salir", "Descartar y salir"),
        PendingAction::CloseEditor => ("Guardar y cerrar", "Descartar y cerrar"),
        PendingAction::OpenFile(_) => ("Guardar y abrir", "Descartar y abrir"),
    };

    let block = Block::default()
        .title(" Cambios sin guardar ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);

    let msg = Paragraph::new(vec![
        Line::from(Span::styled(
            "¿Quieres guardar los cambios antes de continuar?",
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
            Span::raw("Cancelar"),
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
        PromptKind::CreateFile => " Crear archivo ",
        PromptKind::CreateDirectory => " Crear carpeta ",
        PromptKind::Rename(_) => " Cambiar nombre ",
        PromptKind::Copy(_) => " Copiar a ruta ",
        PromptKind::Move(_) => " Mover a carpeta ",
        PromptKind::Filter => " Filtrar carpeta ",
        PromptKind::FindFiles => " Buscar nombre en carpetas ",
        PromptKind::ReplaceFind => " Texto que quieres reemplazar ",
        PromptKind::ReplaceWith => " Reemplazar por ",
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
        .title(" Confirmar borrado ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Red));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let text = Paragraph::new(vec![
        Line::from(format!("¿Borrar {}?", path.display())),
        Line::from("[Y] Borrar    [N] Cancelar"),
    ]);
    frame.render_widget(text, inner);
}
