use crate::{editor::Editor, input, tree::FileTree, ui};
use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::{backend::Backend, layout::Rect, Terminal};
use std::{path::PathBuf, time::Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Focus {
    Tree,
    Editor,
}

/// An action postponed because it would discard unsaved changes.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingAction {
    Quit,
    CloseEditor,
    OpenFile(PathBuf),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppMode {
    Normal,
    Search,
    Help,
    Prompt(PromptKind),
    ConfirmDelete(PathBuf),
    Info(crate::fs_ops::FileInfo),
    ConfirmDiscard(PendingAction),
}

#[derive(Debug, Clone, PartialEq)]
pub enum PromptKind {
    CreateFile,
    CreateDirectory,
    Rename(PathBuf),
    Copy(PathBuf),
    Move(PathBuf),
    Filter,
    FindFiles,
    ReplaceFind,
    ReplaceWith,
}

pub struct App {
    pub tree: FileTree,
    pub editor: Editor,
    pub focus: Focus,
    pub mode: AppMode,
    /// Temporary status message (bottom bar)
    pub status_msg: Option<String>,
    pub prompt: String,
    pub replace_query: String,
    pub mouse_dragging: bool,
    pub mouse_drag_text: Option<(String, usize, usize)>,
    pub editor_viewport: (usize, usize),
    pub last_tree_click: Option<(u16, u16, Instant)>,
}

impl App {
    pub fn new(root: PathBuf) -> Result<Self> {
        Ok(Self {
            tree: FileTree::new(root, false)?,
            editor: Editor::new(),
            focus: Focus::Tree,
            mode: AppMode::Normal,
            status_msg: None,
            prompt: String::new(),
            replace_query: String::new(),
            mouse_dragging: false,
            mouse_drag_text: None,
            editor_viewport: (0, 0),
            last_tree_click: None,
        })
    }

    pub fn run<B: Backend>(&mut self, terminal: &mut Terminal<B>) -> Result<()> {
        loop {
            terminal.draw(|frame| ui::render(frame, self))?;

            match event::read()? {
                Event::Key(key) => {
                    // Ignore Release events (only process Press and Repeat)
                    if key.kind == KeyEventKind::Release {
                        continue;
                    }
                    let quit = input::handle_key(self, key)?;
                    if !matches!(self.mode, AppMode::Normal | AppMode::Search) {
                        input::cancel_mouse_drag(self);
                    }
                    let size = terminal.size()?;
                    input::sync_viewport_for_screen(self, Rect::new(0, 0, size.width, size.height));
                    if quit {
                        break;
                    }
                }
                Event::Mouse(mouse) => {
                    let size = terminal.size()?;
                    input::handle_mouse(self, mouse, Rect::new(0, 0, size.width, size.height))?;
                }
                Event::Resize(_, _) => {
                    let size = terminal.size()?;
                    input::sync_viewport_for_screen(self, Rect::new(0, 0, size.width, size.height));
                }
                _ => {}
            }
        }
        Ok(())
    }
}
