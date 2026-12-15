//! `Toolbox::read_doc`: a Markdown file of the project, as text, for a skill's guide. Only `.md`
//! and `.markdown` files inside the project, never a secrets file, at most [`MAX_DOC`] bytes.

use crate::project::Project;

/// The most of a document read, in bytes: a long guide fits, a dump doesn't.
pub const MAX_DOC: usize = 512 * 1024;

/// Whether `path` names a Markdown document, by its extension.
pub fn is_doc(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

/// The text of document `path` (relative to the project, or absolute inside it).
pub fn read(project: &Project, path: &str) -> Result<String, String> {
    if !is_doc(path) {
        return Err(format!("`{path}` isn't a Markdown document"));
    }
    let real = project.resolve(path)?;
    if crate::secrets::is_secret(&real) {
        return Err(format!("`{path}` looks like a secrets file"));
    }
    let size = std::fs::metadata(&real).map_err(|e| format!("couldn't read `{path}`: {e}"))?.len();
    if usize::try_from(size).map_or(true, |n| n > MAX_DOC) {
        return Err(format!("`{path}` is too big to show ({} KB; at most {} KB)", size / 1024, MAX_DOC / 1024));
    }
    let bytes = std::fs::read(&real).map_err(|e| format!("couldn't read `{path}`: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_markdown_file_of_the_project_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/guide.md"), "# Guide\n\nHello").unwrap();
        std::fs::write(dir.path().join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.path().join("big.md"), "x".repeat(MAX_DOC + 1)).unwrap();
        let project = Project::open(dir.path()).unwrap();
        assert_eq!(read(&project, "docs/guide.md").unwrap(), "# Guide\n\nHello");
        assert!(read(&project, "main.rs").unwrap_err().contains("isn't a Markdown document"));
        assert!(read(&project, "missing.md").unwrap_err().contains("does not exist"));
        assert!(read(&project, "big.md").unwrap_err().contains("too big"));
        assert!(read(&project, "../outside.md").is_err(), "nothing outside the project");
        assert!(is_doc("README.MD") && is_doc("a/b.markdown") && !is_doc("notes.txt"));
    }
}
