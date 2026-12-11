//! What a reply's Markdown links to. An image (`![alt](src)`) whose source is a file of the
//! session's project shows inline: Rune's [`ImageCache`] reads and decodes it on its own
//! workers, and the view only asks for the handle. A press on it opens the file with the
//! system's application. A link opens in the browser (`http:`, `https:`, `mailto:`) or, when it
//! names a file of the project, with the system's application. Nothing outside the project is
//! read or opened, and images from the web are not fetched.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use krampsta_core::SessionId;
use rune::{Image, ImageCache, Tx, Waker};

use crate::state::KrampstaApp;

/// What Rune decodes and a reply may show.
const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "svgz"];
/// The size an SVG rasterizes for (rasters keep their own), in points, and the device scale.
const SVG_SIZE: (f32, f32) = (640.0, 2.0);

/// `src` as a file beneath `root`: relative to it, absolute, or a `file://` URL. `None` for
/// anything else (a web address) or a path that leaves the project. Lexical only: no disk.
pub fn project_file(root: &Path, src: &str) -> Option<PathBuf> {
    let src = src.trim();
    if src.is_empty() || (src.contains("://") && !src.starts_with("file://")) || src.starts_with("mailto:") {
        return None;
    }
    let src = src.strip_prefix("file://").unwrap_or(src);
    // A link's `#anchor` or `?query` isn't part of the file.
    let src = src.split(['#', '?']).next().unwrap_or(src);
    let joined = if Path::new(src).is_absolute() { PathBuf::from(src) } else { root.join(src) };
    let mut normal = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normal.pop() {
                    return None;
                }
            }
            other => normal.push(other),
        }
    }
    normal.starts_with(root).then_some(normal)
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether a link goes to the browser.
pub(crate) fn is_web(url: &str) -> bool {
    ["http://", "https://", "mailto:"].iter().any(|scheme| url.trim().to_ascii_lowercase().starts_with(scheme))
}

/// The chat column's widest (`views/chat.rs`) and the padding on each side of it.
const COLUMN: f32 = 820.0;
const COLUMN_PADDING: f32 = 28.0;
/// The width a diagram lays out for before the window has been measured (Rune's default).
const DIAGRAM_DEFAULT: f32 = 680.0;

impl KrampstaApp {
    /// How wide the conversation's text runs: the window less its open side panes, halved for
    /// two conversations side by side, less the padding, at most the column. Mermaid diagrams
    /// lay out for it, so a wide one shrinks (or turns top-down) instead of being cut.
    pub(crate) fn text_width(&self) -> f32 {
        let Some(window) = self.window_width else { return DIAGRAM_DEFAULT };
        let side = |open: bool, width: f32| if open { width } else { 0.0 };
        let area = window
            - side(self.sidebar.is_open(), self.sidebar.width())
            - side(self.changes.is_open(), self.changes.width());
        let area = if self.split.is_some() { area / 2.0 } else { area };
        (area - 2.0 * COLUMN_PADDING).clamp(160.0, COLUMN)
    }

    /// Makes the image cache, with the window's waker (at setup), unless a headless scene
    /// already made one to wait on its images.
    pub fn set_image_cache(&mut self, waker: Waker) {
        if self.images.cache.is_none() {
            self.images.cache = Some(Rc::new(ImageCache::new(waker)));
        }
    }

    /// The folder `session` works in: its own project, else the one open.
    fn session_root(&self, session: SessionId) -> Option<PathBuf> {
        self.session(session).and_then(|x| x.project.clone()).or_else(|| self.project.as_ref().map(|p| p.root.clone()))
    }

    /// What a reply of `session` shows for an image's source: the file's picture from the
    /// cache (decoding, then decoded), or nothing (Markdown then shows the alt text).
    pub fn markdown_images(&self, session: SessionId) -> Option<impl Fn(&str) -> Option<Image> + 'static> {
        self.images_under(self.session_root(session)?)
    }

    /// The same for Markdown whose image sources are files beneath `root`.
    pub(crate) fn images_under(&self, root: PathBuf) -> Option<impl Fn(&str) -> Option<Image> + 'static> {
        let cache = self.images.cache.clone()?;
        Some(move |src: &str| {
            let path = project_file(&root, src).filter(|p| is_image(p))?;
            Some(cache.file(path, SVG_SIZE.0, SVG_SIZE.1))
        })
    }

    /// Opens a link of a reply of `session`: the browser for a web address, the system's
    /// application for a file of the project; anything else is said in the composer.
    pub fn open_link(&mut self, session: SessionId, url: &str, tx: &mut Tx) {
        if is_web(url) {
            if let Err(e) = tx.open_url(url.trim()) {
                self.notice = Some(format!("The link couldn't be opened: {e}"));
            }
            return;
        }
        self.open_project_file(session, url);
    }

    /// Opens a file of `session`'s project (an image's source, a link to a file) with the
    /// system's application.
    pub fn open_project_file(&mut self, session: SessionId, src: &str) {
        let Some(path) = self.session_root(session).and_then(|root| project_file(&root, src)) else {
            self.notice = Some(format!("Only web links and files of the project open: {src}"));
            return;
        };
        if let Err(e) = self.agent.open_path(path) {
            self.notice = Some(format!("The file couldn't be opened: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_inside_the_project_resolve_and_the_rest_dont() {
        let root = Path::new("/code/app");
        let shot = Some(PathBuf::from("/code/app/target/shots/a.png"));
        assert_eq!(project_file(root, "target/shots/a.png"), shot);
        assert_eq!(project_file(root, "./target/shots/a.png"), shot);
        assert_eq!(project_file(root, "/code/app/target/shots/a.png"), shot);
        assert_eq!(project_file(root, "file:///code/app/target/shots/a.png"), shot);
        assert_eq!(project_file(root, "docs/guide.md#install"), Some(PathBuf::from("/code/app/docs/guide.md")));
        assert_eq!(project_file(root, "../other/secret.png"), None, "out of the project");
        assert_eq!(project_file(root, "target/../../etc/passwd"), None);
        assert_eq!(project_file(root, "/etc/passwd"), None);
        assert_eq!(project_file(root, "https://example.com/a.png"), None, "the web isn't fetched");
        assert_eq!(project_file(root, "mailto:me@example.com"), None);
    }

    #[test]
    fn images_and_web_links_are_told_apart() {
        assert!(is_image(Path::new("a/B.PNG")) && is_image(Path::new("x.svg")) && !is_image(Path::new("a.rs")));
        assert!(is_web("https://docs.rs") && is_web("mailto:a@b.c") && !is_web("target/a.png"));
    }

    #[test]
    fn a_file_outside_the_project_isnt_opened_and_says_so() {
        let mut app = KrampstaApp::new(std::sync::Arc::new(krampsta_agent::MockCatalog::default()));
        app.new_session();
        let id = app.sessions[0].id;
        app.sessions[0].project = Some(PathBuf::from("/code/app"));
        app.open_project_file(id, "../elsewhere/notes.txt");
        assert_eq!(app.notice.as_deref(), Some("Only web links and files of the project open: ../elsewhere/notes.txt"));
        assert!(app.markdown_images(id).is_none(), "no cache before setup: Markdown shows the alt text");
    }
}
