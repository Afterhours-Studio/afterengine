//! Small file-system and shell differences between macOS and Windows (and other Unix).

use std::io;
use std::path::Path;

/// Links `dst` to `src` for the shadow project. Unix: a symlink. Windows: a symlink when allowed
/// (Developer Mode), else a junction for folders and a hard link (or a copy, across drives) for
/// files.
pub fn link(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        if src.is_dir() {
            symlink_dir(src, dst).or_else(|_| junction::create(src, dst))
        } else {
            symlink_file(src, dst)
                .or_else(|_| std::fs::hard_link(src, dst))
                .or_else(|_| std::fs::copy(src, dst).map(|_| ()))
        }
    }
}

/// True for links made by [`link`] (symlinks, and junctions on Windows).
pub fn is_link(path: &Path) -> bool {
    let sym = path
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    #[cfg(windows)]
    {
        sym || junction::exists(path).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        sym
    }
}

/// Removes a link made by [`link`] without touching what it points to.
pub fn unlink(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        if junction::exists(path).unwrap_or(false) {
            return junction::delete(path).and_then(|_| std::fs::remove_dir(path));
        }
        if path.is_dir() {
            return std::fs::remove_dir(path);
        }
    }
    std::fs::remove_file(path)
}

/// Copies a folder tree. macOS tries an APFS clone first (near-instant).
pub fn copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let cloned = std::process::Command::new("cp")
            .arg("-cR")
            .arg(src)
            .arg(dst)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if cloned {
            return Ok(());
        }
    }
    copy_tree(src, dst)
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// Shows a file or folder in Finder / Explorer.
pub fn reveal(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut c = std::process::Command::new("open");
        if path.is_file() {
            c.arg("-R");
        }
        c.arg(path).spawn().map(|_| ())
    }
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("explorer");
        if path.is_file() {
            c.arg(format!("/select,{}", path.display()));
        } else {
            c.arg(path);
        }
        c.spawn().map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let dir = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        open(dir)
    }
}

/// Opens a file or folder with its default app.
pub fn open(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut c = std::process::Command::new("open");
    #[cfg(windows)]
    let mut c = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut c = std::process::Command::new("xdg-open");
    c.arg(path).spawn().map(|_| ())
}
