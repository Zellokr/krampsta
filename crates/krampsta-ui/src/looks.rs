//! How a workspace shows in the sidebar: its name and its badge's colour, picked from its menu
//! ("Rename", "Color"). By default the name is the folder's and the colour comes from the name;
//! what the user picks is kept in the settings (`prefs.rs`) by folder, so two worktrees of one
//! repository, both named after their folder, can be told apart.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state::KrampstaApp;

/// A badge colour: one of the theme's tones, so it reads in light and dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Blue,
    Green,
    Yellow,
    Red,
    Gray,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Blue, Tone::Green, Tone::Yellow, Tone::Red, Tone::Gray];

    pub fn label(self) -> &'static str {
        match self {
            Tone::Blue => "Blue",
            Tone::Green => "Green",
            Tone::Yellow => "Yellow",
            Tone::Red => "Red",
            Tone::Gray => "Gray",
        }
    }

    /// The colour a name picks when none was chosen.
    pub fn of_name(name: &str) -> Tone {
        let hash = name.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
        Tone::ALL[hash % Tone::ALL.len()]
    }
}

/// What the user picked for a workspace; `None` keeps the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub name: Option<String>,
    pub tone: Option<Tone>,
}

impl KrampstaApp {
    /// The name the workspace at `root` shows: the one picked, else its folder's.
    pub fn workspace_name(&self, root: &Path) -> String {
        self.looks.get(root).and_then(|l| l.name.clone()).unwrap_or_else(|| krampsta_agent::project_name(root))
    }

    /// The colour the workspace at `root` shows: the one picked, else the one its name picks.
    pub fn workspace_tone(&self, root: &Path) -> Tone {
        self.looks.get(root).and_then(|l| l.tone).unwrap_or_else(|| Tone::of_name(&self.workspace_name(root)))
    }

    /// Whether a colour was picked for `root` (the menu marks it), or `None` for the default.
    pub fn picked_tone(&self, root: &Path) -> Option<Tone> {
        self.looks.get(root).and_then(|l| l.tone)
    }

    /// Names the workspace at `root`; a blank name, or its folder's, goes back to the default.
    pub(crate) fn set_workspace_name(&mut self, root: &Path, name: &str) {
        let name = name.trim();
        let custom = (!name.is_empty() && name != krampsta_agent::project_name(root)).then(|| name.to_owned());
        self.edit_look(root, |look| look.name = custom);
    }

    /// Colours the workspace at `root`'s badge; `None` goes back to the colour its name picks.
    pub fn set_workspace_tone(&mut self, root: &Path, tone: Option<Tone>) {
        self.menu = None;
        self.edit_look(root, |look| look.tone = tone);
    }

    fn edit_look(&mut self, root: &Path, change: impl FnOnce(&mut Look)) {
        let look = self.looks.entry(root.to_owned()).or_default();
        change(look);
        if *look == Look::default() {
            self.looks.remove(root);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn a_picked_name_and_colour_show_and_the_defaults_take_nothing() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let root = PathBuf::from("/code/app.worktrees/feature-login");
        assert_eq!(app.workspace_name(&root), "feature-login");
        assert_eq!(app.workspace_tone(&root), Tone::of_name("feature-login"));

        app.start_workspace_rename(&root);
        assert_eq!(app.renaming_workspace(&root).unwrap().text, "feature-login");
        app.renaming.edit.text = "  Login  ".into();
        app.commit_rename();
        assert_eq!(app.workspace_name(&root), "Login");
        app.set_workspace_tone(&root, Some(Tone::Red));
        assert_eq!((app.workspace_tone(&root), app.picked_tone(&root)), (Tone::Red, Some(Tone::Red)));
        let saved = app.prefs_now();
        assert_eq!(saved.looks[&root], Look { name: Some("Login".into()), tone: Some(Tone::Red) });
        let json = serde_json::to_value(&saved).unwrap();
        let back = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
            .with_prefs(crate::prefs::Prefs::from_json(json).unwrap(), false);
        assert_eq!(back.workspace_name(&root), "Login", "kept between launches");

        app.set_workspace_name(&root, "feature-login");
        app.set_workspace_tone(&root, None);
        assert!(app.looks.is_empty(), "back to the defaults, nothing is kept");
    }
}
