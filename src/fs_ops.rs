use anyhow::{bail, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, PartialEq)]
pub struct FileInfo {
    pub path: PathBuf,
    pub kind: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub permissions: String,
    pub symlink_target: Option<PathBuf>,
    pub child_count: Option<usize>,
    pub recursive_size: Option<u64>,
}

pub fn inspect(path: &Path) -> Result<FileInfo> {
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("could not inspect {}", path.display()))?;
    let file_type = metadata.file_type();
    let symlink_target = if file_type.is_symlink() {
        fs::read_link(path).ok()
    } else {
        None
    };
    let kind = if file_type.is_symlink() {
        "symbolic link"
    } else if file_type.is_dir() {
        "directory"
    } else if file_type.is_file() {
        "file"
    } else {
        "other"
    };
    let child_count = if file_type.is_dir() {
        fs::read_dir(path).ok().and_then(|mut entries| {
            entries
                .try_fold(0usize, |count, entry| entry.map(|_| count + 1))
                .ok()
        })
    } else {
        None
    };
    let recursive_size = file_type.is_dir().then(|| directory_size(path)).flatten();
    Ok(FileInfo {
        path: path.to_path_buf(),
        kind: kind.to_owned(),
        size: metadata.len(),
        modified: metadata.modified().ok(),
        permissions: if metadata.permissions().readonly() {
            "read-only"
        } else {
            "read/write"
        }
        .to_owned(),
        symlink_target,
        child_count,
        recursive_size,
    })
}

fn directory_size(root: &Path) -> Option<u64> {
    const MAX_ENTRIES: usize = 50_000;
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0usize;
    let mut total = 0u64;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).ok()? {
            let entry = entry.ok()?;
            visited += 1;
            if visited > MAX_ENTRIES {
                return None;
            }
            let metadata = fs::symlink_metadata(entry.path()).ok()?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.checked_add(metadata.len())?;
            }
        }
    }
    Some(total)
}

pub fn create_file(path: &Path) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("could not create {}", path.display()))?;
    Ok(())
}

pub fn create_directory(path: &Path) -> Result<()> {
    fs::create_dir(path).with_context(|| format!("could not create {}", path.display()))
}

pub fn rename(source: &Path, destination: &Path) -> Result<()> {
    ensure_source(source)?;
    if source == destination {
        bail!("source and destination are the same");
    }
    ensure_destination_free(destination)?;
    ensure_directory_not_moved_inside_itself(source, destination)?;
    fs::rename(source, destination)
        .with_context(|| format!("could not rename {}", source.display()))
}

pub fn copy(source: &Path, destination: &Path) -> Result<()> {
    ensure_source(source)?;
    ensure_destination_free(destination)?;
    ensure_directory_not_moved_inside_itself(source, destination)?;
    match copy_entry(source, destination) {
        Ok(()) => Ok(()),
        Err(error) => {
            if fs::symlink_metadata(destination).is_ok() {
                let _ = remove(destination);
            }
            Err(error)
        }
    }
}

pub fn move_entry(source: &Path, destination: &Path) -> Result<()> {
    ensure_source(source)?;
    if source == destination {
        bail!("source and destination are the same");
    }
    ensure_destination_free(destination)?;
    ensure_directory_not_moved_inside_itself(source, destination)?;
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            // Cross-device renames cannot be atomic. Copy completely first;
            // keep the source if copying fails, and only then remove it.
            if let Err(copy_error) = copy(source, destination) {
                return Err(copy_error).context(format!(
                    "could not move {} (rename failed: {rename_error})",
                    source.display()
                ));
            }
            remove(source)
        }
    }
}

fn ensure_directory_not_moved_inside_itself(source: &Path, destination: &Path) -> Result<()> {
    if !fs::symlink_metadata(source)?.is_dir() {
        return Ok(());
    }
    let source = fs::canonicalize(source)?;
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent).with_context(|| {
        format!(
            "could not resolve destination directory {}",
            parent.display()
        )
    })?;
    let name = destination
        .file_name()
        .context("destination has no file name")?;
    if parent.join(name).starts_with(&source) {
        bail!("cannot place a directory inside itself");
    }
    Ok(())
}

pub fn remove(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("could not inspect {}", path.display()))?;
    let result = if metadata.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.with_context(|| format!("could not remove {}", path.display()))
}

pub fn resolve_from(base: &Path, input: &str) -> PathBuf {
    let path = Path::new(input);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn ensure_source(path: &Path) -> Result<()> {
    fs::symlink_metadata(path).with_context(|| {
        format!(
            "source {} does not exist or cannot be accessed",
            path.display()
        )
    })?;
    Ok(())
}

fn ensure_destination_free(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => bail!("destination {} already exists", path.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("could not inspect {}", path.display())),
    }
}

fn copy_entry(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)
        .with_context(|| format!("could not inspect {}", source.display()))?;
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(source)?;
        create_symlink(
            &target,
            destination,
            fs::metadata(source).is_ok_and(|m| m.is_dir()),
        )?;
    } else if metadata.is_dir() {
        fs::create_dir(destination)
            .with_context(|| format!("could not create {}", destination.display()))?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_entry(&entry.path(), &destination.join(entry.file_name()))?;
        }
        fs::set_permissions(destination, metadata.permissions())?;
    } else {
        fs::copy(source, destination)
            .with_context(|| format!("could not copy {}", source.display()))?;
        fs::set_permissions(destination, metadata.permissions())?;
    }
    Ok(())
}

#[cfg(unix)]
fn create_symlink(target: &Path, destination: &Path, _is_dir: bool) -> Result<()> {
    std::os::unix::fs::symlink(target, destination)
        .with_context(|| format!("could not create link {}", destination.display()))
}

#[cfg(windows)]
fn create_symlink(target: &Path, destination: &Path, is_dir: bool) -> Result<()> {
    if is_dir {
        std::os::windows::fs::symlink_dir(target, destination)
    } else {
        std::os::windows::fs::symlink_file(target, destination)
    }
    .with_context(|| format!("could not create link {}", destination.display()))
}

#[cfg(not(any(unix, windows)))]
fn create_symlink(_target: &Path, _destination: &Path, _is_dir: bool) -> Result<()> {
    bail!("symbolic link copying is unsupported on this platform")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    fn temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("axyscode-fs-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn create_rename_copy_move_and_remove() {
        let root = temp_dir();
        let source = root.join("source.txt");
        create_file(&source).unwrap();
        fs::write(&source, "data").unwrap();
        let renamed = root.join("renamed.txt");
        rename(&source, &renamed).unwrap();
        let copied = root.join("copied.txt");
        copy(&renamed, &copied).unwrap();
        assert_eq!(fs::read_to_string(&copied).unwrap(), "data");
        let moved = root.join("moved.txt");
        move_entry(&copied, &moved).unwrap();
        assert!(!copied.exists());
        assert_eq!(fs::read_to_string(&moved).unwrap(), "data");
        remove(&renamed).unwrap();
        remove(&moved).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recursive_copy_and_overwrite_refusal() {
        let root = temp_dir();
        let source = root.join("source");
        create_directory(&source).unwrap();
        fs::write(source.join("file"), "contents").unwrap();
        let destination = root.join("copy");
        copy(&source, &destination).unwrap();
        assert_eq!(
            fs::read_to_string(destination.join("file")).unwrap(),
            "contents"
        );
        assert!(copy(&source, &destination).is_err());
        assert!(copy(&source, &source.join("inside")).is_err());
        remove(&source).unwrap();
        remove(&destination).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_copying_or_moving_directory_into_symlinked_descendant() {
        use std::os::unix::fs::symlink;

        let root = temp_dir();
        let source = root.join("source");
        create_directory(&source).unwrap();
        fs::write(source.join("file"), "contents").unwrap();
        let alias = root.join("alias");
        symlink(&source, &alias).unwrap();
        let destination = alias.join("nested");
        assert!(copy(&source, &destination).is_err());
        assert!(move_entry(&source, &destination).is_err());
        assert!(source.join("file").is_file());
        remove(&source).unwrap();
        fs::remove_file(alias).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn relative_input_is_resolved_from_current_directory() {
        let root = Path::new("/tmp/current");
        assert_eq!(resolve_from(root, "file"), root.join("file"));
        assert_eq!(resolve_from(root, "/tmp/file"), PathBuf::from("/tmp/file"));
    }

    #[test]
    fn inspect_reports_file_details() {
        let root = temp_dir();
        let file = root.join("note.txt");
        fs::write(&file, "hello").unwrap();
        let info = inspect(&file).unwrap();
        assert_eq!(info.kind, "file");
        assert_eq!(info.size, 5);
        assert!(info.modified.is_some());
        let directory = inspect(&root).unwrap();
        assert_eq!(directory.child_count, Some(1));
        assert_eq!(directory.recursive_size, Some(5));
        fs::remove_dir_all(root).unwrap();
    }
}
