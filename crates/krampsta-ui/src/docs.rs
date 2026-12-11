//! The right panel's "Docs" view: the project's Markdown documents as a tree, and one of them
//! drawn with its diagrams. The list comes from the file list (`files.rs`), rebuilt when it
//! lands; a document's text comes from the tools (`Toolbox::read_doc`) through the host, off the
//! UI thread, and lands in `pump`. A `.md` opened from the Files tree, or a link from one
//! document to another, shows here. A written change re-reads the document on show.

use std::sync::Arc;

use krampsta_agent::DocAnswer;
use rune::Tx;
use rune_kit::{FileNode, FileTree, TreeModel};

use crate::files::Inspector;
use crate::state::KrampstaApp;

/// The documents and the one open.
#[derive(Default)]
pub struct Docs {
    /// The project's Markdown files, as a tree.
    pub model: TreeModel<FileNode<()>>,
    pub shown: Shown,
    /// The number of the last request; answers to older ones are dropped.
    ask: u64,
}

/// What the view shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// The list of documents.
    #[default]
    List,
    /// Document `path` (relative to the project, with `/`).
    Open { path: String, doc: Doc },
}

/// Where an open document's text is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doc {
    Loading,
    Ready(Arc<str>),
    Failed(String),
}

/// Whether `path` names a Markdown document, by its extension.
pub fn is_doc(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// `src`, a link or image source written in document `doc`, as a path from the project's root
/// when it is relative (`../README.md` from `docs/a.md` is `README.md`); anything else as is.
/// `None` for a relative path that climbs out of the project.
pub fn from_doc(doc: &str, src: &str) -> Option<String> {
    let src = src.trim();
    let absolute = src.starts_with('/') || src.starts_with('\\') || src.contains(':') || src.starts_with('#');
    if absolute || src.is_empty() {
        return Some(src.to_owned());
    }
    let mut parts: Vec<&str> = doc.split('/').collect();
    parts.pop();
    for part in src.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

impl KrampstaApp {
    /// The file list landed: the documents among it, as a tree; what was open stays so.
    pub(crate) fn rebuild_docs(&mut self) {
        let open: Vec<String> =
            self.docs.model.children(None).filter(|id| self.docs.model.is_expanded(id)).map(str::to_owned).collect();
        let docs = self.files.paths.iter().filter(|p| is_doc(p)).map(|p| (p.clone(), ()));
        let mut model = FileTree::new().build(docs);
        for id in &open {
            if model.contains(id) {
                model.set_expanded(id, true);
            }
        }
        self.docs.model = model;
    }

    /// Shows document `path` in the Docs view, reading it.
    pub fn open_doc(&mut self, path: &str) {
        self.docs.shown = Shown::Open { path: path.to_owned(), doc: Doc::Loading };
        self.show_inspector(Inspector::Docs);
        self.read_doc();
    }

    /// Back to the list of documents.
    pub fn close_doc(&mut self) {
        self.docs.shown = Shown::List;
    }

    /// Reads the open document again, and the list of files.
    pub fn refresh_docs(&mut self) {
        self.refresh_files();
        if let Shown::Open { doc, .. } = &mut self.docs.shown {
            *doc = Doc::Loading;
            self.read_doc();
        }
    }

    fn read_doc(&mut self) {
        let Shown::Open { path, .. } = &self.docs.shown else { return };
        let path = path.clone();
        self.docs.ask = self.next_ask();
        if let Err(e) = self.agent.read_doc(self.tools.clone(), self.docs.ask, path)
            && let Shown::Open { doc, .. } = &mut self.docs.shown
        {
            *doc = Doc::Failed(e.to_string());
        }
    }

    /// The folder changed: the open document reads again if it shows.
    pub(crate) fn docs_changed(&mut self) {
        let shown = self.inspector == Inspector::Docs && self.changes.is_open();
        if shown && matches!(self.docs.shown, Shown::Open { .. }) {
            self.read_doc();
        }
    }

    /// Lands the document the last request asked for. True if it did.
    pub(crate) fn land_docs(&mut self, answers: Vec<DocAnswer>) -> bool {
        let Some(answer) = answers.into_iter().rfind(|a| a.ask == self.docs.ask) else { return false };
        let Shown::Open { path, doc } = &mut self.docs.shown else { return false };
        if *path != answer.path {
            return false;
        }
        *doc = match answer.result {
            Ok(text) => Doc::Ready(text),
            Err(why) => Doc::Failed(why),
        };
        true
    }

    /// A link pressed in the open document: another document of the project opens here, a web
    /// address in the browser, any other file of the project with the system's application.
    pub fn follow_doc_link(&mut self, url: &str, tx: &mut Tx) {
        let Shown::Open { path, .. } = &self.docs.shown else { return };
        if url.trim().starts_with('#') {
            return;
        }
        if crate::md_media::is_web(url) {
            self.open_link(self.selected, url, tx);
            return;
        }
        let Some(target) = from_doc(path, url) else {
            self.notice = Some(format!("Only web links and files of the project open: {url}"));
            return;
        };
        // A link's `#anchor` isn't part of the file.
        let file = target.split(['#', '?']).next().unwrap_or(&target).to_owned();
        if is_doc(&file) && self.files.paths.contains(&file) {
            self.open_doc(&file);
        } else {
            self.open_project_file(self.selected, &file);
        }
    }

    /// What the open document shows for an image's source, relative to the document: a
    /// project file's picture, or nothing (the alt text).
    pub fn doc_images(&self) -> Option<impl Fn(&str) -> Option<rune::Image> + 'static> {
        let Shown::Open { path, .. } = &self.docs.shown else { return None };
        let images = self.images_under(self.project.as_ref()?.root.clone())?;
        let doc = path.clone();
        Some(move |src: &str| images(&from_doc(&doc, src)?))
    }
}

/// An architecture document with a C4 diagram, as the `docs-open` scene shows it.
const SAMPLE: &str = r#"# Architecture

How a request moves through the service, from the client to storage and back.

```mermaid
C4Container
    Person(user, "User")
    System_Boundary(app, "Service") {
        Container(api, "API", "Rust", "Answers requests and retries upstream calls")
        ContainerDb(cache, "Cache", "SQLite", "Answers kept on disk")
    }
    System_Ext(upstream, "Upstream API")
    Rel(user, api, "Requests", "HTTPS")
    Rel(api, cache, "Reads and writes")
    Rel(api, upstream, "Calls, with backoff")
```

## Modules

| Module | What it does |
| --- | --- |
| `net` | Sends requests and retries them with backoff and jitter |
| `storage` | Keeps answers in a cache, written to disk |

A failed request is retried at most five times; see [the retry policy](retry.md).
"#;

/// The `docs` scene: the example project's documents, `docs` open.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::files::scene(s);
    s.docs.model.set_expanded("docs", true);
    s.inspector = Inspector::Docs;
}

/// The `docs-open` scene: its architecture document, with a diagram and a table.
pub(crate) fn scene_open(s: &mut KrampstaApp) {
    scene(s);
    let path = "docs/architecture.md".to_owned();
    s.docs.shown = Shown::Open { path, doc: Doc::Ready(Arc::from(SAMPLE)) };
}

#[cfg(test)]
mod tests {
    use krampsta_agent::{FileList, MockCatalog, MockConfig, ProjectFiles};

    use super::*;

    fn app() -> KrampstaApp {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.files.ask = 1;
        let paths = ["README.md", "docs/guide.md", "docs/c4.markdown", "src/main.rs"].map(str::to_owned).to_vec();
        let files = ProjectFiles { paths, sizes: Vec::new(), truncated: false };
        app.land_files(vec![FileList { ask: 1, result: Ok(files) }]);
        app
    }

    #[test]
    fn the_list_holds_only_the_documents() {
        let app = app();
        assert!(app.docs.model.contains("README.md") && app.docs.model.contains("docs/c4.markdown"));
        assert!(!app.docs.model.contains("src/main.rs"));
    }

    #[test]
    fn opening_a_document_reads_it_and_only_the_last_answer_lands() {
        let mut app = app();
        app.open_doc("docs/guide.md");
        assert_eq!(app.inspector, Inspector::Docs);
        assert!(matches!(&app.docs.shown, Shown::Open { doc: Doc::Loading, .. }));
        let ask = app.docs.ask;
        let answer = |ask, path: &str, text: &str| DocAnswer { ask, path: path.into(), result: Ok(Arc::from(text)) };
        assert!(!app.land_docs(vec![answer(ask - 1, "docs/guide.md", "old")]), "an older request");
        assert!(app.land_docs(vec![answer(ask, "docs/guide.md", "# Guide")]));
        assert_eq!(app.docs.shown, Shown::Open { path: "docs/guide.md".into(), doc: Doc::Ready(Arc::from("# Guide")) });
        app.close_doc();
        assert!(!app.land_docs(vec![answer(ask, "docs/guide.md", "late")]), "closed: nothing lands");
    }

    #[test]
    fn a_markdown_file_opened_from_the_tree_shows_in_docs_and_any_other_is_mentioned() {
        let mut app = app();
        app.open_file("docs/guide.md");
        assert!(matches!(&app.docs.shown, Shown::Open { path, .. } if path == "docs/guide.md"));
        assert!(app.draft().text.is_empty(), "not mentioned");
        app.open_file("src/main.rs");
        assert_eq!(app.draft().text, "src/main.rs ");
    }

    #[test]
    fn a_link_in_a_document_is_read_from_its_folder() {
        assert_eq!(from_doc("docs/guide.md", "c4.markdown").as_deref(), Some("docs/c4.markdown"));
        assert_eq!(from_doc("docs/guide.md", "../README.md#top").as_deref(), Some("README.md#top"));
        assert_eq!(from_doc("README.md", "./docs/guide.md").as_deref(), Some("docs/guide.md"));
        assert_eq!(from_doc("README.md", "../../etc/passwd"), None, "out of the project");
        assert_eq!(from_doc("docs/a.md", "https://example.com").as_deref(), Some("https://example.com"));
        let mut app = app();
        app.open_doc("docs/guide.md");
        app.follow_doc_link("../README.md", &mut Tx::default());
        assert!(matches!(&app.docs.shown, Shown::Open { path, .. } if path == "README.md"));
    }
}
