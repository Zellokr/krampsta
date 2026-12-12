//! The images messages carry, one PNG file each in `images/` beside the sessions, named
//! `<session>-<message>.png` for a message's first and `<session>-<message>-<n>.png` for its
//! n-th after that. If an earlier turn used the same id, a `-vN` suffix keeps its files
//! separate. Saving the same images again rewrites only the JSON, which names the files.

use std::fs;
use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use krampsta_core::{MessageId, Session, SessionId};

use crate::{SavedSession, StoreError};

/// The file `message`'s image `index` (from 0) is saved in, as the session's JSON names it. The
/// first keeps the name of the time a message had one image.
pub fn name(session: SessionId, message: MessageId, index: usize) -> String {
    match index {
        0 => format!("{session}-{message}.png"),
        i => format!("{session}-{message}-{}.png", i + 1),
    }
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("images")
}

/// Writes new images before publishing the JSON and records the names actually used.
pub fn write_new(dir: &Path, session: &Session, saved: &mut SavedSession) -> Result<(), StoreError> {
    for (m, record) in session.messages.iter().zip(&mut saved.messages) {
        for (png, file) in m.images.iter().zip(&mut record.images) {
            write_image(dir, file, png)?;
        }
        // Older readers only look at the first image, in `image`.
        record.image = record.images.first().cloned();
    }
    Ok(())
}

fn write_image(dir: &Path, file: &mut String, png: &str) -> Result<(), StoreError> {
    let folder = folder(dir);
    let mut path = folder.join(&*file);
    let bytes = STANDARD
        .decode(png)
        .map_err(|e| StoreError::ImageWrite { path: path.clone(), source: std::io::Error::other(e) })?;
    // A restart after a rewind can reuse a message id. Never overwrite an earlier PNG:
    // the old JSON may still reference it if this save fails before the atomic rename.
    let stem = file.trim_end_matches(".png");
    let mut version = 0;
    loop {
        match fs::read(&path) {
            Ok(existing) if existing == bytes => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                write_png(&folder, &path, &bytes).map_err(|source| StoreError::ImageWrite { path, source })?;
                break;
            }
            Err(source) if !matches!(path.try_exists(), Ok(true)) => {
                return Err(StoreError::ImageRead { path, source });
            }
            _ => {
                version += 1;
                path = folder.join(format!("{stem}-v{version}.png"));
            }
        }
    }
    if version != 0 {
        *file = format!("{stem}-v{version}.png");
    }
    Ok(())
}

fn write_png(folder: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let temp = path.with_extension("png.tmp");
    fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, path)).inspect_err(|_| {
        // Best effort: a leftover temporary file is harmless (nothing reads it).
        let _ = fs::remove_file(&temp);
    })
}

/// The image a session's JSON names, as base64 (how messages carry it).
pub fn read(dir: &Path, file: &str) -> Result<String, StoreError> {
    let path = folder(dir).join(file);
    // Only a plain file name: the JSON never points outside the images folder.
    if Path::new(file).file_name().is_none_or(|n| n != file) {
        let source = std::io::Error::new(std::io::ErrorKind::InvalidData, "not a plain file name");
        return Err(StoreError::ImageRead { path, source });
    }
    fs::read(&path).map(|bytes| STANDARD.encode(bytes)).map_err(|source| StoreError::ImageRead { path, source })
}

/// Removes every image of `session`.
pub fn delete(dir: &Path, session: SessionId) -> Result<(), StoreError> {
    let folder = folder(dir);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        // No image was ever saved.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(StoreError::Delete { path: folder, source }),
    };
    let prefix = format!("{session}-");
    for entry in entries {
        let path = entry.map_err(|source| StoreError::Delete { path: folder.clone(), source })?.path();
        let ours = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix));
        if ours {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(StoreError::Delete { path, source }),
            }
        }
    }
    Ok(())
}

#[test]
fn unreadable_retained_image_uses_an_alternate_name() {
    use krampsta_agent::SessionStore;

    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new(SessionId(1));
    let png = STANDARD.encode(b"replacement");
    let id = session.submit_with_images("new", vec![png.clone().into()], krampsta_core::RunId(1)).unwrap();
    let occupied = folder(dir.path()).join(name(session.id, id, 0));
    fs::create_dir_all(&occupied).unwrap();
    crate::FileStore::open(dir.path()).unwrap().save(session);
    assert!(occupied.is_dir());
    assert_eq!(fs::read(folder(dir.path()).join("ses1-msg1-v1.png")).unwrap(), b"replacement");
    let loaded = crate::load(dir.path());
    assert!(loaded.failures.is_empty());
    assert_eq!(&*loaded.sessions[0].messages[0].images[0], png);
}
