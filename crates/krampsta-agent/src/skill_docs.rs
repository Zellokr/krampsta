//! Which files are a skill's own documents: its guide (`.agents/skills/<name>/SKILL.md`, or under
//! `.claude/skills`, at the project's root or in a subfolder) and the Markdown files beside it
//! (`reference.md`, `examples/…`), which a guide sends the model to read. They are instructions
//! the model follows, so they come whole when read (`krampsta-tools/src/read.rs`) and go back
//! whole in later turns while they fit ([`crate::replay::guides`]).

/// The folders skills live in, each skill in a folder of its own.
pub const SKILL_DIRS: [&str; 2] = [".agents/skills", ".claude/skills"];

/// A skill's guide.
pub const GUIDE: &str = "SKILL.md";

/// Where `path` is inside a skill's folder: the folder's name and the rest of the path, by its
/// parts. `None` outside every skill. Either slash, absolute or relative.
fn inside_skill(path: &str) -> Option<(&str, Vec<&str>)> {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").collect();
    let at = parts.windows(2).rposition(|w| matches!(w[0], ".agents" | ".claude") && w[1] == "skills")?;
    let name = *parts.get(at + 2)?;
    let rest = parts.get(at + 3..).filter(|r| !r.is_empty())?.to_vec();
    Some((name, rest))
}

/// Whether `path` is a skill's guide: `SKILL.md` right in its folder.
pub fn is_guide(path: &str) -> bool {
    inside_skill(path).is_some_and(|(_, rest)| rest == [GUIDE])
}

/// Whether `path` is one of a skill's documents: its guide, or any Markdown file in its folder.
pub fn is_skill_doc(path: &str) -> bool {
    inside_skill(path).is_some_and(|(_, rest)| {
        rest.last().is_some_and(|file| {
            std::path::Path::new(file)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
        }) && !rest.contains(&"..")
    })
}

/// The tool that reads files, the only way a skill's document counts as read.
pub const READ: &str = "read_file";

/// Arguments longer than this aren't a plain read of a few files: never looked into.
const ARGUMENTS_MAX: usize = 8 * 1024;

/// What `call` reads when it reads only skills' documents: each file with the first line it
/// asked for (`path#from`, `/` for slashes), in order. `None` for any other call.
pub fn reads(call: &krampsta_core::ToolCall) -> Option<Vec<String>> {
    if call.name != READ || call.arguments.len() > ARGUMENTS_MAX {
        return None;
    }
    let args: serde_json::Value = serde_json::from_str(&call.arguments).ok()?;
    let one = |v: &serde_json::Value| {
        let path = v.get("path")?.as_str()?;
        if !is_skill_doc(path) {
            return None;
        }
        let from = v.get("offset").and_then(serde_json::Value::as_u64).unwrap_or(1).max(1);
        Some(format!("{}#{from}", path.replace('\\', "/").trim_start_matches("./")))
    };
    let files: Vec<String> = match args.get("ranges").and_then(|r| r.as_array()) {
        Some(ranges) => ranges.iter().map(one).collect::<Option<_>>()?,
        None => vec![one(&args)?],
    };
    (!files.is_empty()).then_some(files)
}

#[cfg(test)]
mod tests {
    use krampsta_core::{ToolCall, ToolCallId};

    use super::*;

    fn call(name: &str, arguments: &str) -> ToolCall {
        ToolCall { id: ToolCallId("c".into()), name: name.into(), arguments: arguments.into() }
    }

    #[test]
    fn a_read_of_only_skills_documents_says_which() {
        let guide = r#"{"path": "./.agents/skills/release/SKILL.md"}"#;
        assert_eq!(reads(&call(READ, guide)), Some(vec![".agents/skills/release/SKILL.md#1".to_owned()]));
        let both = r#"{"ranges": [{"path": ".claude/skills/pdf/SKILL.md"}, {"path": ".claude/skills/pdf/forms.md", "offset": 40}]}"#;
        assert_eq!(
            reads(&call(READ, both)),
            Some(vec![".claude/skills/pdf/SKILL.md#1".to_owned(), ".claude/skills/pdf/forms.md#40".to_owned()])
        );
        let mixed = r#"{"ranges": [{"path": ".claude/skills/pdf/SKILL.md"}, {"path": "src/main.rs"}]}"#;
        assert_eq!(reads(&call(READ, mixed)), None, "with another file, an ordinary read");
        assert_eq!(reads(&call("search", guide)), None);
        assert_eq!(reads(&call(READ, r#"{"path": "README.md"}"#)), None);
    }

    #[test]
    fn guides_and_the_markdown_beside_them_are_a_skills_and_nothing_else() {
        for guide in [
            ".agents/skills/release/SKILL.md",
            "web/.claude/skills/css/SKILL.md",
            "./.claude/skills/verify-ui/SKILL.md",
            r"C:\code\app\.agents\skills\release\SKILL.md",
        ] {
            assert!(is_guide(guide) && is_skill_doc(guide), "{guide}");
        }
        for doc in [".agents/skills/release/reference.md", ".claude/skills/pdf/examples/forms.MD"] {
            assert!(!is_guide(doc) && is_skill_doc(doc), "{doc}");
        }
        for other in [
            "docs/skills/css/SKILL.md",
            "my.agents/skills/css/SKILL.md",
            ".agents/skills/SKILL.md",
            ".agents/skills/release/scripts/check.sh",
            ".agents/skills/release/../../README.md",
            "README.md",
        ] {
            assert!(!is_guide(other) && !is_skill_doc(other), "{other}");
        }
    }
}
