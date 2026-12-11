//! What each "Agents" card says its workspace has checked out. The Git view knows only the
//! branch of the workspace on screen, so the cards read their own: every folder they work in,
//! with Git off the UI thread (`AgentHost::git`, as the Git view's list), when the view opens, a
//! card's agent starts a run or a branch is checked out; each answer lands by its request's
//! number in `land_git`. A worktree Krampsta made says so (`is_worktree_folder`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use krampsta_agent::{GitAsk, GitDone};

use crate::state::KrampstaApp;

/// What a workspace has checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checkout {
    Branch(String),
    /// A detached `HEAD`: a commit, no branch.
    Detached,
}

/// The cards' checkouts by folder, and the reads under way.
#[derive(Debug, Default)]
pub struct CardBranches {
    by_root: HashMap<PathBuf, Checkout>,
    reading: Vec<(u64, PathBuf)>,
}

impl CardBranches {
    /// What `root` has checked out; `None`: not read yet, or not a repository.
    pub fn of(&self, root: &Path) -> Option<&Checkout> {
        self.by_root.get(root)
    }

    /// For a scene: `root` is known to have `checkout`.
    pub(crate) fn set(&mut self, root: PathBuf, checkout: Checkout) {
        self.by_root.insert(root, checkout);
    }
}

impl KrampstaApp {
    /// Reads again what each folder the cards work in has checked out, one read per folder at
    /// a time.
    pub(crate) fn read_card_branches(&mut self) {
        let mut roots: Vec<PathBuf> = self.agent_sessions().iter().filter_map(|x| x.project.clone()).collect();
        roots.sort();
        roots.dedup();
        for root in roots {
            if self.agents.checkouts.reading.iter().any(|(_, r)| *r == root) {
                continue;
            }
            // A workspace closed since: its card names no branch.
            let Some(tools) = self.tools_for(Some(&root)) else { continue };
            let ask = self.next_ask();
            if let Err(e) = self.agent.git(Some(tools), ask, GitAsk::Branches) {
                self.notice = Some(e.to_string());
                return;
            }
            self.agents.checkouts.reading.push((ask, root));
        }
    }

    /// Lands a card's read, if `ask` was one. True if it was.
    pub(crate) fn land_card_branch(&mut self, ask: u64, result: &Result<GitDone, String>) -> bool {
        let reading = &mut self.agents.checkouts.reading;
        let Some(at) = reading.iter().position(|(a, _)| *a == ask) else { return false };
        let (_, root) = reading.swap_remove(at);
        let checkout = match result {
            Ok(GitDone::Branches(all)) if !all.is_empty() => {
                Some(all.iter().find(|b| b.current).map_or(Checkout::Detached, |b| Checkout::Branch(b.name.clone())))
            }
            // Not a repository (or one with no commit yet), or no Git: the card names no branch,
            // as the Git view says why when it shows.
            _ => None,
        };
        match checkout {
            Some(checkout) => self.agents.checkouts.by_root.insert(root, checkout),
            None => self.agents.checkouts.by_root.remove(&root),
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{Branch, MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn a_read_lands_by_its_number_and_a_failed_one_names_no_branch() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let root = PathBuf::from("/code/app");
        app.agents.checkouts.reading = vec![(7, root.clone()), (8, PathBuf::from("/code/other"))];
        let branch = |name: &str, current| Branch { name: name.into(), current, elsewhere: false };
        let listed = Ok(GitDone::Branches(vec![branch("main", false), branch("feature/login", true)]));
        assert!(!app.land_card_branch(3, &listed), "not a card's");
        assert!(app.land_card_branch(7, &listed));
        assert_eq!(app.agents.checkouts.of(&root), Some(&Checkout::Branch("feature/login".into())));
        assert_eq!(app.agents.checkouts.reading.len(), 1, "the other still reads");

        app.agents.checkouts.reading.push((9, root.clone()));
        let detached = Ok(GitDone::Branches(vec![branch("main", false)]));
        app.land_card_branch(9, &detached);
        assert_eq!(app.agents.checkouts.of(&root), Some(&Checkout::Detached));

        app.agents.checkouts.reading.push((10, root.clone()));
        app.land_card_branch(10, &Err("not a git repository".into()));
        assert_eq!(app.agents.checkouts.of(&root), None);
    }
}
