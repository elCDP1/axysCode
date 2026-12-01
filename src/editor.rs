use anyhow::{Context, Result};
use ratatui::style::{Color, Modifier, Style};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tui_textarea::TextArea;

const MAX_EDITABLE_SIZE: u64 = 2 * 1024 * 1024;
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The open document with its editing state.
pub struct Buffer {
    pub path: PathBuf,
    write_path: PathBuf,
    pub textarea: TextArea<'static>,
    pub dirty: bool,
    line_ending: String,
    saved_content: Vec<u8>,
}

impl Buffer {
    pub fn open(path: PathBuf) -> Result<Self> {
        // Resolve symlinks so an atomic rename replaces the target file,
        // rather than replacing the symlink itself.
        let write_path = fs::canonicalize(&path)
            .with_context(|| format!("could not resolve {}", path.display()))?;
        let metadata =
            fs::metadata(&path).with_context(|| format!("could not inspect {}", path.display()))?;
        if metadata.len() > MAX_EDITABLE_SIZE {
            anyhow::bail!("file is larger than 2 MiB; opening it could use too much memory");
        }
        let bytes =
            read_limited(&path).with_context(|| format!("could not read {}", path.display()))?;
        if bytes.contains(&0) {
            anyhow::bail!("file contains binary data and cannot be edited as text");
        }
        let saved_content = bytes.clone();
        let content = String::from_utf8(bytes)
            .with_context(|| format!("{} is not valid UTF-8", path.display()))?;
        let line_ending = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        // `split` keeps the final empty segment, so an existing final newline
        // remains editable as a real line in the buffer.
        let lines: Vec<String> = content
            .split('\n')
            .map(|line| {
                if line_ending == "\r\n" {
                    line.strip_suffix('\r').unwrap_or(line).to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect();

        let mut textarea = TextArea::new(lines);
        textarea.set_cursor_style(
            Style::default()
                .bg(Color::White)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        );
        textarea.set_cursor_line_style(Style::default().bg(Color::Rgb(40, 40, 55)));
        textarea.set_search_style(Style::default().bg(Color::Yellow).fg(Color::Black));
        textarea.set_line_number_style(Style::default().fg(Color::DarkGray));

        Ok(Self {
            path,
            write_path,
            textarea,
            dirty: false,
            line_ending: line_ending.to_owned(),
            saved_content,
        })
    }

    pub fn save(&mut self) -> Result<()> {
        let content = self.textarea.lines().join(&self.line_ending);
        let metadata = fs::metadata(&self.write_path)
            .with_context(|| format!("could not verify {} before saving", self.path.display()))?;
        if metadata.len() > MAX_EDITABLE_SIZE || metadata.len() != self.saved_content.len() as u64 {
            anyhow::bail!("file changed on disk since it was opened; reload it before saving");
        }
        let on_disk = read_limited(&self.write_path)
            .with_context(|| format!("could not verify {} before saving", self.path.display()))?;
        if on_disk != self.saved_content {
            anyhow::bail!("file changed on disk since it was opened; reload it before saving");
        }
        atomic_write(&self.write_path, content.as_bytes())?;
        self.saved_content = content.into_bytes();
        self.dirty = false;
        Ok(())
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
}

fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_EDITABLE_SIZE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_EDITABLE_SIZE {
        anyhow::bail!("file is larger than 2 MiB");
    }
    Ok(bytes)
}

/// Writes beside the destination and renames only after the full write
/// succeeds, avoiding direct truncation of the user's document.
fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name().context("destination has no file name")?;
    let permissions = fs::metadata(path)
        .with_context(|| format!("could not inspect {} before saving", path.display()))?
        .permissions();
    let mut reserved = None;

    for _ in 0..32 {
        let sequence = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut temporary_name = name.to_os_string();
        temporary_name.push(format!(".axyscode-{}-{sequence}.tmp", std::process::id()));
        let temporary_path = parent.join(temporary_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
        {
            Ok(file) => {
                reserved = Some((temporary_path, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("could not create temporary save file"),
        }
    }

    let (temporary_path, mut file) = reserved.context("could not reserve a temporary save file")?;
    let result = (|| -> Result<()> {
        file.set_permissions(permissions)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary_path, path)
            .with_context(|| format!("could not replace {}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary_path);
    }
    result
}

/// Only one document is allowed open at a time: opening a new one replaces
/// the previous. The caller (input.rs) decides whether it needs to confirm
/// unsaved changes before invoking `open_file`/`close`.
pub struct Editor {
    pub buffers: Vec<Buffer>,
    pub active: usize,
    /// Active search query (empty = no search)
    pub search_query: String,
}

impl Editor {
    pub fn new() -> Self {
        Self {
            buffers: Vec::new(),
            active: 0,
            search_query: String::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        !self.buffers.is_empty()
    }

    pub fn has_unsaved(&self) -> bool {
        self.buffers.iter().any(|buffer| buffer.dirty)
    }

    pub fn active_has_unsaved(&self) -> bool {
        self.buf().is_some_and(|buffer| buffer.dirty)
    }

    pub fn is_open_path(&self, path: &Path) -> bool {
        self.buffers.iter().any(|buffer| same_file(buffer, path))
    }

    pub fn open_file(&mut self, path: PathBuf) -> Result<()> {
        if let Some(index) = self
            .buffers
            .iter()
            .position(|buffer| same_file(buffer, &path))
        {
            self.active = index;
            self.search_query.clear();
            return Ok(());
        }
        let buffer = Buffer::open(path)?;
        self.add_buffer(buffer);
        Ok(())
    }

    pub fn add_buffer(&mut self, buffer: Buffer) {
        if let Some(index) = self
            .buffers
            .iter()
            .position(|open| open.write_path == buffer.write_path)
        {
            self.active = index;
        } else {
            self.buffers.push(buffer);
            self.active = self.buffers.len() - 1;
        }
        self.search_query.clear();
    }

    pub fn close_active(&mut self) {
        if !self.buffers.is_empty() {
            self.buffers.remove(self.active);
            self.active = self.active.min(self.buffers.len().saturating_sub(1));
        }
        self.search_query.clear();
    }

    pub fn select_path(&mut self, path: &Path) -> bool {
        if let Some(index) = self
            .buffers
            .iter()
            .position(|buffer| same_file(buffer, path))
        {
            self.active = index;
            self.search_query.clear();
            true
        } else {
            false
        }
    }

    pub fn cycle_buffer(&mut self, forward: bool) {
        if self.buffers.len() < 2 {
            return;
        }
        if forward {
            self.active = (self.active + 1) % self.buffers.len();
        } else {
            self.active = (self.active + self.buffers.len() - 1) % self.buffers.len();
        }
        self.search_query.clear();
    }

    pub fn buf(&self) -> Option<&Buffer> {
        self.buffers.get(self.active)
    }

    pub fn buf_mut(&mut self) -> Option<&mut Buffer> {
        self.buffers.get_mut(self.active)
    }

    pub fn save_current(&mut self) -> Result<()> {
        if let Some(buffer) = self.buf_mut() {
            buffer.save()?;
        }
        Ok(())
    }

    pub fn save_all(&mut self) -> Result<()> {
        for buffer in &mut self.buffers {
            buffer.save()?;
        }
        Ok(())
    }

    pub fn has_open_under(&self, path: &Path) -> bool {
        self.buffers
            .iter()
            .any(|buffer| buffer.path.starts_with(path))
    }

    pub fn relocate_paths(&mut self, source: &Path, destination: &Path) -> Result<()> {
        for buffer in &mut self.buffers {
            if let Ok(relative) = buffer.path.strip_prefix(source) {
                let new_path = if relative.as_os_str().is_empty() {
                    destination.to_path_buf()
                } else {
                    destination.join(relative)
                };
                buffer.write_path = fs::canonicalize(&new_path).with_context(|| {
                    format!("could not resolve {} after move", new_path.display())
                })?;
                buffer.path = new_path;
            }
        }
        Ok(())
    }

    pub fn replace_all_literal(&mut self, query: &str, replacement: &str) -> usize {
        if query.is_empty() {
            return 0;
        }
        let Some(buffer) = self.buf_mut() else {
            return 0;
        };
        let original = buffer.textarea.lines().join("\n");
        let count = original.matches(query).count();
        if count == 0 {
            return 0;
        }
        let replaced = original.replace(query, replacement);
        buffer.textarea.select_all();
        buffer.textarea.insert_str(replaced);
        buffer.dirty = true;
        count
    }
}

fn same_file(buffer: &Buffer, path: &Path) -> bool {
    buffer.path == path
        || fs::canonicalize(path).is_ok_and(|canonical| canonical == buffer.write_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};
    use tui_textarea::{CursorMove, Input, Key};

    fn test_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("axyscode-{label}-{}-{nonce}", std::process::id()))
    }

    #[test]
    fn save_preserves_crlf_and_trailing_newline() {
        let path = test_path("crlf");
        fs::write(&path, b"first\r\nsecond\r\n").unwrap();
        let mut buffer = Buffer::open(path.clone()).unwrap();
        buffer.dirty = true;
        buffer.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first\r\nsecond\r\n");
        assert!(!buffer.dirty);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_preserves_missing_trailing_newline() {
        let path = test_path("no-final-newline");
        fs::write(&path, b"one\ntwo").unwrap();
        let mut buffer = Buffer::open(path.clone()).unwrap();
        buffer.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one\ntwo");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn lone_carriage_return_is_preserved_in_lf_document() {
        let path = test_path("lone-cr");
        fs::write(&path, b"one\r").unwrap();
        let mut buffer = Buffer::open(path.clone()).unwrap();
        buffer.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one\r");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn final_newline_can_be_removed_and_added() {
        let with_newline = test_path("remove-final-newline");
        fs::write(&with_newline, b"one\n").unwrap();
        let mut buffer = Buffer::open(with_newline.clone()).unwrap();
        buffer.textarea.move_cursor(CursorMove::Down);
        buffer.textarea.input(Input {
            key: Key::Backspace,
            ctrl: false,
            alt: false,
            shift: false,
        });
        buffer.save().unwrap();
        assert_eq!(fs::read(&with_newline).unwrap(), b"one");
        fs::remove_file(with_newline).unwrap();

        let without_newline = test_path("add-final-newline");
        fs::write(&without_newline, b"one").unwrap();
        let mut buffer = Buffer::open(without_newline.clone()).unwrap();
        buffer.textarea.move_cursor(CursorMove::End);
        buffer.textarea.input(Input {
            key: Key::Enter,
            ctrl: false,
            alt: false,
            shift: false,
        });
        buffer.save().unwrap();
        assert_eq!(fs::read(&without_newline).unwrap(), b"one\n");
        fs::remove_file(without_newline).unwrap();
    }

    #[test]
    fn refuses_binary_and_oversized_files() {
        let binary = test_path("binary");
        fs::write(&binary, b"text\0data").unwrap();
        assert!(Buffer::open(binary.clone()).is_err());
        fs::remove_file(binary).unwrap();

        let large = test_path("large");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&large)
            .unwrap();
        file.set_len(MAX_EDITABLE_SIZE + 1).unwrap();
        drop(file);
        assert!(Buffer::open(large.clone()).is_err());
        fs::remove_file(large).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_symlink_keeps_link_and_updates_target() {
        use std::os::unix::fs::symlink;

        let target = test_path("symlink-target");
        let link = test_path("symlink");
        fs::write(&target, b"target").unwrap();
        symlink(&target, &link).unwrap();
        let mut buffer = Buffer::open(link.clone()).unwrap();
        buffer.textarea.input(Input {
            key: Key::Char('X'),
            ctrl: false,
            alt: false,
            shift: false,
        });
        buffer.save().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"Xtarget");
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        fs::remove_file(link).unwrap();
        fs::remove_file(target).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn opening_symlink_and_target_does_not_duplicate_document() {
        use std::os::unix::fs::symlink;

        let target = test_path("dedupe-target");
        let link = test_path("dedupe-link");
        fs::write(&target, "same file").unwrap();
        symlink(&target, &link).unwrap();
        let mut editor = Editor::new();
        editor.open_file(target.clone()).unwrap();
        editor.open_file(link.clone()).unwrap();
        assert_eq!(editor.buffers.len(), 1);
        fs::remove_file(link).unwrap();
        fs::remove_file(target).unwrap();
    }

    #[test]
    fn editor_keeps_multiple_documents_and_cycles_tabs() {
        let first = test_path("first-tab");
        let second = test_path("second-tab");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        let mut editor = Editor::new();
        editor.open_file(first.clone()).unwrap();
        editor.open_file(second.clone()).unwrap();
        assert_eq!(editor.active, 1);
        assert_eq!(editor.buffers.len(), 2);
        editor.cycle_buffer(false);
        assert_eq!(editor.buf().unwrap().path, first);
        editor.close_active();
        assert_eq!(editor.buf().unwrap().path, second);
        assert_eq!(editor.active, 0);
        assert_eq!(editor.buffers.len(), 1);
        fs::remove_file(first).unwrap();
        fs::remove_file(second).unwrap();
    }

    #[test]
    fn literal_replace_updates_active_buffer_and_dirty_flag() {
        let path = test_path("replace");
        fs::write(&path, "cat cat\ndog").unwrap();
        let mut editor = Editor::new();
        editor.open_file(path.clone()).unwrap();
        assert_eq!(editor.replace_all_literal("cat", "fox"), 2);
        assert_eq!(editor.buf().unwrap().textarea.lines(), &["fox fox", "dog"]);
        assert!(editor.has_unsaved());
        assert_eq!(editor.replace_all_literal("", "x"), 0);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_refuses_to_overwrite_external_changes() {
        let path = test_path("external-change");
        fs::write(&path, "original").unwrap();
        let mut buffer = Buffer::open(path.clone()).unwrap();
        buffer.textarea.insert_str("local");
        buffer.dirty = true;
        fs::write(&path, "external").unwrap();
        assert!(buffer.save().is_err());
        assert!(buffer.dirty);
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn document_path_tracks_directory_rename() {
        let parent = test_path("relocate-parent");
        let old_dir = parent.join("old");
        let new_dir = parent.join("new");
        fs::create_dir_all(&old_dir).unwrap();
        let old_file = old_dir.join("note.txt");
        let new_file = new_dir.join("note.txt");
        fs::write(&old_file, "before").unwrap();
        let mut editor = Editor::new();
        editor.open_file(old_file.clone()).unwrap();
        fs::rename(&old_dir, &new_dir).unwrap();
        editor.relocate_paths(&old_dir, &new_dir).unwrap();
        assert_eq!(editor.buf().unwrap().path, new_file);
        editor.buf_mut().unwrap().textarea.insert_str("after");
        editor.buf_mut().unwrap().dirty = true;
        editor.save_current().unwrap();
        assert_eq!(fs::read_to_string(&new_file).unwrap(), "afterbefore");
        fs::remove_dir_all(parent).unwrap();
    }
}
