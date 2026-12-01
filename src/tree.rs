use anyhow::Result;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A visible node in the tree (flat list).
/// Children are inserted/removed from the list as directories expand/collapse.
#[derive(Debug, Clone)]
pub struct FlatNode {
    pub name: String,
    pub path: PathBuf,
    pub depth: usize,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub expanded: bool,
}

impl FlatNode {
    pub fn from_path(path: PathBuf, depth: usize) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let metadata = fs::symlink_metadata(&path).ok();
        let is_symlink = metadata
            .as_ref()
            .is_some_and(|metadata| metadata.file_type().is_symlink());
        let is_dir = metadata.as_ref().is_some_and(|metadata| metadata.is_dir());
        Self {
            name,
            path,
            depth,
            is_dir,
            is_symlink,
            expanded: false,
        }
    }

    /// Display text with arrow and indentation
    pub fn display(&self) -> String {
        let indent = "  ".repeat(self.depth);
        if self.is_dir {
            let arrow = if self.expanded { "▼ " } else { "▶ " };
            format!("{}{}{}/", indent, arrow, self.name)
        } else if self.is_symlink {
            format!("{}↗ {}", indent, self.name)
        } else {
            format!("{}  {}", indent, self.name)
        }
    }
}

pub struct FileTree {
    pub root: PathBuf,
    /// Flat list of visible nodes
    pub nodes: Vec<FlatNode>,
    pub cursor: usize,
    pub show_hidden: bool,
    pub filter: String,
    pub sort: SortOrder,
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Name,
    Size,
    Modified,
}

impl SortOrder {
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Size,
            Self::Size => Self::Modified,
            Self::Modified => Self::Name,
        }
    }
}

impl FileTree {
    pub fn new(root: PathBuf, show_hidden: bool) -> Result<Self> {
        let nodes = read_dir_sorted(&root, 0, show_hidden, "", SortOrder::Name)?;
        Ok(Self {
            root,
            nodes,
            cursor: 0,
            show_hidden,
            filter: String::new(),
            sort: SortOrder::Name,
            search_query: None,
        })
    }

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.nodes.len() {
            self.cursor += 1;
        }
    }

    pub fn move_page(&mut self, pages: isize) {
        let last = self.nodes.len().saturating_sub(1) as isize;
        self.cursor = (self.cursor as isize + pages * 10).clamp(0, last) as usize;
    }

    /// Toggles hidden files and rebuilds the tree (collapsed)
    pub fn toggle_hidden(&mut self) -> Result<()> {
        let selected = self.current_node().map(|node| node.path.clone());
        let new_show_hidden = !self.show_hidden;
        // Same as toggle_node: if re-reading fails, we don't want a
        // half-consistent state (flag changed but tree still showing old data).
        let nodes = self.read_nodes(
            new_show_hidden,
            &self.filter,
            self.sort,
            self.search_query.as_deref(),
        )?;
        self.show_hidden = new_show_hidden;
        self.nodes = nodes;
        self.restore_cursor(selected);
        Ok(())
    }

    pub fn set_filter(&mut self, filter: String) -> Result<()> {
        let nodes = read_dir_sorted(&self.root, 0, self.show_hidden, &filter, self.sort)?;
        self.filter = filter;
        self.search_query = None;
        self.nodes = nodes;
        self.cursor = 0;
        Ok(())
    }

    pub fn cycle_sort(&mut self) -> Result<()> {
        let selected = self.current_node().map(|node| node.path.clone());
        let sort = self.sort.next();
        let nodes = self.read_nodes(
            self.show_hidden,
            &self.filter,
            sort,
            self.search_query.as_deref(),
        )?;
        self.sort = sort;
        self.nodes = nodes;
        self.restore_cursor(selected);
        Ok(())
    }

    pub fn refresh(&mut self) -> Result<()> {
        let selected = self.current_node().map(|node| node.path.clone());
        let nodes = self.read_nodes(
            self.show_hidden,
            &self.filter,
            self.sort,
            self.search_query.as_deref(),
        )?;
        self.nodes = nodes;
        self.restore_cursor(selected);
        Ok(())
    }

    pub fn search_names(&mut self, query: String) -> Result<()> {
        let query = query.trim().to_owned();
        let nodes = if query.is_empty() {
            read_dir_sorted(&self.root, 0, self.show_hidden, &self.filter, self.sort)?
        } else {
            find_name_matches(&self.root, &query, self.show_hidden, self.sort)?
        };
        self.filter.clear();
        self.search_query = (!query.is_empty()).then_some(query);
        self.nodes = nodes;
        self.cursor = 0;
        Ok(())
    }

    fn read_nodes(
        &self,
        show_hidden: bool,
        filter: &str,
        sort: SortOrder,
        search: Option<&str>,
    ) -> Result<Vec<FlatNode>> {
        match search {
            Some(query) => find_name_matches(&self.root, query, show_hidden, sort),
            None => read_dir_sorted(&self.root, 0, show_hidden, filter, sort),
        }
    }

    pub fn enter_directory(&mut self) -> Result<bool> {
        let Some(node) = self.current_node() else {
            return Ok(false);
        };
        if !node.is_dir {
            return Ok(false);
        }
        let path = node.path.clone();
        let nodes = read_dir_sorted(&path, 0, self.show_hidden, &self.filter, self.sort)?;
        self.root = path;
        self.search_query = None;
        self.nodes = nodes;
        self.cursor = 0;
        Ok(true)
    }

    pub fn parent_directory(&mut self) -> Result<bool> {
        if self.search_query.is_some() {
            let nodes = read_dir_sorted(&self.root, 0, self.show_hidden, &self.filter, self.sort)?;
            self.search_query = None;
            self.nodes = nodes;
            self.cursor = 0;
            return Ok(true);
        }
        let previous = self.root.clone();
        let Some(parent) = self.root.parent() else {
            return Ok(false);
        };
        if parent == self.root {
            return Ok(false);
        }
        let parent = parent.to_path_buf();
        let nodes = read_dir_sorted(&parent, 0, self.show_hidden, &self.filter, self.sort)?;
        self.root = parent;
        self.nodes = nodes;
        self.cursor = self
            .nodes
            .iter()
            .position(|node| node.path == previous)
            .unwrap_or(0);
        Ok(true)
    }

    /// Expands or collapses the directory under the cursor.
    /// Does nothing on a file.
    pub fn toggle_node(&mut self) -> Result<()> {
        let idx = self.cursor;
        let Some(node) = self.nodes.get(idx) else {
            return Ok(());
        };

        if !node.is_dir {
            return Ok(());
        }

        let depth = node.depth;
        let path = node.path.clone();
        let expanding = !node.expanded;

        if expanding {
            // Read the directory BEFORE touching state: if it fails
            // (e.g. permission denied), the node stays as it was instead of
            // being marked "expanded" with no children.
            let children =
                read_dir_sorted(&path, depth + 1, self.show_hidden, &self.filter, self.sort)?;
            self.nodes[idx].expanded = true;
            for (i, child) in children.into_iter().enumerate() {
                self.nodes.insert(idx + 1 + i, child);
            }
        } else {
            self.nodes[idx].expanded = false;
            // Remove all descendants (depth > node.depth)
            let end = self.nodes[idx + 1..]
                .iter()
                .position(|n| n.depth <= depth)
                .map(|pos| idx + 1 + pos)
                .unwrap_or(self.nodes.len());
            self.nodes.drain(idx + 1..end);
            if self.cursor > idx {
                self.cursor = idx;
            }
        }

        Ok(())
    }

    pub fn current_node(&self) -> Option<&FlatNode> {
        self.nodes.get(self.cursor)
    }

    fn restore_cursor(&mut self, selected: Option<PathBuf>) {
        self.cursor = selected
            .and_then(|path| self.nodes.iter().position(|node| node.path == path))
            .unwrap_or_else(|| self.cursor.min(self.nodes.len().saturating_sub(1)));
    }
}

fn find_name_matches(
    root: &Path,
    query: &str,
    show_hidden: bool,
    sort: SortOrder,
) -> Result<Vec<FlatNode>> {
    const MAX_VISITED_ENTRIES: usize = 50_000;
    let query = query.to_lowercase();
    let mut pending = vec![root.to_path_buf()];
    let mut matches = Vec::new();
    let mut visited = 0usize;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            visited += 1;
            if visited > MAX_VISITED_ENTRIES {
                anyhow::bail!("search reached the 50,000-entry limit; narrow the search");
            }
            let name = entry.file_name();
            if !show_hidden && name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            if name.to_string_lossy().to_lowercase().contains(&query) {
                let mut node = FlatNode::from_path(path.clone(), 0);
                node.name = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                matches.push(node);
            }
            if kind.is_dir() {
                pending.push(path);
            }
        }
    }
    matches.sort_by(|left, right| match (left.is_dir, right.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => match sort {
            SortOrder::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
            SortOrder::Size => fs::metadata(&left.path)
                .map(|m| m.len())
                .unwrap_or(0)
                .cmp(&fs::metadata(&right.path).map(|m| m.len()).unwrap_or(0)),
            SortOrder::Modified => fs::metadata(&left.path)
                .and_then(|m| m.modified())
                .ok()
                .cmp(&fs::metadata(&right.path).and_then(|m| m.modified()).ok()),
        },
    });
    Ok(matches)
}

/// Reads a directory and returns its entries as sorted FlatNode items:
/// directories first, then files, both alphabetically.
fn read_dir_sorted(
    path: &Path,
    depth: usize,
    show_hidden: bool,
    filter: &str,
    sort: SortOrder,
) -> Result<Vec<FlatNode>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let hidden = name.to_string_lossy().starts_with('.');
        let matches_filter = filter.is_empty()
            || name
                .to_string_lossy()
                .to_lowercase()
                .contains(&filter.to_lowercase());
        if (show_hidden || !hidden) && matches_filter {
            entries.push(entry);
        }
    }

    entries.sort_by(|a, b| {
        let a_dir = a.file_type().is_ok_and(|kind| kind.is_dir());
        let b_dir = b.file_type().is_ok_and(|kind| kind.is_dir());
        match (a_dir, b_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => match sort {
                SortOrder::Name => a.file_name().cmp(&b.file_name()),
                SortOrder::Size => a
                    .metadata()
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .cmp(&b.metadata().map(|m| m.len()).unwrap_or(0))
                    .then_with(|| a.file_name().cmp(&b.file_name())),
                SortOrder::Modified => a
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .cmp(&b.metadata().and_then(|m| m.modified()).ok())
                    .then_with(|| a.file_name().cmp(&b.file_name())),
            },
        }
    });

    Ok(entries
        .into_iter()
        .map(|e| FlatNode::from_path(e.path(), depth))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    fn test_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("axyscode-tree-{}-{nonce}", std::process::id()));
        fs::create_dir_all(path.join("child")).unwrap();
        fs::write(path.join("child/inside.txt"), "inside").unwrap();
        fs::write(path.join("item.txt"), "item").unwrap();
        path
    }

    #[test]
    fn sorts_directories_before_files_and_expands_then_collapses() {
        let root = test_dir();
        let mut tree = FileTree::new(root.clone(), false).unwrap();
        assert_eq!(tree.nodes[0].name, "child");
        tree.toggle_node().unwrap();
        assert_eq!(tree.nodes.len(), 3);
        tree.cursor = 1;
        tree.move_up();
        tree.toggle_node().unwrap();
        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.cursor, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn returning_to_parent_restores_the_directory_selection() {
        let root = test_dir();
        let mut tree = FileTree::new(root.clone(), false).unwrap();
        let child = root.join("child");
        tree.enter_directory().unwrap();
        assert_eq!(tree.root, child);
        assert!(tree.parent_directory().unwrap());
        assert_eq!(tree.current_node().unwrap().path, child);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn toggling_empty_tree_is_safe() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("axyscode-empty-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut tree = FileTree::new(root.clone(), false).unwrap();
        tree.toggle_node().unwrap();
        assert!(tree.nodes.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn filtering_sorting_and_directory_navigation_work() {
        let parent = test_dir();
        let nested = parent.join("child");
        fs::write(parent.join("a.txt"), "12345").unwrap();
        fs::write(parent.join("z.txt"), "1").unwrap();
        let mut tree = FileTree::new(parent.clone(), false).unwrap();
        tree.set_filter("TXT".to_owned()).unwrap();
        assert_eq!(tree.nodes.len(), 3);
        tree.set_filter(String::new()).unwrap();
        tree.cycle_sort().unwrap();
        assert_eq!(tree.nodes[1].name, "z.txt");
        tree.cursor = 0;
        assert!(tree.enter_directory().unwrap());
        assert_eq!(tree.root, nested);
        assert!(tree.parent_directory().unwrap());
        assert_eq!(tree.root, parent);
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn recursive_name_search_skips_hidden_entries_and_links() {
        let root = test_dir();
        fs::write(root.join("child/match-me.txt"), "match").unwrap();
        fs::write(root.join(".hidden-match"), "hidden").unwrap();
        let mut tree = FileTree::new(root.clone(), false).unwrap();
        tree.search_names("MATCH".to_owned()).unwrap();
        assert_eq!(tree.nodes.len(), 1);
        assert_eq!(tree.nodes[0].name, "child/match-me.txt");
        assert!(tree.parent_directory().unwrap());
        assert!(tree.search_query.is_none());
        assert!(tree.nodes.iter().any(|node| node.name == "child"));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn directory_symlink_is_not_expandable() {
        use std::os::unix::fs::symlink;

        let root = test_dir();
        symlink(root.join("child"), root.join("linked-child")).unwrap();
        let tree = FileTree::new(root.clone(), false).unwrap();
        let link = tree
            .nodes
            .iter()
            .find(|node| node.name == "linked-child")
            .unwrap();
        assert!(!link.is_dir);
        assert!(link.is_symlink);
        fs::remove_dir_all(root).unwrap();
    }
}
