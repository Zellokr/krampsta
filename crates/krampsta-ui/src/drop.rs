//! Files dropped on the composer from another app: an image (PNG or JPEG) is attached, as a
//! pasted one is; a file of the session's project is mentioned by its path, as picking it in
//! the Files view does; anything else is refused, since the agent couldn't read it.

use std::path::{Path, PathBuf};

use krampsta_core::SessionId;

use crate::state::KrampstaApp;

/// The images a drop attaches (one per message, as a paste).
const IMAGES: [&str; 3] = ["png", "jpg", "jpeg"];

fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGES.contains(&e.to_ascii_lowercase().as_str()))
}

/// `path` as the project names it (`src/main.rs`, with `/`), if it is inside `root`.
fn in_project(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl KrampstaApp {
    /// What dropping `paths` on `session`'s composer does.
    pub fn drop_files(&mut self, session: SessionId, paths: &[PathBuf]) {
        let root = self
            .session(session)
            .and_then(|x| x.project.clone())
            .or_else(|| self.project.as_ref().map(|p| p.root.clone()));
        let mut refused = Vec::new();
        let mut attached = false;
        for path in paths {
            if is_image(path) && !attached {
                self.attach_image_file(session, path.clone());
                attached = true;
            } else if let Some(name) = root.as_deref().and_then(|r| in_project(r, path)) {
                self.mention_in_draft(session, &name);
            } else {
                refused.push(
                    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()),
                );
            }
        }
        if !refused.is_empty() {
            self.notice =
                Some(format!("Only files of the project (and one image) can be dropped here: {}", refused.join(", ")));
        }
        self.focus_composer(session);
    }

    /// Inserts `text` (a file's path) in `session`'s draft where the caret is, set apart by
    /// spaces.
    pub(crate) fn mention_in_draft(&mut self, session: SessionId, text: &str) {
        let draft = &mut self.view_mut(session).draft;
        let (start, _) = draft.range();
        let before = draft.text[..start].chars().next_back();
        if before.is_some_and(|c| !c.is_whitespace()) {
            draft.insert(" ");
        }
        draft.insert(text);
        draft.insert(" ");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::MockCatalog;

    use super::*;

    #[test]
    fn project_files_are_mentioned_and_outsiders_refused() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::default()));
        app.new_session();
        let id = app.sessions[0].id;
        let root = PathBuf::from("/code/app");
        app.sessions[0].project = Some(root.clone());
        app.drop_files(id, &[root.join("src").join("main.rs"), root.join("README.md")]);
        assert_eq!(app.draft_of(id).text, "src/main.rs README.md ");
        assert_eq!(app.notice, None);

        app.drop_files(id, &[PathBuf::from("/etc/hosts")]);
        assert_eq!(app.notice.as_deref(), Some("Only files of the project (and one image) can be dropped here: hosts"));
        assert_eq!(app.draft_of(id).text, "src/main.rs README.md ", "nothing mentioned");
    }

    #[test]
    fn images_are_told_apart_by_extension() {
        assert!(is_image(Path::new("/tmp/Shot.PNG")) && is_image(Path::new("a.jpeg")) && !is_image(Path::new("a.gif")));
        assert_eq!(in_project(Path::new("/code/app"), Path::new("/code/app")), None, "the folder itself isn't a file");
    }
}
