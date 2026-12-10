//! Attaching any file by its path: dropped on the composer (`drop.rs`) or picked with its +.
//! Images attach as images (`images.rs`); a file of the session's project is mentioned by its
//! path, for the agent's tools to read; any other text file goes in the message, as a chip named
//! after it (`pastes.rs`): its path and its contents, read on the image thread, never in `view`.

use std::path::{Path, PathBuf};

use krampsta_core::SessionId;
use rune::{FileDialogOptions, Tx};

use crate::pastes::Paste;
use crate::state::KrampstaApp;

/// The largest text file a message takes whole.
pub const MAX_TEXT_BYTES: u64 = 256 * 1024;

/// The chip `path`'s contents make: its path, then the text in a fence its own lines can't
/// close, tagged with its extension so the model reads it as that language. Err: why it can't
/// be attached, as the composer says it.
pub fn read_text(path: &Path) -> Result<Paste, String> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let size = std::fs::metadata(path).map_err(|e| format!("{name} can't be read: {e}"))?;
    if size.is_dir() {
        return Err(format!("{name} is a folder: drop the files in it instead."));
    }
    if size.len() > MAX_TEXT_BYTES {
        return Err(format!("{name} is too large to attach (256 KiB of text at most)."));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{name} can't be read: {e}"))?;
    let text = String::from_utf8(bytes)
        .ok()
        .filter(|t| !t.contains('\0'))
        .ok_or_else(|| format!("{name} isn't text, so it can't go in the message."))?;
    let language = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let fence = "`".repeat(longest_backticks(&text).max(2) + 1);
    let body = text.trim_end();
    Ok(Paste { text: format!("File `{}`:\n\n{fence}{language}\n{body}\n{fence}", path.display()), file: Some(name) })
}

/// The longest run of backticks in `text`.
fn longest_backticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

impl KrampstaApp {
    /// The composer's +: the system's file picker, several files at once, each attached as a
    /// dropped one is.
    pub fn pick_attachments(&mut self, session: SessionId, tx: &mut Tx) {
        let directory = self
            .session(session)
            .and_then(|x| x.project.clone())
            .or_else(|| self.project.as_ref().map(|p| p.root.clone()));
        let options = FileDialogOptions { title: "Attach files".into(), directory, ..FileDialogOptions::default() };
        tx.open_files(options, move |s: &mut KrampstaApp, result, _tx: &mut Tx| match result {
            Ok(Some(paths)) => s.drop_files(session, &paths),
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("The file dialog couldn't open: {e}")),
        });
    }

    /// Reads the text file at `path` in the background and adds it to `session`'s draft.
    pub(crate) fn attach_text_file(&mut self, session: SessionId, path: PathBuf) {
        self.queue_text_file(session, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_file_goes_as_its_path_and_a_fence_its_contents_cannot_close() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        std::fs::write(&path, "# Notes\n\n```rust\nfn main() {}\n```\n").unwrap();
        let paste = read_text(&path).unwrap();
        assert_eq!(paste.file.as_deref(), Some("notes.md"));
        assert!(paste.text.starts_with(&format!("File `{}`:\n\n````md\n# Notes", path.display())), "{}", paste.text);
        assert!(paste.text.ends_with("```\n````"), "{}", paste.text);
    }

    #[test]
    fn binaries_folders_and_large_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("app.exe");
        std::fs::write(&binary, b"MZ\0\0\x90").unwrap();
        assert!(read_text(&binary).unwrap_err().contains("isn't text"));
        assert!(read_text(dir.path()).unwrap_err().contains("is a folder"));
        let large = dir.path().join("big.log");
        std::fs::write(&large, "x".repeat(MAX_TEXT_BYTES as usize + 1)).unwrap();
        assert!(read_text(&large).unwrap_err().contains("too large"));
    }
}
