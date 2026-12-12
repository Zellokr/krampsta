//! The folders of this machine, as the app's "New session" dialog lists them to choose one.

use std::path::{Path, PathBuf};

use krampsta_remote::{Folder, ServerMsg};

/// Folders sent of one listing; a longer one says how many it leaves out.
const MAX: usize = 300;

/// The answer to `folders`: those in `path` (`~` is the home folder).
pub fn answer(id: String, path: &str) -> ServerMsg {
    match list(path) {
        Ok((path, folders, more)) => {
            ServerMsg::Folders { id, parent: path.parent().map(shown), path: shown(&path), folders, more }
        }
        Err(message) => ServerMsg::Error { id: Some(id), message },
    }
}

fn list(path: &str) -> Result<(PathBuf, Vec<Folder>, usize), String> {
    let path = expand(path);
    if !path.is_absolute() {
        return Err(format!("{} isn't a whole path: start it with ~ or the root", path.display()));
    }
    let entries = std::fs::read_dir(&path).map_err(|e| format!("{} can't be read: {e}", path.display()))?;
    // An entry that can't be read (gone meanwhile) is no folder to choose.
    let mut folders: Vec<Folder> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type().ok()?;
            let folder = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
            (folder && !name.starts_with('.')).then(|| Folder { name, path: shown(&entry.path()) })
        })
        .collect();
    folders.sort_by_cached_key(|f| (f.name.to_lowercase(), f.name.clone()));
    let more = folders.len().saturating_sub(MAX);
    folders.truncate(MAX);
    Ok((path, folders, more))
}

/// `folder` with a leading `~` as the home folder.
pub fn expand(folder: &str) -> PathBuf {
    let rest = folder.strip_prefix("~/").or_else(|| (folder == "~").then_some(""));
    match (rest, dirs::home_dir()) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(folder),
    }
}

/// `path` as a person reads it: without the `\\?\` Windows puts before a path it resolved.
pub fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_owned(),
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_windows_path_is_shown_plain() {
        assert_eq!(shown(Path::new(r"\\?\C:\Users\ana\app")), r"C:\Users\ana\app");
        assert_eq!(shown(Path::new(r"\\?\UNC\server\share")), r"\\?\UNC\server\share");
        assert_eq!(shown(Path::new("/home/ana/app")), "/home/ana/app");
    }

    #[test]
    fn a_folder_lists_its_folders_by_name_without_files_or_hidden_ones() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["web", "Api", ".git"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        std::fs::write(dir.path().join("notes.txt"), "hi").unwrap();
        let (path, folders, more) = list(&dir.path().to_string_lossy()).unwrap();
        assert_eq!(path, dir.path());
        assert_eq!(folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Api", "web"]);
        assert_eq!(folders[1].path, shown(&dir.path().join("web")));
        assert_eq!(more, 0);

        for i in 0..MAX {
            std::fs::create_dir(dir.path().join(format!("z{i}"))).unwrap();
        }
        let (_, folders, more) = list(&dir.path().to_string_lossy()).unwrap();
        assert_eq!((folders.len(), more), (MAX, 2));
    }

    #[test]
    fn what_isnt_a_folder_says_why() {
        assert!(list("code/app").unwrap_err().contains("isn't a whole path"));
        let dir = tempfile::tempdir().unwrap();
        assert!(list(&dir.path().join("gone").to_string_lossy()).unwrap_err().contains("can't be read"));
    }
}
